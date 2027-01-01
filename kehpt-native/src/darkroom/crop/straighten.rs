//! Keep a single unrotated preview texture while the angle is changing.
use super::*;
use kehpt_render::framing::Rotation;

#[derive(Default)]
pub(super) struct Straighten {
    pub rotation: Rotation,
    guide: bool,
    start: Option<Pos2>,
    note: &'static str,
}

pub(in crate::darkroom) fn paint(
    painter: &egui::Painter,
    texture: egui::TextureId,
    target: Rect,
    rotation: Rotation,
) {
    let map = rotation.mapping(f64::from(target.width() / target.height()));
    let mut mesh = egui::Mesh::with_texture(texture);
    for (pos, corner) in [
        (target.left_top(), [0., 0.]),
        (target.right_top(), [1., 0.]),
        (target.right_bottom(), [1., 1.]),
        (target.left_bottom(), [0., 1.]),
    ] {
        let [u, v] = map.source(corner);
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: pos2(u as f32, v as f32),
            color: Color32::WHITE,
        });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

fn correction(delta: Vec2) -> Option<i16> {
    if delta.length() < 24. {
        return None;
    }
    // Either direction is valid. Align the nearest horizontal or vertical.
    let degrees = delta.y.atan2(delta.x).to_degrees();
    Some((((degrees / 90.).round() * 90. - degrees) * 100.).round() as i16)
}

impl Straighten {
    pub fn new(rotation: Rotation) -> Self {
        Self {
            rotation,
            ..Default::default()
        }
    }
    pub fn stop(&mut self) {
        self.guide = false;
        self.start = None;
        self.note = "";
    }
    pub fn active(&self) -> bool {
        self.guide
    }
    pub fn hint(&self) -> &'static str {
        if !self.note.is_empty() {
            self.note
        } else if self.guide {
            "Drag along a horizon or vertical edge. Esc returns to cropping."
        } else {
            "Drag the handles to resize. Drag inside or use arrow keys to move."
        }
    }
    pub(super) fn controls(&mut self, ui: &mut Ui) -> Option<FrameAction> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("Rotate");
            for (dir, text) in [(-1, "90° left"), (1, "90° right")] {
                if ui.button(text).clicked() {
                    action = Some(FrameAction::Turn(dir));
                }
            }
            if ui
                .button("Flip horizontal")
                .on_hover_text("Swap left and right")
                .clicked()
            {
                action = Some(FrameAction::FlipHorizontal);
            }
            if ui
                .button("Flip vertical")
                .on_hover_text("Swap top and bottom")
                .clicked()
            {
                action = Some(FrameAction::FlipVertical);
            }
            // Keep the slider, numeric value and guide on one row.
            if ui.max_rect().width() < 900. {
                ui.end_row();
            } else {
                ui.separator();
            }
            ui.label("Straighten");
            let mut degrees = f64::from(self.rotation.angle) / 100.;
            let response = ui.add(
                egui::Slider::new(&mut degrees, -45.0..=45.)
                    .fixed_decimals(2)
                    .suffix("°")
                    .step_by(0.01),
            );
            if response.changed() {
                self.stop();
                self.rotation.angle = (degrees * 100.).round() as i16;
            }
            if ui
                .selectable_label(self.guide, "Draw line")
                .on_hover_text("Level a horizon or vertical edge")
                .clicked()
            {
                let enable = !self.guide;
                self.stop();
                self.guide = enable;
            }
            if ui
                .add_enabled(self.rotation.angle != 0, egui::Button::new("Zero angle"))
                .clicked()
            {
                self.stop();
                self.rotation.angle = 0;
            }
        });
        action
    }
    pub fn draw(&mut self, ui: &mut Ui, photo: Rect, rsp: &egui::Response) {
        if rsp.hovered() || rsp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if rsp.drag_started() {
            self.start = ui
                .input(|i| i.pointer.press_origin())
                .filter(|p| photo.contains(*p));
            self.note = "";
        }
        let current = rsp.interact_pointer_pos();
        let end = ui
            .input(|i| Drag::position(&i.events, current))
            .map(|p| photo.clamp(p));
        if let (Some(start), Some(end)) = (self.start, end) {
            let painter = ui.painter();
            painter.line_segment([start, end], (4., Color32::BLACK));
            painter.line_segment([start, end], (2., Color32::WHITE));
            for p in [start, end] {
                painter.circle(p, 4., Color32::WHITE, (1., Color32::BLACK));
            }
            let delta = correction(end - start);
            if let Some(value) = delta {
                painter.text(
                    (start + end.to_vec2()) * 0.5 - vec2(0., 14.),
                    egui::Align2::CENTER_BOTTOM,
                    format!("{:+.2}°", f32::from(value) / 100.),
                    theme::bold(15.),
                    Color32::WHITE,
                );
            }
            if rsp.drag_stopped() {
                self.start = None;
                match delta.map(|d| self.rotation.angle + d) {
                    Some(angle @ -4500..=4500) => {
                        self.rotation.angle = angle;
                        self.stop();
                    }
                    Some(_) => {
                        self.note =
                            "The correction exceeds 45°. Zero the angle or turn the photo first."
                    }
                    None => self.note = "Draw a longer line to set the angle.",
                }
                ui.ctx().request_repaint();
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.start = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn either_end_of_a_horizon_or_vertical_edge_can_start_the_line() {
        for delta in [
            vec2(100., 10.),
            vec2(-100., -10.),
            vec2(-10., 100.),
            vec2(10., -100.),
        ] {
            assert_eq!(correction(delta), Some(-571));
        }
        assert_eq!(correction(vec2(100., -10.)), Some(571));
        assert_eq!(correction(vec2(10., -2.)), None);
    }
}
