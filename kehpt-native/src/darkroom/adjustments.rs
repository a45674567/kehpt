//! Develop sections and shared numeric adjustment controls.
use super::*;
use egui::{vec2, Align, Button, Layout};
use icons::Icon;

fn section_state(title: &str, v: &Value) -> &'static str {
    let off = |k: &str| v[k] == false;
    let pair = |a: &str, b: &str| match (off(a), off(b)) {
        (false, false) => "",
        (true, true) => "Off",
        _ => "1 off",
    };
    match title {
        "Light" if off("enable_curves") && off("enable_regions") => "Curves off",
        "Light" if off("enable_curves") => "Points off",
        "Light" if off("enable_regions") => "Regions off",
        "Curve" => pair("enable_curves", "enable_regions"),
        "Colour" if v["look"] != "mono" && off("enable_mixer") => "Mixer off",
        "Colour" if v["linear"]["negative"].is_object() => {
            if v["linear"]["negative"]["enabled"] == false {
                "Film off"
            } else {
                "Negative"
            }
        }
        "Effects" => pair("enable_vignette", "enable_grain"),
        _ => kehpt_render::panels::ALL
            .iter()
            .find(|p| p.label == title && off(p.key))
            .map_or("", |_| "Off"),
    }
}

// Call inside the group scope so its switch stays interactive and only
// the following controls in this section become inactive.
pub(super) fn panel_switch(ui: &mut Ui, settings: &mut Value, key: &str) {
    let panel = kehpt_render::panels::ALL
        .iter()
        .find(|p| p.key == key)
        .unwrap();
    let mut enabled = settings[key].as_bool().unwrap_or(true);
    if ui
        .checkbox(&mut enabled, format!("Use {}", panel.label))
        .on_hover_text("Turn off to compare without these adjustments. Your settings stay saved.")
        .changed()
    {
        if enabled {
            settings.as_object_mut().unwrap().remove(key);
        } else {
            settings[key] = json!(false);
        }
    }
    if !enabled {
        ui.disable();
    }
}

fn fold(ui: &mut Ui, title: &str, nested: bool, status: &str, body: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(("develop", title));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        matches!(title, "Light" | "B&W mix" | "Presence" | "Effects"),
    );
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if nested { 30. } else { 38. }),
        egui::Sense::click(),
    );
    if response.clicked() {
        state.toggle(ui);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::CollapsingHeader,
            true,
            state.is_open(),
            title,
        )
    });
    let p = ui.painter();
    if nested || response.hovered() || response.has_focus() {
        p.rect_filled(
            r.expand2(vec2(5., 0.)),
            4.,
            if response.hovered() || response.has_focus() {
                ui.visuals().widgets.active.bg_fill
            } else {
                theme::raised(ui)
            },
        );
    }
    if nested {
        icons::paint(
            p,
            egui::Rect::from_center_size(r.left_center() + vec2(10., 0.), vec2(19., 19.)),
            Icon::Curve,
            theme::sub(ui),
        );
    } else {
        p.hline(r.expand(22.).x_range(), r.top(), (1., theme::raised(ui)));
    }
    let arrow = r.left_center() + vec2(if nested { r.width() - 9. } else { 6. }, 0.);
    let points = if state.is_open() {
        [(-4., -2.), (0., 2.), (4., -2.)]
    } else {
        [(-2., -4.), (2., 0.), (-2., 4.)]
    };
    p.add(egui::Shape::line(
        points
            .into_iter()
            .map(|(x, y)| arrow + vec2(x, y))
            .collect(),
        (1.2, theme::sub(ui)),
    ));
    p.text(
        r.left_center() + vec2(if nested { 29. } else { 20. }, 0.),
        egui::Align2::LEFT_CENTER,
        title,
        theme::bold(if nested { 13. } else { 14. }),
        theme::paper(ui),
    );
    if !status.is_empty() {
        p.text(
            r.right_center() - vec2(if nested { 24. } else { 4. }, 0.),
            egui::Align2::RIGHT_CENTER,
            status,
            theme::bold(12.),
            theme::sub(ui),
        );
    }
    state.show_body_unindented(ui, body);
}
impl Room {
    pub(super) fn adjustments(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 22.;
        ui.spacing_mut().button_padding = vec2(6., 3.);
        ui.spacing_mut().item_spacing = vec2(5., 5.);
        let mut settings = self.photos[self.active]["settings"].clone();
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Edit").font(theme::bold(16.)));
            self.sync_buttons(ui);
        });
        ui.horizontal(|ui| {
            for (title, redo) in [("Undo", false), ("Redo", true)] {
                let available = if redo { &self.redo } else { &self.changes };
                if ui
                    .add_enabled(
                        available.iter().any(|(i, _)| *i == self.active),
                        Button::new(RichText::new(title).font(theme::bold(11.))),
                    )
                    .clicked()
                {
                    self.undo(redo);
                    settings = self.photos[self.active]["settings"].clone();
                }
            }
            let mono = settings["look"] == "mono";
            if ui
                .add(Button::new(RichText::new("B&W").font(theme::bold(11.))).selected(mono))
                .clicked()
            {
                settings["look"] = json!(if mono { "neutral" } else { "mono" });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(RichText::new("Reset").font(theme::bold(11.)))
                    .clicked()
                {
                    settings = json!({})
                }
            });
        });
        ui.add_space(6.);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Profile").color(theme::sub(ui)));
            let look = settings["look"].as_str().unwrap_or("neutral").to_owned();
            let options = [("neutral", "Colour"), ("warm", "Warm"), ("mono", "B&W")];
            egui::ComboBox::from_id_salt("profile")
                .width(95.)
                .selected_text(
                    options
                        .iter()
                        .find(|(key, _)| *key == look)
                        .map_or(look.as_str(), |(_, name)| *name),
                )
                .show_ui(ui, |ui| {
                    for (key, name) in options {
                        if ui.selectable_label(key == look, name).clicked() {
                            settings["look"] = json!(key);
                        }
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let cropped = settings["crop"].is_array()
                    || settings["rotation"].is_array()
                    || val(&settings, "distortion") != 0;
                if ui
                    .add_enabled(
                        self.ready(),
                        Button::new(if cropped { "Edit crop" } else { "Crop" }),
                    )
                    .on_hover_text("Crop, straighten or correct lens distortion (R)")
                    .clicked()
                {
                    self.begin_crop();
                }
            });
        });
        ui.add_space(4.);
        for (title, controls) in [
            (
                "Light",
                &[
                    ("exposure", "Exposure", -4., 4.),
                    ("contrast", "Contrast", 0., 2.),
                    ("highlights", "Highlights", -100., 100.),
                    ("shadows", "Shadows", -100., 100.),
                    ("whites", "Whites", -100., 100.),
                    ("blacks", "Blacks", -100., 100.),
                ][..],
            ),
            (
                "Colour",
                &[
                    ("vibrance", "Vibrance", -100., 100.),
                    ("saturation", "Saturation", 0., 2.),
                ][..],
            ),
            (
                "Presence",
                &[
                    ("texture", "Texture", -100., 100.),
                    ("clarity", "Clarity", -100., 100.),
                    ("dehaze", "Dehaze", -100., 100.),
                ][..],
            ),
            ("Colour grading", &[][..]),
            ("Calibration", &[][..]),
            ("Noise reduction", &[][..]),
            (
                "Sharpening",
                &[
                    ("sharpen", "Amount", 0., 150.),
                    ("sharpen_radius", "Radius (px)", 0.5, 3.),
                    ("sharpen_detail", "Detail", 0., 100.),
                    ("sharpen_masking", "Masking", 0., 100.),
                ][..],
            ),
            (
                "Effects",
                &[
                    ("vignette", "Vignette", -100., 100.),
                    ("midpoint", "Midpoint", 0., 100.),
                    ("feather", "Feather", 0., 100.),
                    ("roundness", "Roundness", -100., 100.),
                    ("protect", "Protect", 0., 100.),
                    ("grain", "Grain", 0., 100.),
                    ("grain_size", "Size", 0., 100.),
                    ("roughness", "Roughness", 0., 100.),
                ][..],
            ),
        ] {
            if title == "Colour" && settings["look"] == "mono" {
                fold(
                    ui,
                    "B&W mix",
                    false,
                    section_state("B&W mix", &settings),
                    |ui| {
                        panel_switch(ui, &mut settings, "enable_bw");
                        colour::monochrome(ui, &mut settings)
                    },
                );
                fold(
                    ui,
                    "Colour",
                    false,
                    section_state("Colour", &settings),
                    |ui| self.balance_panel(ui, &mut settings),
                );
                continue;
            }
            fold(ui, title, false, section_state(title, &settings), |ui| {
                if title == "Colour" {
                    self.balance_panel(ui, &mut settings);
                }
                if matches!(title, "Sharpening" | "Noise reduction") {
                    let label = if self.detail.enabled {
                        "Return to Fit"
                    } else {
                        "Inspect at 1:1"
                    };
                    if ui
                        .button(label)
                        .on_hover_text("Toggle actual pixels (Z)")
                        .clicked()
                    {
                        self.toggle_actual_pixels();
                    }
                    ui.add_space(4.);
                }
                if let Some(panel) = kehpt_render::panels::ALL.iter().find(|p| p.label == title) {
                    panel_switch(ui, &mut settings, panel.key);
                }
                if title == "Calibration" {
                    let controls = kehpt_render::calibration::CONTROLS;
                    let (key, label, _) = controls[0];
                    self.adjustment(ui, &mut settings, key, label, -100., 100.);
                    for (title, pair) in ["Red primary", "Green primary", "Blue primary"]
                        .into_iter()
                        .zip(controls[1..].as_chunks::<2>().0)
                    {
                        ui.add_space(4.);
                        ui.separator();
                        ui.strong(title);
                        for (name, &(key, _, _)) in ["Hue", "Saturation"].into_iter().zip(pair) {
                            self.adjustment(ui, &mut settings, key, name, -100., 100.);
                        }
                    }
                }
                if title == "Noise reduction" {
                    for (key, name, default) in kehpt_render::noise::CONTROLS {
                        if key == "noise_color" {
                            ui.add_space(4.);
                            if settings["look"] == "mono" {
                                ui.weak("Colour settings are saved for colour photos.");
                                break;
                            }
                            ui.separator();
                        }
                        Self::slider(
                            ui,
                            &mut settings,
                            key,
                            name,
                            0.0..=100.0,
                            f64::from(default),
                        );
                    }
                }
                if title == "Effects" {
                    for group in ["enable_vignette", "enable_grain"] {
                        ui.scope(|ui| {
                            panel_switch(ui, &mut settings, group);
                            for &(key, name, low, high) in controls {
                                if kehpt_render::panels::switch_for(key) == Some(group) {
                                    self.adjustment(ui, &mut settings, key, name, low, high);
                                }
                            }
                        });
                    }
                } else {
                    for &(key, name, low, high) in controls {
                        self.adjustment(ui, &mut settings, key, name, low, high);
                    }
                }
                if title == "Light" {
                    ui.add_space(4.);
                    fold(ui, "Curve", true, section_state("Curve", &settings), |ui| {
                        self.colour.curve(ui, &mut settings)
                    });
                }
                if title == "Colour" {
                    self.colour_controls(ui, &mut settings);
                } else if title == "Colour grading" {
                    self.colour.grading(ui, &mut settings);
                }
                ui.add_space(6.);
            });
        }
        self.adjust(settings);
    }
    pub(super) fn adjustment(
        &self,
        ui: &mut Ui,
        settings: &mut Value,
        key: &str,
        name: &str,
        low: f64,
        high: f64,
    ) {
        let default = self.info["defaults"][key].as_f64().unwrap_or_default();
        Self::slider(ui, settings, key, name, low..=high, default);
    }
    pub(super) fn slider(
        ui: &mut Ui,
        settings: &mut Value,
        key: &str,
        name: &str,
        range: std::ops::RangeInclusive<f64>,
        default: f64,
    ) {
        let (low, high) = range.into_inner();
        let prior = settings[key].as_f64().unwrap_or(default);
        let mut value = prior;
        let (step, precision) = if matches!(key, "sharpen_radius" | "range") {
            (0.1, 1)
        } else if high <= 4. {
            (0.01, 2)
        } else {
            (1., 0)
        };
        let mut changed = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.spacing_mut().interact_size.y = 20.;
            ui.spacing_mut().button_padding = vec2(2., 1.);
            let label_id = ui.horizontal(|ui| {
                let label = ui
                    .add(
                        egui::Label::new(RichText::new(name).size(12.5))
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text(match key {
                        "range" => "Stops from clear film to white in the positive. Raise to recover more dense highlight detail.",
                        "gamma" => "Film contrast. Raise to brighten midtones while keeping black and white fixed.",
                        "calibration_tint" => "Move shadows toward green or magenta. Midtones and highlights stay neutral.",
                        "calibration_red_hue" => "Shift the red primary toward magenta or yellow.",
                        "calibration_green_hue" => "Shift the green primary toward yellow or cyan.",
                        "calibration_blue_hue" => "Shift the blue primary toward cyan or magenta.",
                        _ if key.starts_with("calibration_") => "Adjust this primary across all colours that contain it. Double-click to reset.",
                        "texture" => "Soften or enhance fine detail. Check at 1:1. Double-click to reset.",
                        "clarity" => "Soften or strengthen contrast across larger shapes. Double-click to reset.",
                        "noise_luma" => "Reduce brightness noise in shadows and smooth areas. Check at 1:1.",
                        "noise_luma_detail" => "Raise to preserve small textures. Lower to smooth more grain.",
                        "noise_luma_contrast" => "Keep local contrast as you increase Luminance.",
                        "noise_color" => "Reduce coloured speckles while protecting brightness detail.",
                        "noise_color_detail" => "Raise to preserve fine colour boundaries.",
                        "noise_color_smoothness" => "Raise to smooth wider patches of colour noise.",
                        "dehaze" => "Raise to reduce haze or lower to add mist. Check shadows and sky at 1:1. Double-click to reset.",
                        "sharpen" => "Strengthen edges. Zero turns sharpening off without resetting the other controls.",
                        "sharpen_radius" => "Use a small radius for fine detail and a larger one for broader edges.",
                        "sharpen_detail" => "Bring out fine texture. High values can also emphasise noise.",
                        "sharpen_masking" => "Raise to protect smooth areas such as skin and sky.",
                        _ => "Double-click to reset",
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let w = &mut ui.visuals_mut().widgets.inactive;
                    w.weak_bg_fill = Color32::TRANSPARENT;
                    w.bg_stroke = egui::Stroke::NONE;
                    let number = ui.add(
                        egui::DragValue::new(&mut value)
                            .speed(step)
                            .range(low..=high)
                            .clamp_existing_to_range(false)
                            .fixed_decimals(precision)
                            .custom_formatter(move |n, _| {
                                if n > 0. && low < 0. {
                                    format!("+{n:.precision$}")
                                } else {
                                    format!("{n:.precision$}")
                                }
                            }),
                    );
                    changed = number.labelled_by(label.id).changed();
                });
                if label.double_clicked() {
                    value = default;
                    changed = true;
                }
                label.id
            }).inner;
            // Preserve egui's keyboard and pointer handling under the thin custom track.
            let slider = ui
                .scope(|ui| {
                    ui.set_opacity(0.);
                    ui.spacing_mut().slider_width = ui.available_width();
                    ui.add(
                        egui::Slider::new(&mut value, low..=high)
                            .clamping(egui::SliderClamping::Edits)
                            .step_by(step)
                            .show_value(false),
                    )
                })
                .inner.labelled_by(label_id);
            changed |= slider.changed();
            if slider.double_clicked() {
                value = default;
                changed = true;
            }
            let r = slider.rect;
            let x = egui::lerp(
                r.shrink2(vec2(r.height() / 2.5, 0.)).x_range(),
                ((value - low) / (high - low)).clamp(0., 1.) as f32,
            );
            let active = slider.hovered() || slider.has_focus() || slider.dragged();
            let ink = if active { accent(ui) } else { theme::sub(ui) };
            ui.painter()
                .hline(r.x_range(), r.center().y, (1.5, ink.gamma_multiply(0.48)));
            ui.painter().circle(
                egui::pos2(x, r.center().y),
                if active { 8.5 } else { 7.5 },
                theme::bg(ui),
                (1.65, ink),
            );
        });
        // Egui may round while laying out a stepped slider. A passive
        // visit to Develop must never dirty a Lightroom version.
        let rounded = (value / step).round() * step;
        if changed && (rounded - prior).abs() > 1e-8 {
            settings[key] = if step == 1. {
                json!(rounded as i64)
            } else {
                json!((rounded * 100.).round() / 100.)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn showing_develop_does_not_save_a_spurious_edit() {
        let ctx = Context::default();
        theme::install(&ctx);
        let settings = json!({"linear":{"negative":{"base":[0.8,0.42,0.16],"range":4.25,"gamma":0.735}},"exposure":0.125,"contrast":1.08,"shadows":16,"highlights":106,"whites":-52,"blacks":23,"texture":-100,"clarity":100,"dehaze":-38,"sharpen":115,"sharpen_radius":1.6,"sharpen_masking":69,"sharpen_detail":54,"noise_luma":98,"noise_color":85,"noise_color_smoothness":0,"calibration_tint":-18,"calibration_green_sat":60,"calibration_blue_hue":-44,"enable_noise":false,"enable_regions":false,"enable_grain":false,"enable_grading":false});
        let mut room = Room {
            photos: vec![json!({"settings":settings})],
            ..Default::default()
        };
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            ctx.set_theme(theme);
            for (width, high) in [(260., true), (340., false)] {
                theme::appearance(&ctx, high);
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 900.),
                        )),
                        ..Default::default()
                    };
                    let output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            for title in [
                                "Sharpening",
                                "Noise reduction",
                                "Calibration",
                                "Colour grading",
                                "Curve",
                                "Colour",
                            ] {
                                let id = ui.make_persistent_id(("develop", title));
                                let mut fold =
                                egui::collapsing_header::CollapsingState::load_with_default_open(
                                    ctx, id, true,
                                );
                                fold.set_open(true);
                                fold.store(ctx);
                            }
                            room.adjustments(ui);
                            let used = ui.min_rect().width();
                            assert!(used <= available + 1., "Used {used} of {available}");
                        });
                    });
                    assert!(!output.shapes.is_empty());
                }
            }
        }
        assert_eq!(room.photos[0]["settings"], settings);
        assert!(room.pending.is_empty());
    }
}
