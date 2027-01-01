//! Display-referred checks. These are never included in the photo recipe.
use super::*;
use egui::{pos2, vec2, ColorImage, TextureHandle, TextureId};
use std::sync::Arc;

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

pub(super) struct Histogram {
    bins: [[u32; 128]; 3],
    low: u32,
    high: u32,
    count: u32,
    mask: Option<Arc<Vec<u8>>>,
}

impl Histogram {
    pub(super) fn has_clipping(&self) -> bool {
        self.mask.is_some()
    }
    pub(super) fn measure(rgb: &[u8], keep: bool) -> Self {
        let mut bins = [[0; 128]; 3];
        let mut low = 0;
        let mut high = 0;
        let mut mask = keep.then(|| Vec::with_capacity(rgb.len() / 3));
        for p in rgb.as_chunks::<3>().0 {
            for c in 0..3 {
                bins[c][usize::from(p[c] >> 1)] += 1;
            }
            let code = flag(p);
            low += u32::from(code & 1);
            high += u32::from(code >> 1);
            if let Some(m) = &mut mask {
                m.push(code)
            }
        }
        Self {
            bins,
            low,
            high,
            count: (rgb.len() / 3) as u32,
            mask: mask.filter(|_| low + high > 0).map(Arc::new),
        }
    }

    pub(super) fn draw(ui: &mut Ui, histogram: Option<&Self>) {
        let (bounds, response) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                if ui.ctx().screen_rect().height() < 720. {
                    78.
                } else {
                    112.
                },
            ),
            egui::Sense::hover(),
        );
        let r = bounds.expand2(vec2(21., 0.));
        let mut p = ui.painter().clone();
        p.set_clip_rect(
            egui::Rect::from_x_y_ranges(r.x_range(), ui.clip_rect().y_range()).intersect(r),
        );
        p.rect_filled(r, 0., theme::raised(ui));
        let Some(hist) = histogram else { return };
        let percent = |n| 100. * n as f64 / f64::from(hist.count.max(1));
        response.on_hover_text(format!(
            "RGB preview  ·  any channel\nShadows at 0    {:.2}%\nHighlights at 255    {:.2}%\nCheck at 1:1 for full-resolution detail.",
            percent(hist.low),percent(hist.high)
        ));
        let curves = hist.bins.map(|bins| {
            std::array::from_fn::<_, 128, _>(|j| {
                let left = bins[j.saturating_sub(1)] as f32;
                let right = bins[(j + 1).min(127)] as f32;
                (left + 2. * bins[j] as f32 + right).sqrt()
            })
        });
        let peak = curves.iter().flatten().copied().fold(1., f32::max);
        for (samples, colour) in curves.into_iter().zip(CHANNELS) {
            let mut mesh = egui::Mesh::default();
            let mut line = Vec::with_capacity(128);
            let bottom = r.bottom() - 10.;
            for (j, n) in samples.into_iter().enumerate() {
                let x = egui::lerp(r.x_range(), j as f32 / 127.);
                let pt = pos2(x, bottom - n / peak * (r.height() - 22.));
                line.push(pt);
                let fill = colour.gamma_multiply(0.21);
                mesh.colored_vertex(pt, fill);
                mesh.colored_vertex(pos2(x, bottom), fill);
                if j > 0 {
                    let k = 2 * j as u32;
                    mesh.add_triangle(k - 2, k - 1, k);
                    mesh.add_triangle(k, k - 1, k + 1);
                }
            }
            p.add(egui::Shape::mesh(mesh));
            p.add(egui::Shape::line(line, (1.1, colour.gamma_multiply(0.86))));
        }
    }
}

// Keep a single warning texture for the active loupe. Only a one-byte map
// lives with large cached previews. Grid thumbnails never allocate one.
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
        let mask = histogram.mask.as_ref()?;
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
        let mask = Arc::clone(mask);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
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
    fn counts_pixels_once_and_keeps_the_histogram_free_of_warnings() {
        let mut rgb = [0, 0, 5, 10, 255, 255, 255, 0, 8, 1, 254, 3];
        let h = Histogram::measure(&rgb, true);
        assert_eq!((h.low, h.high, h.count), (2, 2, 4));
        assert_eq!(h.mask.unwrap().as_slice(), &[1, 2, 3, 0]);
        assert_eq!(h.bins[0][127], 1);
        assert_eq!(h.bins[1][0], 2);
        assert!(Histogram::measure(&rgb, false).mask.is_none());
        assert!(Histogram::measure(&[1, 2, 254], true).mask.is_none());
        mark(&mut rgb);
        assert_eq!(rgb, [29, 111, 255, 255, 45, 26, 255, 67, 255, 1, 254, 3]);
    }
}
