//! Overlay only the samples from the completed fit preview. Export and
//! full-resolution detail renders can produce different registrations.
use super::{choice, egui, note, Ui};
use egui::{Color32, Painter, Pos2, Rect, Stroke};
use serde::Deserialize;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Shifted,
    Weak,
}

#[derive(Deserialize)]
struct Mark {
    x: f32,
    y: f32,
    kind: Kind,
}

impl Mark {
    fn position(&self, rect: Rect) -> Pos2 {
        rect.min + rect.size() * egui::vec2(self.x, self.y)
    }

    fn percent(&self) -> [f32; 2] {
        [100. * self.x, 100. * self.y]
    }

    fn draw(&self, painter: &Painter, rect: Rect) {
        let at = self.position(rect);
        let colour = match self.kind {
            Kind::Shifted => Color32::from_rgb(255, 193, 71),
            Kind::Weak => Color32::WHITE,
        };
        for stroke in [
            Stroke::new(4_f32, Color32::BLACK),
            Stroke::new(2_f32, colour),
        ] {
            match self.kind {
                Kind::Shifted => {
                    painter.circle_stroke(at, 6., stroke);
                }
                Kind::Weak => {
                    for y in [-4., 4.] {
                        let d = egui::vec2(4., y);
                        painter.line_segment([at - d, at + d], stroke);
                    }
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct Pair {
    frame: usize,
    reference_frame: usize,
    aligned: usize,
    shifted: usize,
    weak: usize,
    warning: Option<String>,
    marks: Vec<Mark>,
}

impl Pair {
    fn title(&self) -> String {
        format!("Frames {} and {}", self.reference_frame, self.frame)
    }
}

#[derive(Deserialize)]
struct Report {
    width: usize,
    height: usize,
    mode: String,
    registration: Vec<Pair>,
}

pub(super) struct Review {
    pairs: Vec<Pair>,
    selected: usize,
    pub(super) visible: bool,
}

impl Review {
    pub(super) fn read(bytes: &[u8], size: [usize; 2], mode: &str, frames: usize) -> Option<Self> {
        let report: Report = serde_json::from_slice(bytes).ok()?;
        let pairs = report.registration;
        if [report.width, report.height] != size
            || report.mode != mode
            || pairs.is_empty()
            || pairs.len() + 1 != frames
            || pairs.iter().any(|p| {
                let range = 1..=frames;
                !range.contains(&p.frame)
                    || !range.contains(&p.reference_frame)
                    || p.frame == p.reference_frame
                    || p.marks.len() > 64
                    || p.marks
                        .iter()
                        .any(|m| !(0.0..=1.).contains(&m.x) || !(0.0..=1.).contains(&m.y))
            })
        {
            return None;
        }
        let selected = pairs
            .iter()
            .position(|p| !p.marks.is_empty())
            .or_else(|| pairs.iter().position(|p| p.warning.is_some()))
            .unwrap_or(0);
        Some(Self {
            pairs,
            selected,
            visible: false,
        })
    }

    pub(super) fn paint(&self, painter: &Painter, display: Rect) {
        if self.visible {
            let layer = painter.with_clip_rect(display.intersect(painter.clip_rect()));
            for mark in &self.pairs[self.selected].marks {
                mark.draw(&layer, display);
            }
        }
    }

    pub(super) fn target(&self, display: Rect, at: Pos2) -> Option<[f32; 2]> {
        if !self.visible {
            return None;
        }
        let distance = |mark: &Mark| mark.position(display).distance(at);
        self.pairs[self.selected]
            .marks
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
            .filter(|mark| distance(mark) <= 10.)
            .map(Mark::percent)
    }

    pub(super) fn controls(&mut self, ui: &mut Ui) -> Option<[f32; 2]> {
        let mut inspect = None;
        ui.horizontal_wrapped(|ui| {
            if choice(ui, "Alignment", self.visible) {
                self.visible = !self.visible;
            }
            if self.visible {
                egui::ComboBox::from_id_salt("merge-alignment")
                    .selected_text(self.pairs[self.selected].title())
                    .width(150.)
                    .show_ui(ui, |ui| {
                        for (i, pair) in self.pairs.iter().enumerate() {
                            let mut title = pair.title();
                            if pair.warning.is_some() {
                                title.push_str("  ·  Check");
                            }
                            ui.selectable_value(&mut self.selected, i, title);
                        }
                    });
                let pair = &self.pairs[self.selected];
                if let Some(mark) = pair
                    .marks
                    .iter()
                    .find(|m| m.kind == Kind::Shifted)
                    .or_else(|| pair.marks.first())
                {
                    if ui
                        .button("Inspect mark")
                        .on_hover_text("Render the full merge and inspect this area")
                        .clicked()
                    {
                        inspect = Some(mark.percent());
                    }
                }
            } else {
                let flagged = self.pairs.iter().filter(|p| p.warning.is_some()).count();
                match flagged {
                    0 => note(ui, "No warnings in preview"),
                    1 => {
                        ui.colored_label(ui.visuals().warn_fg_color, "1 pair to check");
                    }
                    _ => {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!("{flagged} pairs to check"),
                        );
                    }
                }
            }
        });
        if self.visible {
            let pair = &self.pairs[self.selected];
            note(
                ui,
                format!(
                    "{} aligned   ·   {} shifted (rings)   ·   {} weak (crosses)",
                    pair.aligned, pair.shifted, pair.weak
                ),
            );
            if let Some(warning) = &pair.warning {
                note(ui, warning);
            }
        } else {
            note(ui, "Click to inspect full resolution. Drag to see frame 1.");
        }
        inspect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report() -> serde_json::Value {
        json!({"width":640,"height":380,"mode":"panorama","registration":[
            {"frame":2,"reference_frame":1,"aligned":58,"shifted":0,"weak":0,"marks":[]},
            {"frame":3,"reference_frame":2,"aligned":53,"shifted":1,"weak":1,
             "marks":[{"x":0.25,"y":0.5,"kind":"weak"},{"x":0.75,"y":0.25,"kind":"shifted"}],
             "warning":"Check for local motion"}]})
    }

    #[test]
    fn review_targets_the_visible_pair_in_letterboxed_coordinates() {
        let mut data = report();
        let read = |v: &serde_json::Value| {
            Review::read(v.to_string().as_bytes(), [640, 380], "panorama", 3)
        };
        let mut review = read(&data).unwrap();
        let image = Rect::from_min_size(egui::pos2(55., 120.), egui::vec2(320., 190.));
        let at = egui::pos2(296., 168.);
        assert_eq!(review.selected, 1);
        assert!(review.target(image, at).is_none());
        review.visible = true;
        assert_eq!(review.target(image, at), Some([75., 25.]));
        assert!(review.target(image, image.center()).is_none());
        review.selected = 0;
        assert!(review.target(image, at).is_none());
        data["registration"][1]["marks"][0]["y"] = json!(-0.1);
        assert!(read(&data).is_none());
        assert!(Review::read(report().to_string().as_bytes(), [640, 380], "hdr", 3).is_none());
        assert!(Review::read(report().to_string().as_bytes(), [380, 640], "panorama", 3).is_none());
    }

    #[test]
    fn marks_and_controls_fit_compact_and_wide_previews() {
        for (width, dark) in [(322., true), (820., false)] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut review =
                Review::read(report().to_string().as_bytes(), [640, 380], "panorama", 3).unwrap();
            for visible in [false, true] {
                review.visible = visible;
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 520.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        let rect = ui.allocate_space(egui::vec2(available, 210.)).1;
                        review.paint(ui.painter(), rect);
                        assert!(review.controls(ui).is_none());
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
            }
        }
    }
}
