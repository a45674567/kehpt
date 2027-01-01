//! Keep a single unrotated preview texture while the angle is changing.
use super::*;
use kehpt_render::framing::Rotation;

#[derive(Default)]
pub(super) struct Straighten {
    pub rotation: Rotation,
    pub distortion: Distortion,
    pub grid: bool,
    guide: bool,
    start: Option<Pos2>,
    note: &'static str,
}

pub(in crate::darkroom) fn paint(
    painter: &egui::Painter,
    texture: egui::TextureId,
    target: Rect,
    rotation: Rotation,
    distortion: Distortion,
) {
    let map = rotation
        .mapping(f64::from(target.width()) / f64::from(target.height()))
        .with_distortion(distortion);
    let mesh = preview_mesh(texture, target, map, distortion.amount() != 0);
    painter.add(egui::Shape::mesh(mesh));
}

// Interpolate texture coordinates over small triangles during slider drags.
// Affine transforms still need just two triangles. The engine uses the
// continuous mapping at every pixel for the saved version.
fn preview_mesh(texture: egui::TextureId, target: Rect, map: Mapping, curved: bool) -> egui::Mesh {
    let n: u32 = if curved { 80 } else { 1 };
    let mut mesh = egui::Mesh::with_texture(texture);
    mesh.vertices.reserve(((n + 1) * (n + 1)) as usize);
    mesh.indices.reserve((6 * n * n) as usize);
    for y in 0..=n {
        for x in 0..=n {
            let a = f64::from(x) / f64::from(n);
            let b = f64::from(y) / f64::from(n);
            let [u, v] = map.source([a, b]);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: target.min + target.size() * vec2(a as f32, b as f32),
                uv: pos2(u as f32, v as f32),
                color: Color32::WHITE,
            });
            if x < n && y < n {
                let i = y * (n + 1) + x;
                let j = i + n + 1;
                mesh.indices
                    .extend_from_slice(&[i, i + 1, j + 1, i, j + 1, j]);
            }
        }
    }
    mesh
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
    pub fn new(rotation: Rotation, distortion: Distortion) -> Self {
        Self {
            rotation,
            distortion,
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
        ui.horizontal_wrapped(|ui| {
            ui.label("Lens distortion");
            let mut value = self.distortion.amount();
            ui.weak("Pincushion");
            let slider = ui
                .add(egui::Slider::new(&mut value, -100..=100))
                .on_hover_text(
                    "Move left for lines that bow inward, right for lines that bow outward.",
                );
            if slider.changed() {
                self.stop();
                self.distortion = Distortion::checked(value).unwrap_or_default();
            }
            ui.weak("Barrel");
            if ui
                .add_enabled(value != 0, egui::Button::new("Zero distortion"))
                .clicked()
            {
                self.distortion = Distortion::default();
            }
            ui.toggle_value(&mut self.grid, "Fine grid")
                .on_hover_text("Show ten divisions to check straight edges");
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
    fn live_mesh_tracks_the_continuous_sample_within_half_a_pixel() {
        let target = Rect::from_min_size(Pos2::ZERO, vec2(1600., 1000.));
        let texture = egui::TextureId::Managed(0);
        for amount in [-100, 0, 100] {
            let map = Rotation {
                turns: 3,
                angle: 275,
                mirrored: true,
            }
            .mapping(1.6)
            .with_distortion(Distortion::checked(amount).unwrap());
            let mesh = preview_mesh(texture, target, map, amount != 0);
            assert_eq!(mesh.vertices.len(), if amount == 0 { 4 } else { 81 * 81 });
            for t in mesh.indices.as_chunks::<3>().0 {
                let mut uv = Vec2::ZERO;
                let mut pos = Vec2::ZERO;
                for &i in t {
                    let vertex = &mesh.vertices[i as usize];
                    uv += vertex.uv.to_vec2() / 3.;
                    pos += vertex.pos.to_vec2() / 3.;
                }
                let p = pos / target.size();
                let [x, y] = map.source([p.x.into(), p.y.into()]);
                assert!((uv - vec2(x as f32, y as f32)).length() * 1600. < 0.5);
            }
        }
    }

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
