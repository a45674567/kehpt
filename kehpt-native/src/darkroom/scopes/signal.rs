//! Spatial density measurements for an unmarked Fit preview.
//! Accumulate full counts on the render worker. Retain one byte per bin.
use super::*;

const LEVELS: usize = 128;
const SIDE: usize = 129;
const CENTRE: usize = SIDE / 2;
const PLANE: usize = SIDE * SIDE;
const TARGETS: [(&str, [u8; 3]); 6] = [
    ("R", [255, 0, 0]),
    ("Y", [255, 255, 0]),
    ("G", [0, 255, 0]),
    ("C", [0, 255, 255]),
    ("B", [0, 0, 255]),
    ("M", [255, 0, 255]),
];

// Full-range Rec. 709 Cb and Cr. Keep unrounded luma so every grey
// lands exactly at the centre. Positive Cr points up on the display.
fn chroma([r, g, b]: [u8; 3]) -> [usize; 2] {
    let [r, g, b] = [r, g, b].map(i32::from);
    let y = 2126 * r + 7152 * g + 722 * b;
    let bin = |difference: i32, weight: i32| {
        let range = weight * 255;
        (((difference + range) * CENTRE as i32 + range / 2) / range) as usize
    };
    [bin(10000 * b - y, 9278), bin(y - 10000 * r, 7874)]
}

pub(super) struct Counts {
    column_at: Vec<u8>,
    columns: usize,
    bins: Vec<u32>,
}

impl Counts {
    pub(super) fn new(width: usize) -> Self {
        let columns = width.min(128);
        Self {
            // Every scanline projects onto the same waveform columns.
            column_at: (0..width).map(|x| (x * columns / width) as u8).collect(),
            columns,
            bins: vec![0; 4 * columns * LEVELS + PLANE],
        }
    }

    pub(super) fn add(&mut self, x: usize, samples: [u8; 4]) {
        let x = usize::from(self.column_at[x]);
        for (c, value) in samples.into_iter().enumerate() {
            let row = LEVELS - 1 - usize::from(value / 2);
            self.bins[(c * LEVELS + row) * self.columns + x] += 1;
        }
        let [x, y] = chroma([samples[0], samples[1], samples[2]]);
        self.bins[4 * LEVELS * self.columns + y * SIDE + x] += 1;
    }

    pub(super) fn finish(self) -> Plots {
        let size = self.columns * LEVELS;
        let mut density = Vec::with_capacity(self.bins.len());
        // Share a peak across the three lanes. A logarithmic scale keeps
        // rare shades visible beside large areas of one colour.
        for part in [
            &self.bins[..3 * size],
            &self.bins[3 * size..4 * size],
            &self.bins[4 * size..],
        ] {
            let peak = (*part.iter().max().unwrap()).max(1) as f32;
            let scale = 200. / peak.ln_1p();
            density.extend(part.iter().map(|&n| {
                if n == 0 {
                    0
                } else {
                    55 + ((n as f32).ln_1p() * scale).round() as u8
                }
            }));
        }
        Plots {
            columns: self.columns,
            density: density.into_boxed_slice(),
        }
    }
}

pub(super) struct Plots {
    columns: usize,
    pub(super) density: Box<[u8]>,
}

impl Plots {
    fn image(&self, mode: Mode) -> ColorImage {
        let n = self.columns;
        let plane = n * LEVELS;
        let (size, values) = match mode {
            Mode::Parade => ([n * 3, LEVELS], &self.density[..3 * plane]),
            Mode::Waveform => ([n, LEVELS], &self.density[3 * plane..4 * plane]),
            Mode::Vector => ([SIDE, SIDE], &self.density[4 * plane..]),
            Mode::Histogram => unreachable!(),
        };
        let mut image = ColorImage::new(size, Color32::TRANSPARENT);
        for (i, &v) in values.iter().enumerate().filter(|(_, v)| **v != 0) {
            let (pos, ink) = if mode == Mode::Parade {
                let c = i / plane;
                ((i % plane / n) * 3 * n + c * n + i % n, CHANNELS[c])
            } else {
                (i, Color32::WHITE)
            };
            image.pixels[pos] = ink.gamma_multiply(f32::from(v) / 255.);
        }
        image
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::darkroom) enum Mode {
    #[default]
    Histogram,
    Waveform,
    Parade,
    Vector,
}

impl Mode {
    const ALL: [Self; 4] = [Self::Histogram, Self::Waveform, Self::Parade, Self::Vector];

    pub(in crate::darkroom) fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    pub(in crate::darkroom) fn height(self, ui: &Ui) -> f32 {
        let compact = ui.ctx().screen_rect().height() < 720.;
        match self {
            Self::Histogram if compact => 78.,
            Self::Histogram => 112.,
            Self::Vector => ui.available_width().min(if compact { 158. } else { 206. }),
            _ if compact => 110.,
            _ => 148.,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Histogram => "Histogram",
            Self::Waveform => "Luma waveform",
            Self::Parade => "RGB parade",
            Self::Vector => "Vectorscope",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::Histogram => "Count pixels at each level. Press H to change channels.",
            Self::Waveform => "Read the photo from left to right. Highlights rise to the top and shadows fall to the bottom.",
            Self::Parade => "Each lane spans the whole photo. Compare the red, green and blue levels in a neutral area.",
            Self::Vector => "Neutral tones gather at the centre. Stronger colours reach toward the six colour targets.",
        }
    }

    pub(in crate::darkroom) fn select(&mut self, ui: &mut Ui) {
        egui::ComboBox::from_id_salt("preview-scope")
            .width(ui.available_width())
            .selected_text(self.name())
            .show_ui(ui, |ui| {
                for mode in Self::ALL {
                    ui.selectable_value(self, mode, mode.name())
                        .on_hover_text(mode.help());
                }
            })
            .response
            .on_hover_text("Shift+H switches scopes in Fit");
    }
}

// One GPU texture per inspector, replaced on photo, recipe or mode change.
#[derive(Default)]
pub(in crate::darkroom) struct Monitor {
    texture: Option<(std::sync::Weak<Spatial>, Mode, TextureHandle)>,
}

impl Monitor {
    pub(in crate::darkroom) fn draw(&mut self, ui: &mut Ui, mode: Mode, tile: Option<&Histogram>) {
        let height = mode.height(ui);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let p = ui.painter_at(rect);
        // The fixed dark plotting surface keeps trace contrast independent
        // of the current desktop appearance.
        p.rect_filled(rect, 4., Color32::from_gray(21));
        let Some(spatial) = tile.and_then(|h| h.spatial.as_ref()) else {
            self.texture = None;
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Waiting for Fit preview",
                theme::bold(11.),
                Color32::LIGHT_GRAY,
            );
            return;
        };
        let id = Arc::downgrade(spatial);
        if !matches!(&self.texture, Some((src,m,_)) if src.ptr_eq(&id) && *m==mode) {
            let texture = ui.ctx().load_texture(
                "Fit scope",
                spatial.plots.image(mode),
                egui::TextureOptions::LINEAR,
            );
            self.texture = Some((id, mode, texture));
        }
        let texture = self.texture.as_ref().unwrap().2.id();
        let area = if mode == Mode::Vector {
            vector_guides(&p, rect)
        } else {
            level_guides(&p, rect, mode == Mode::Parade)
        };
        p.image(
            texture,
            area,
            egui::Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            Color32::WHITE,
        );
        response.on_hover_text(format!(
            "{}\nBrighter traces mean more pixels. Fit measurements exclude overlays.",
            mode.help()
        ));
    }
}

fn level_guides(p: &egui::Painter, rect: egui::Rect, parade: bool) -> egui::Rect {
    let mut r = rect.shrink(9.);
    r.min.x += 23.;
    if parade {
        r.min.y += 14.;
        for (i, label) in ["R", "G", "B"].into_iter().enumerate() {
            let x = r.left() + r.width() * i as f32 / 3.;
            if i > 0 {
                p.vline(x, r.y_range(), (1., Color32::from_gray(110)));
            }
            p.text(
                pos2(x + r.width() / 6., r.top() - 10.),
                egui::Align2::CENTER_CENTER,
                label,
                theme::bold(11.),
                CHANNELS[i],
            );
        }
    }
    for level in [0, 64, 128, 192, 255] {
        let y = r.bottom() - r.height() * level as f32 / 255.;
        p.hline(r.x_range(), y, (1., Color32::from_gray(58)));
        p.text(
            pos2(r.left() - 6., y),
            egui::Align2::RIGHT_CENTER,
            level.to_string(),
            egui::FontId::monospace(10.),
            Color32::LIGHT_GRAY,
        );
    }
    r
}

fn vector_guides(p: &egui::Painter, rect: egui::Rect) -> egui::Rect {
    let side = (rect.width().min(rect.height()) - 40.).max(1.);
    let r = egui::Rect::from_center_size(rect.center(), vec2(side, side));
    let grid = (1., Color32::from_gray(79));
    p.hline(r.x_range(), r.center().y, grid);
    p.vline(r.center().x, r.y_range(), grid);
    for scale in [0.25, 0.5] {
        p.circle_stroke(r.center(), side * scale, grid);
    }
    for (label, rgb) in TARGETS {
        let [x, y] = chroma(rgb);
        let position = r.min + vec2(x as f32 + 0.5, y as f32 + 0.5) * side / SIDE as f32;
        let ink = Color32::from_rgb(rgb[0].max(112), rgb[1].max(112), rgb[2].max(156));
        p.circle_stroke(position, 3.5, (1., ink));
        let offset = (position - r.center()).normalized() * 11.;
        p.text(
            position + offset,
            egui::Align2::CENTER_CENTER,
            label,
            theme::bold(11.),
            ink,
        );
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_axis_and_full_range_colour_bars_land_on_reference_bins() {
        for value in 0..=255 {
            assert_eq!(chroma([value; 3]), [64, 64]);
        }
        let mut pixels = vec![100; 3];
        for (_, rgb) in TARGETS {
            pixels.extend(rgb);
        }
        let hist = Histogram::measure(&pixels, Some(7));
        let vectors = hist.spatial.unwrap().plots.image(Mode::Vector);
        // Calculated from the full-range Rec. 709 colour bar vectors.
        for (x, y) in [
            (64, 64),
            (49, 0),
            (0, 58),
            (15, 122),
            (79, 128),
            (128, 70),
            (113, 6),
        ] {
            assert_eq!(vectors[(x, y)], Color32::WHITE, "{x},{y}");
        }
        assert_eq!(vectors.pixels.iter().filter(|v| v.a() > 0).count(), 7);
    }

    #[test]
    fn waveform_follows_horizontal_position_and_parade_lanes_share_one_scale() {
        // Both rows start with black. The last column changes red to white.
        let rgb = [0, 0, 0, 255, 0, 0, 0, 0, 0, 255, 255, 255];
        let hist = Histogram::measure(&rgb, Some(2));
        let plots = &hist.spatial.as_ref().unwrap().plots;
        let wave = plots.image(Mode::Waveform);
        assert_eq!(wave.size, [2, 128]);
        assert_eq!(wave[(0, 127)], Color32::WHITE);
        assert_eq!(wave[(0, 0)], Color32::TRANSPARENT);
        assert!(wave[(1, 100)].a() > 0); // Red has luma 54.
        assert_eq!(wave[(1, 0)], wave[(1, 100)]);
        let lanes = plots.image(Mode::Parade);
        assert_eq!(lanes.size, [6, 128]);
        for (c, ink) in CHANNELS.into_iter().enumerate() {
            assert_eq!(lanes[(2 * c, 127)], ink);
            assert!(lanes[(2 * c + 1, 0)].a() > 0);
        }
        assert_eq!(lanes[(1, 0)], CHANNELS[0]);
        assert!(lanes[(3, 0)].a() < lanes[(1, 0)].a());
        assert_eq!(lanes[(5, 0)], lanes[(5, 127)]);
    }

    #[test]
    fn masked_waveform_keeps_original_columns_across_odd_width_scanlines() {
        let width = 131;
        let mut rgb = vec![0; 3 * width * 2];
        let mut coverage = vec![0; width * 2];
        coverage[0] = 255;
        coverage[width + 33] = 255;
        coverage[2 * width - 1] = 255;
        rgb[3 * (width + 33)..3 * (width + 34)].fill(128);
        rgb[3 * (2 * width - 1)..].fill(255);
        let hist = Histogram::region(&rgb, Some(width), Some(&coverage));
        let wave = hist.spatial.unwrap().plots.image(Mode::Waveform);
        assert_eq!(wave[(0, 127)], Color32::WHITE);
        assert_eq!(wave[(33 * 128 / width, 63)], Color32::WHITE);
        assert_eq!(wave[(127, 0)], Color32::WHITE);
        assert_eq!(wave.pixels.iter().filter(|p| p.a() > 0).count(), 3);
    }

    #[test]
    fn full_fit_bounds_memory_and_counts_each_sample_in_all_five_planes() {
        let mut counts = Counts::new(1600);
        for i in 0..1600 * 8 {
            let v = (i % 256) as u8;
            counts.add(i % 1600, [v, v, v, v]);
        }
        let size = 128 * LEVELS;
        for plane in counts.bins[..4 * size].chunks_exact(size) {
            assert_eq!(plane.iter().sum::<u32>(), 1600 * 8);
        }
        assert_eq!(counts.bins[4 * size + CENTRE * SIDE + CENTRE], 1600 * 8);
        assert_eq!(counts.finish().density.len(), 82177);
    }

    #[test]
    fn scope_panel_fits_both_themes_and_never_reuses_a_different_preview() {
        for (width, height, mut style) in [
            (184., 480., egui::Visuals::light()),
            (306., 960., egui::Visuals::dark()),
        ] {
            let ctx = Context::default();
            theme::install(&ctx);
            style.override_text_color = Some(if style.dark_mode {
                Color32::WHITE
            } else {
                Color32::BLACK
            });
            ctx.set_visuals(style);
            let data = Histogram::measure(&[45, 220, 70], Some(1));
            let other = Histogram::measure(&[180, 22, 9], Some(1));
            let mut monitor = Monitor::default();
            for mode in [Mode::Waveform, Mode::Parade, Mode::Vector] {
                let mut last = None;
                for id in [Some(21), Some(21), Some(22), None] {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(800., height),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            // Measure the inspector content, not the central panel
                            // which expands to fill the window.
                            let body = ui
                                .vertical(|ui| {
                                    ui.set_width(width);
                                    let mut selected = mode;
                                    selected.select(ui);
                                    monitor.draw(
                                        ui,
                                        mode,
                                        id.map(|n| if n == 21 { &data } else { &other }),
                                    );
                                })
                                .response
                                .rect;
                            assert!(body.width() <= width + 1., "{body:?} at {width}");
                            assert!(body.height() < height * 0.5, "{body:?} at {height}");
                        });
                    });
                    if let Some(n) = id {
                        let (source, kind, texture) = monitor.texture.as_ref().unwrap();
                        assert_eq!(*kind, mode);
                        let expected = if n == 21 { &data } else { &other };
                        assert!(source.ptr_eq(&Arc::downgrade(expected.spatial.as_ref().unwrap())));
                        if let Some(previous) = last {
                            assert_eq!(texture.id() == previous, n == 21);
                        }
                        last = Some(texture.id());
                    } else {
                        assert!(monitor.texture.is_none());
                    }
                }
            }
        }
    }
}
