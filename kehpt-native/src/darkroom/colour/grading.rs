//! A single large wheel keeps the target usable in a narrow inspector.
use super::*;
use kehpt_render::grading::{controls, hue_rgb, Grade, BALANCE, BLENDING, WHEELS};

fn polar(hue: f32, sat: f32) -> egui::Vec2 {
    let (sin, cos) = hue.to_radians().sin_cos();
    vec2(cos, -sin) * (sat / 100.)
}

fn read(v: &Value, key: &str) -> f32 {
    v[key]
        .as_f64()
        .unwrap_or(if key == BLENDING { 50. } else { 0. }) as f32
}

fn set_point(settings: &mut Value, index: usize, point: egui::Vec2) {
    let [hue, sat, _] = WHEELS[index];
    let amount = (point.length() * 100.).round().min(100.) as i32;
    // At the centre there is no angle. Remember the previous choice
    // so the numeric saturation slider can bring it back.
    if amount > 0 {
        let degrees = (-point.y)
            .atan2(point.x)
            .to_degrees()
            .round()
            .rem_euclid(360.);
        settings[hue] = json!(degrees as i32);
    }
    if amount as f32 != read(settings, sat) {
        settings[sat] = json!(amount);
    }
}

fn grade_strip(ui: &mut Ui, settings: &Value) {
    let grade = Grade::new(
        WHEELS.map(|keys| keys.map(|k| read(settings, k))),
        read(settings, BALANCE),
        read(settings, BLENDING),
    );
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), Sense::hover());
    response.on_hover_text("How the grade tints a neutral ramp from black to white");
    let mut mesh = egui::Mesh::default();
    for i in 0..=64_u32 {
        let rgb = [(i * 255 / 64) as u8; 3];
        let [red, g, b] = grade.as_ref().map_or(rgb, |grade| grade.apply(rgb));
        let colour = Color32::from_rgb(red, g, b);
        let x = egui::lerp(r.x_range(), i as f32 / 64.);
        mesh.colored_vertex(pos2(x, r.top()), colour);
        mesh.colored_vertex(pos2(x, r.bottom()), colour);
        if i > 0 {
            let k = i * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k, k - 1, k + 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn wheel(ui: &mut Ui, settings: &mut Value, index: usize) {
    let radius = ((ui.available_width() - 18.) / 2.).clamp(36., 79.);
    let center = ui
        .allocate_exact_size(
            vec2(ui.available_width(), radius * 2. + 20.),
            Sense::hover(),
        )
        .0
        .center();
    let rect = egui::Rect::from_center_size(center, vec2(radius, radius) * 2.);
    let response=ui.interact(rect,ui.id().with("wheel"),Sense::click_and_drag())
        .on_hover_text("Drag around the wheel for hue and outwards for saturation. Double-click to remove the tint.");
    let [hue, sat, _] = WHEELS[index];
    if response.double_clicked() {
        set_point(settings, index, egui::Vec2::ZERO);
    } else if response.dragged() || response.clicked() {
        if let Some(at) = response.interact_pointer_pos() {
            let point = (at - center) / radius;
            if response.dragged() || point.length() <= 1. {
                set_point(settings, index, point);
            }
        }
    }
    let painter = ui.painter();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, Color32::from_gray(155));
    for i in 0..96 {
        let angle = i as f32 * 3.75;
        let [r, g, b] = hue_rgb(angle).map(|c| (32. + 202. * c) as u8);
        mesh.colored_vertex(
            center + polar(angle, 100.) * radius,
            Color32::from_rgb(r, g, b),
        );
        mesh.add_triangle(0, i + 1, (i + 1) % 96 + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
    for offset in [vec2(0., radius), vec2(radius, 0.)] {
        painter.line_segment(
            [center - offset, center + offset],
            (1., Color32::from_black_alpha(50)),
        );
    }
    painter.circle_stroke(center, radius * 0.5, (1., Color32::from_black_alpha(45)));
    painter.circle_stroke(center, radius, (1., theme::sub(ui)));
    let target = center + polar(read(settings, hue), read(settings, sat)) * radius;
    painter.line_segment([center, target], (1.5, Color32::from_black_alpha(140)));
    painter.circle_stroke(target, 6., (4., Color32::BLACK));
    painter.circle_stroke(target, 6., (2., Color32::WHITE));
}

fn reset(settings: &mut Value, keys: impl Iterator<Item = &'static str>) {
    if let Some(map) = settings.as_object_mut() {
        for k in keys {
            map.remove(k);
        }
    }
}

impl Panel {
    pub(in crate::darkroom) fn grading(&mut self, ui: &mut Ui, settings: &mut Value) {
        let names = ["Shadows", "Midtones", "Highlights", "Global"];
        for pair in [0, 2] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let w = ((ui.available_width() - 4.) * 0.5).floor();
                for i in [pair, pair + 1] {
                    let modified = WHEELS[i].iter().any(|key| read(settings, key) != 0.);
                    let label = if modified {
                        format!("{} •", names[i])
                    } else {
                        names[i].to_owned()
                    };
                    if ui
                        .add_sized(
                            [w, 26.],
                            Button::new(RichText::new(label).size(12.)).selected(self.wheel == i),
                        )
                        .clicked()
                    {
                        self.wheel = i;
                    }
                }
            });
        }
        ui.push_id(self.wheel, |ui| {
            wheel(ui, settings, self.wheel);
            for (key, (label, range)) in WHEELS[self.wheel].into_iter().zip([
                ("Hue", 0.0..=360.),
                ("Saturation", 0.0..=100.),
                ("Luminance", -100.0..=100.),
            ]) {
                Room::slider(ui, settings, key, label, range, 0.);
            }
        });
        if self.wheel != 3 {
            ui.separator();
            Room::slider(ui, settings, BLENDING, "Blending", 0.0..=100., 50.);
            Room::slider(ui, settings, BALANCE, "Balance", -100.0..=100., 0.);
        }
        ui.add_space(3.);
        grade_strip(ui, settings);
        ui.add_space(3.);
        ui.horizontal_wrapped(|ui| {
            let keys = WHEELS[self.wheel];
            let modified = keys.iter().any(|key| read(settings, key) != 0.);
            if ui
                .add_enabled(modified, Button::new("Reset wheel"))
                .clicked()
            {
                reset(settings, keys.into_iter());
            }
            let any = controls().any(|field| read(settings, field.key) != field.default as f32);
            if ui.add_enabled(any, Button::new("Reset grade")).clicked() {
                reset(settings, controls().map(|c| c.key));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_round_trip_centre_and_resets_preserve_the_other_edits() {
        let mut v = json!({"contrast":1.1,"grade_global_lum":16,"grade_balance":22});
        for angle in 0..360 {
            set_point(&mut v, 0, polar(angle as f32, 67.));
            assert_eq!(v["grade_shadow_hue"], angle);
            assert_eq!(v["grade_shadow_sat"], 67);
        }
        set_point(&mut v, 0, vec2(0., -1.6));
        assert_eq!(v["grade_shadow_hue"], 90);
        assert_eq!(v["grade_shadow_sat"], 100);
        set_point(&mut v, 0, egui::Vec2::ZERO);
        assert_eq!(v["grade_shadow_hue"], 90);
        assert_eq!(v["grade_shadow_sat"], 0);
        reset(&mut v, WHEELS[0].into_iter());
        assert_eq!(
            v,
            json!({"contrast":1.1,"grade_global_lum":16,"grade_balance":22})
        );
        reset(&mut v, controls().map(|c| c.key));
        assert_eq!(v, json!({"contrast":1.1}));
    }

    #[test]
    fn grade_fits_compact_and_wide_without_changing_values() {
        let ctx = Context::default();
        theme::install(&ctx);
        for (width, high) in [(230., true), (340., false)] {
            theme::appearance(&ctx, high);
            for theme in [egui::Theme::Light, egui::Theme::Dark] {
                ctx.set_theme(theme);
                let original = json!({"grade_shadow_hue":360,"grade_shadow_sat":70,"grade_global_lum":-52,"grade_blending":35});
                let mut v = original.clone();
                for wheel in 0..4 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 800.),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            Panel {
                                wheel,
                                ..Default::default()
                            }
                            .grading(ui, &mut v);
                            assert!(ui.min_rect().width() <= available + 1.);
                        });
                    });
                    assert_eq!(v, original);
                }
            }
        }
    }
}
