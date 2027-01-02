//! Display-referred checks. These are never included in the photo recipe.
mod board;
mod float;
mod selection;
mod signal;
use super::*;
pub(super) use board::{Board, Input};
use egui::{pos2, vec2, ColorImage, TextureHandle, TextureId};
use selection::Reader;
pub(super) use signal::{Mode, Monitor};
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Plot {
    height: f32,
    intensity: f32,
    opacity: f32,
}
impl Plot {
    fn surface(self, ui: &mut Ui, ready: bool) -> (egui::Rect, egui::Response) {
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), self.height),
            egui::Sense::hover(),
        );
        if ui.is_rect_visible(rect) {
            let p = ui.painter_at(rect);
            p.rect_filled(
                rect,
                4.,
                Color32::from_gray(23).gamma_multiply(self.opacity),
            );
            if !ready {
                p.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Waiting for preview",
                    theme::bold(11.),
                    Color32::LIGHT_GRAY,
                );
            }
        }
        (rect, response)
    }
}

const CHANNELS: [Color32; 3] = [
    Color32::from_rgb(255, 100, 105),
    Color32::from_rgb(95, 236, 155),
    Color32::from_rgb(100, 164, 255),
];
// Keep the same endpoints and colours as Classic Review.
const INK: [Color32; 4] = [
    Color32::TRANSPARENT,
    Color32::from_rgb(29, 111, 255),
    Color32::from_rgb(255, 45, 26),
    Color32::from_rgb(255, 67, 255),
];
fn flag(rgb: &[u8]) -> u8 {
    u8::from(rgb.contains(&0)) | (u8::from(rgb.contains(&255)) << 1)
}
pub(super) fn mark(rgb: &mut [u8]) {
    for p in rgb.as_chunks_mut::<3>().0 {
        let code = flag(p);
        if code != 0 {
            p.copy_from_slice(&INK[code as usize].to_array()[..3]);
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Channel {
    #[default]
    Rgb,
    Red,
    Green,
    Blue,
    Luma,
}
impl Channel {
    pub(super) const ALL: [Self; 5] = [Self::Rgb, Self::Red, Self::Green, Self::Blue, Self::Luma];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Luma => "Luma",
        }
    }

    pub(super) fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    fn traces(self) -> std::ops::Range<usize> {
        match self {
            Self::Rgb => 0..3,
            _ => self as usize - 1..self as usize,
        }
    }
}

// Rec.709 coefficients on display-encoded RGB, rounded to the nearest byte.
fn luma([r, g, b]: [u8; 3]) -> u8 {
    ((2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b) + 5000) / 10000) as u8
}

pub(super) struct Histogram {
    bins: [[u32; 128]; 4],
    // Index zero counts pixels with any channel at the endpoint, once.
    low: [u32; 5],
    high: [u32; 5],
    count: u32,
    spatial: Option<Arc<Spatial>>,
}

struct Spatial {
    mask: Option<Vec<u8>>,
    plots: signal::Plots,
}

impl Histogram {
    pub(super) fn has_clipping(&self) -> bool {
        self.spatial.as_ref().is_some_and(|s| s.mask.is_some())
    }
    pub(super) fn measure(rgb: &[u8], fit_width: Option<usize>) -> Self {
        Self::region(rgb, fit_width, None)
    }

    fn region(rgb: &[u8], fit_width: Option<usize>, coverage: Option<&[u8]>) -> Self {
        let mut count = 0;
        // Accumulate exact byte counts. Folding adjacent bins afterwards also
        // gives the channel endpoints without eight comparisons per pixel.
        let mut levels = [[0u32; 256]; 4];
        let mut low = [0; 5];
        let mut high = [0; 5];
        let mut fit = fit_width.map(signal::Counts::new);
        let mut mask =
            (fit_width.is_some() && coverage.is_none()).then(|| Vec::with_capacity(rgb.len() / 3));
        let pixels = rgb.as_chunks::<3>().0;
        let width = fit_width.unwrap_or(pixels.len()).max(1);
        for (y, row) in pixels.chunks(width).enumerate() {
            for (x, p) in row.iter().enumerate() {
                if coverage.is_some_and(|c| c[y * width + x] < 128) {
                    continue;
                }
                count += 1;
                let samples = [p[0], p[1], p[2], luma(*p)];
                for (c, sample) in samples.into_iter().enumerate() {
                    levels[c][usize::from(sample)] += 1;
                }
                let code = flag(p);
                low[0] += u32::from(code & 1);
                high[0] += u32::from(code >> 1);
                if let Some(counts) = &mut fit {
                    counts.add(x, samples);
                }
                if let Some(mask) = &mut mask {
                    mask.push(code);
                }
            }
        }
        let bins = std::array::from_fn(|c| {
            low[c + 1] = levels[c][0];
            high[c + 1] = levels[c][255];
            std::array::from_fn(|j| levels[c][2 * j] + levels[c][2 * j + 1])
        });
        Self {
            bins,
            low,
            high,
            count,
            spatial: fit.map(|counts| {
                Arc::new(Spatial {
                    mask: mask.filter(|_| low[0] + high[0] > 0),
                    plots: counts.finish(),
                })
            }),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.spatial.as_ref().map_or(0, |s| {
                std::mem::size_of::<Spatial>()
                    + s.plots.density.len()
                    + s.mask.as_ref().map_or(0, Vec::capacity)
            })
    }
    fn draw(ui: &mut Ui, histogram: Option<&Self>, channel: Channel, plot: Plot) {
        let (r, response) = plot.surface(ui, histogram.is_some());
        let p = ui.painter_at(r);
        let bounds = r.shrink2(vec2(6., 0.));
        p.text(
            bounds.left_top() + vec2(0., 3.),
            egui::Align2::LEFT_TOP,
            channel.name(),
            theme::bold(11.),
            Color32::WHITE,
        );
        let Some(hist) = histogram else { return };
        for n in 1..4 {
            let x = egui::lerp(bounds.x_range(), n as f32 / 4.);
            p.vline(
                x,
                r.top() + 20. ..=r.bottom() - 5.,
                (1., Color32::from_gray(53)),
            );
        }
        let percent = |n| 100. * n as f64 / f64::from(hist.count.max(1));
        let index = channel as usize;
        let low = percent(hist.low[index]);
        let high = percent(hist.high[index]);
        p.text(
            bounds.right_top() + vec2(0., 3.),
            egui::Align2::RIGHT_TOP,
            if bounds.width() < 194. {
                format!("{low:.1}%   {high:.1}%")
            } else {
                format!("0   {low:.1}%     255   {high:.1}%")
            },
            egui::FontId::proportional(11.),
            Color32::LIGHT_GRAY,
        );
        let label = if channel == Channel::Rgb {
            "RGB · any channel"
        } else {
            channel.name()
        };
        response.on_hover_text(format!(
            "{label} preview\nShadows at 0    {:.2}%\nHighlights at 255    {:.2}%\nH cycles channels. Clipping warnings always use RGB.",
            low,high
        ));
        let curves = channel
            .traces()
            .map(|c| {
                let bins = &hist.bins[c];
                std::array::from_fn::<_, 128, _>(|j| {
                    let left = bins[j.saturating_sub(1)] as f32;
                    let right = bins[(j + 1).min(127)] as f32;
                    (left + 2. * bins[j] as f32 + right).sqrt()
                })
            })
            .collect::<Vec<_>>();
        let peak = curves.iter().flatten().copied().fold(1., f32::max);
        for (samples, c) in curves.into_iter().zip(channel.traces()) {
            let colour = if channel == Channel::Luma {
                Color32::WHITE
            } else {
                CHANNELS[c]
            };
            let mut mesh = egui::Mesh::default();
            let mut line = Vec::with_capacity(128);
            let bottom = r.bottom() - 10.;
            for (j, n) in samples.into_iter().enumerate() {
                let x = egui::lerp(bounds.x_range(), j as f32 / 127.);
                let pt = pos2(x, bottom - n / peak * (r.height() - 30.));
                line.push(pt);
                let fill = colour.gamma_multiply(0.21 * plot.intensity);
                mesh.colored_vertex(pt, fill);
                mesh.colored_vertex(pos2(x, bottom), fill);
                if j > 0 {
                    let k = 2 * j as u32;
                    mesh.add_triangle(k - 2, k - 1, k);
                    mesh.add_triangle(k, k - 1, k + 1);
                }
            }
            p.add(egui::Shape::mesh(mesh));
            p.add(egui::Shape::line(
                line,
                (1.1, colour.gamma_multiply(0.95 * plot.intensity)),
            ));
        }
    }
}

// Only the active loupe expands the one-byte clipping map to a texture.
#[derive(Default)]
pub(super) struct Layer {
    texture: Option<(TextureId, TextureHandle)>,
    pending: Option<Receiver<(TextureId, TextureHandle)>>,
}
impl Layer {
    pub(super) fn get(
        &mut self,
        ctx: &Context,
        frame: &TextureHandle,
        histogram: &Histogram,
    ) -> Option<TextureHandle> {
        let spatial = histogram.spatial.as_ref()?;
        spatial.mask.as_ref()?;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => self.texture = Some(result),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => (),
            }
            self.pending = None;
        }
        let id = frame.id();
        if let Some((_, texture)) = self.texture.as_ref().filter(|(src, _)| *src == id) {
            return Some(texture.clone());
        }
        let size = frame.size();
        let spatial = Arc::clone(spatial);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let mask = spatial.mask.as_ref().unwrap();
            let mut pixels = ColorImage::new(size, Color32::TRANSPARENT);
            for (p, &code) in pixels.pixels.iter_mut().zip(mask.iter()) {
                *p = INK[code as usize];
            }
            let texture =
                wake.load_texture("Clipping warnings", pixels, egui::TextureOptions::NEAREST);
            let _ = tx.send((id, texture));
            wake.request_repaint();
        });
        None
    }
}

impl Room {
    pub(super) fn clipping_available(&self) -> bool {
        self.module == Module::Develop
            && self.view == View::Loupe
            && !self.before
            && !self.local.drawing(self.active)
    }
    pub(super) fn clipping_control(&mut self, ui: &mut Ui) {
        let enabled = self.clipping_available();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(enabled, |ui| {
                if ui
                    .toggle_value(&mut self.clipping, "Clipping  J")
                    .on_hover_text(concat!(
                        "Blue marks a channel at 0. Red marks one at 255. Pink means both.\n",
                        "Fit is approximate. Check at 1:1 before exporting."
                    ))
                    .clicked()
                {
                    self.detail.peaking = false;
                }
            });
            if self.pins_available() {
                ui.toggle_value(&mut self.pins.enabled, "RGB pins  I")
                    .on_hover_text(
                        "Track up to four full-resolution pixels while editing this photo",
                    );
            }
            if !enabled && self.clipping {
                ui.weak("Paused");
            } else if self.clipping {
                ui.colored_label(Color32::from_rgb(104, 171, 255), "Shadows");
                ui.colored_label(Color32::from_rgb(255, 110, 90), "Highlights");
            } else if !self.detail.enabled && !self.pins_available() {
                ui.weak("RGB preview");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_channel_counts_and_luma_do_not_change_rgb_warnings() {
        let h = Histogram::measure(
            &[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0],
            Some(5),
        );
        assert_eq!(h.low, [4, 3, 3, 3, 1]);
        assert_eq!(h.high, [4, 2, 2, 2, 1]);
        for v in [54, 182, 18, 255, 0] {
            assert_eq!(h.bins[3][v / 2], 1);
        }
        for v in 0..=255 {
            assert_eq!(luma([v; 3]), v);
        }
        assert_eq!(
            h.bytes(),
            std::mem::size_of::<Histogram>()
                + std::mem::size_of::<Spatial>()
                + 5
                + 4 * 5 * 128
                + 129 * 129
        );
        assert_eq!(
            h.spatial.as_ref().unwrap().mask.as_deref().unwrap(),
            &[3, 3, 3, 2, 1]
        );
        assert_eq!(Channel::Rgb.traces(), 0..3);
        assert_eq!(Channel::Blue.traces(), 2..3);
        assert_eq!(Channel::Luma.traces(), 3..4);
    }

    #[test]
    fn histogram_only_matches_every_channel_and_endpoint_on_the_same_pixels() {
        let pixels: Vec<_> = (0u8..=255)
            .flat_map(|v| [v, 255 - v, v.wrapping_mul(59), 0, 255, v])
            .collect();
        let light = Histogram::measure(&pixels, None);
        let full = Histogram::measure(&pixels, Some(32));
        assert_eq!(light.count, full.count);
        assert_eq!(light.bins, full.bins);
        assert_eq!(light.low, full.low);
        assert_eq!(light.high, full.high);
        assert!(light.spatial.is_none());
        assert!(full.has_clipping());
    }

    #[test]
    fn every_level_folds_into_the_right_pair_with_or_without_a_coverage_mask() {
        // A second scanline ensures the selection offset is not reset with x.
        let bytes: Vec<_> = (0u8..=255).chain(0..=255).flat_map(|v| [v; 3]).collect();
        let selected: Vec<_> = (0..512).map(|i| if i < 256 { 127 } else { 128 }).collect();
        for width in [None, Some(256)] {
            let full = Histogram::measure(&bytes, width);
            let half = Histogram::region(&bytes, width, Some(&selected));
            assert_eq!(full.bins, [[4; 128]; 4]);
            assert_eq!(half.bins, [[2; 128]; 4]);
            assert_eq!((full.low, full.high), ([2; 5], [2; 5]));
            assert_eq!((half.low, half.high), ([1; 5], [1; 5]));
            assert_eq!((full.count, half.count), (512, 256));
        }
    }

    #[test]
    fn counts_pixels_once_and_keeps_the_histogram_free_of_warnings() {
        let mut rgb = [0, 0, 5, 10, 255, 255, 255, 0, 8, 1, 254, 3];
        let h = Histogram::measure(&rgb, Some(2));
        assert_eq!((h.low[0], h.high[0], h.count), (2, 2, 4));
        assert_eq!(
            h.spatial.as_ref().unwrap().mask.as_deref().unwrap(),
            &[1, 2, 3, 0]
        );
        assert_eq!(h.bins[0][127], 1);
        assert_eq!(h.bins[1][0], 2);
        assert!(Histogram::measure(&rgb, None).spatial.is_none());
        assert!(!Histogram::measure(&[1, 2, 254], Some(1)).has_clipping());
        mark(&mut rgb);
        assert_eq!(rgb, [29, 111, 255, 255, 45, 26, 255, 67, 255, 1, 254, 3]);
    }
}
