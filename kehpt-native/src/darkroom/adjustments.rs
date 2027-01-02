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
        let dragging_grade = self.module == Module::Develop
            && self.view == View::Loupe
            && !self.detail.enabled
            && !self.clipping
            && ui.input(|input| input.pointer.primary_down())
            && (settings["exposure"] != self.photos[self.active]["settings"]["exposure"]
                || pictures::gpu::colour_drag(ui.ctx(), &self.photos[self.active], &settings));
        if dragging_grade {
            self.pictures.grade_drag(ui.ctx(), self.active, &settings);
        }
        self.adjust(settings);
        if dragging_grade && self.photos[self.active]["legacy"] != true {
            self.pictures.trace_grade_drag(self.active);
        }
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
        let (step, precision) = if matches!(key, "sharpen_radius" | "range") {
            (0.1, 1)
        } else if high <= 4. {
            (0.01, 2)
        } else {
            (1., 0)
        };
        let Some(value) = (Numeric {
            key,
            name,
            step,
            precision,
            default,
            suffix: "",
        })
        .edit(ui, prior, low..=high) else {
            return;
        };
        // Egui may round while laying out a stepped slider. A passive
        // visit to Develop must never dirty a Lightroom version.
        let rounded = (value / step).round() * step;
        if (rounded - prior).abs() > 1e-8 {
            settings[key] = if step == 1. {
                json!(rounded as i64)
            } else {
                json!((rounded * 100.).round() / 100.)
            };
        }
    }
}

struct Numeric<'a> {
    key: &'a str,
    name: &'a str,
    step: f64,
    precision: usize,
    default: f64,
    suffix: &'a str,
}

impl Numeric<'_> {
    fn edit(self, ui: &mut Ui, prior: f64, range: std::ops::RangeInclusive<f64>) -> Option<f64> {
        let Self {
            key,
            name,
            step,
            precision,
            default,
            suffix,
        } = self;
        let (low, high) = range.into_inner();
        let mut changed = false;
        let mut value = prior;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.spacing_mut().interact_size.y = 24.;
            ui.spacing_mut().button_padding = vec2(2., 1.);
            let label_id = ui.horizontal(|ui| {
                // Keep the exact value aligned at the right edge. Longer
                // labels may wrap without pushing it out of a narrow panel.
                let label_width=(ui.available_width()-76.).max(24.);
                let label = ui
                    .add_sized([label_width,24.],
                        egui::Label::new(RichText::new(name).size(12.5))
                            .wrap()
                            .halign(Align::Min)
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
                            .suffix(suffix)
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
            changed |= track(ui, &mut value, low..=high, step, default, ui.available_width(), label_id).changed();
        });
        (changed && (value - prior).abs() > 1e-8).then_some(value)
    }
}

pub(super) fn percent(
    ui: &mut Ui,
    name: &str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
    step: f64,
) -> Option<f64> {
    Numeric {
        key: "",
        name,
        step,
        precision: if step < 0.1 {
            2
        } else if step < 1. {
            1
        } else {
            0
        },
        default,
        suffix: "%",
    }
    .edit(ui, value, range)
}

pub(super) fn track_rail(r: egui::Rect) -> egui::Rangef {
    r.x_range().shrink(r.height() / 2.5)
}

pub(super) fn track(
    ui: &mut Ui,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    default: f64,
    width: f32,
    label: egui::Id,
) -> egui::Response {
    let (low, high) = range.clone().into_inner();
    let slider = track_input(ui, value, range, step, default, width, label);
    let r = slider.rect;
    let rail = track_rail(r);
    let x = |n: f64| egui::lerp(rail, ((n - low) / (high - low)).clamp(0., 1.) as f32);
    let center = egui::pos2(x(*value), r.center().y);
    let active = slider.hovered() || slider.dragged();
    let ink = if active || slider.has_focus() {
        accent(ui)
    } else {
        theme::paper(ui)
    };
    let painter = ui.painter();
    painter.hline(rail, center.y, (1.5, theme::sub(ui).gamma_multiply(0.62)));
    if low < default && default < high {
        painter.vline(
            x(default),
            center.y - 3.5..=center.y + 3.5,
            (1., theme::sub(ui)),
        );
    }
    painter.circle_filled(center, if active { 5.5 } else { 4.5 }, ink);
    if slider.has_focus() {
        painter.circle_stroke(center, 8., (1.5, ink));
    }
    slider
}

// Keep egui's native slider for input, focus and accessibility. Paint over
// its full hit area, using the same circular handle inset as egui 0.31.
pub(super) fn track_input(
    ui: &mut Ui,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    default: f64,
    width: f32,
    label: egui::Id,
) -> egui::Response {
    let (low, high) = range.into_inner();
    let mut slider = ui
        .scope(|ui| {
            ui.set_opacity(0.);
            ui.spacing_mut().interact_size.y = 24.;
            ui.spacing_mut().slider_width = width;
            ui.add(
                egui::Slider::new(value, low..=high)
                    .handle_shape(egui::style::HandleShape::Circle)
                    .clamping(egui::SliderClamping::Edits)
                    .step_by(step)
                    .show_value(false),
            )
        })
        .inner
        .labelled_by(label);
    // Native thumbs use drag sense. A pair of rapid clicks on different
    // tracks must not reset either one, even if egui counts a double-click.
    let button = egui::PointerButton::Primary;
    if slider.hovered() && ui.input(|i| i.pointer.button_clicked(button)) {
        let key = egui::Id::new("last-develop-track-click");
        let (double, pos, time) = ui.input(|i| {
            (
                i.pointer.button_double_clicked(button),
                i.pointer.interact_pos(),
                i.time,
            )
        });
        if let Some(pos) = pos {
            // A drag-only slider never captures the pointer if the whole
            // click arrives in one frame. Use the same rail, aim radius
            // and step as the normal press. Leave Shift-drag to the mixer.
            if slider.interact_pointer_pos().is_none()
                && slider.interact_rect.contains(pos)
                && ui.input(|i| i.pointer.button_pressed(button) && !i.modifiers.shift)
            {
                let rail = track_rail(slider.rect);
                let radius = ui.input(|i| i.aim_radius());
                let at = |x| {
                    let t = egui::remap_clamp(x, rail, 0.0..=1.0);
                    egui::lerp(low..=high, f64::from(t))
                };
                let aim = egui::emath::smart_aim::best_in_range_f64(
                    at(pos.x - radius),
                    at(pos.x + radius),
                );
                let next = (low + ((aim - low) / step).round() * step).clamp(low, high);
                if *value != next {
                    *value = next;
                    slider.mark_changed();
                }
            }
            let previous = ui.data_mut(|data| {
                let old = data.get_temp::<(egui::Id, egui::Pos2, f64)>(key);
                data.insert_temp(key, (slider.id, pos, time));
                old
            });
            if double
                && previous.is_some_and(|(id, point, t)| {
                    id == slider.id && point.distance(pos) <= 6. && time - t <= 0.5
                })
            {
                *value = default;
                slider.mark_changed();
            }
        }
    }
    slider
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render_track(
        ctx: &Context,
        value: &mut f64,
        events: Vec<egui::Event>,
        time: f64,
    ) -> (egui::Response, egui::epaint::CircleShape) {
        let mut response = None;
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(250., 80.))),
                events,
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let id = ui.label("Exposure").id;
                    response = Some(track(
                        ui,
                        value,
                        -4.0..=4.,
                        0.01,
                        0.,
                        ui.available_width(),
                        id,
                    ));
                });
            },
        );
        let thumb = output
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Circle(c) if c.fill != Color32::TRANSPARENT => Some(c),
                _ => None,
            })
            .unwrap();
        (response.unwrap(), thumb)
    }

    fn press(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn compact_track_matches_both_input_endpoints_and_preserves_keyboard_steps() {
        for scale in [1., 1.25, 1.5, 2.] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(scale);
            theme::install(&ctx);
            let mut value = 0.125;
            // egui applies a new scale at the start of its next pass.
            render_track(&ctx, &mut value, vec![], 0.);
            let (response, thumb) = render_track(&ctx, &mut value, vec![], 0.1);
            assert_eq!(value, 0.125);
            assert_eq!(thumb.radius, 4.5);
            assert!(response.rect.height() >= 24.);
            let r = response.rect;
            let y = r.center().y;
            for (t, x, expected) in [(1., r.left() + 9., -4.), (2., r.right() - 9., 4.)] {
                let p = egui::pos2(x, y - 10.);
                render_track(&ctx, &mut value, vec![egui::Event::PointerMoved(p)], t);
                let (_, thumb) = render_track(&ctx, &mut value, vec![press(p, true)], t + 0.01);
                assert_eq!(
                    thumb.radius, 5.5,
                    "scale={scale} pos={p:?} rect={r:?} value={value}"
                );
                assert_eq!(value, expected);
                let edge = (thumb.center.x - r.left()).min(r.right() - thumb.center.x);
                assert!((edge - r.height() / 2.5).abs() < 0.05);
                render_track(&ctx, &mut value, vec![press(p, false)], t + 0.02);
            }
            response.request_focus();
            render_track(&ctx, &mut value, vec![], 3.);
            let key = egui::Event::Key {
                key: Key::ArrowLeft,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            let (focused, _) = render_track(&ctx, &mut value, vec![key], 3.1);
            assert!(focused.has_focus());
            assert!((value - 3.99).abs() < 1e-8);
        }
    }

    #[test]
    fn compact_track_handles_a_whole_click_between_frames() {
        let click = |quick| {
            let ctx = Context::default();
            let mut value = 0.;
            let (track, _) = render_track(&ctx, &mut value, vec![], 0.);
            let p = track.rect.center() - vec2(53., 0.);
            render_track(&ctx, &mut value, vec![egui::Event::PointerMoved(p)], 1.);
            if quick {
                let events = vec![press(p, true), press(p, false)];
                let (reply, _) = render_track(&ctx, &mut value, events, 1.01);
                assert!(reply.changed());
            } else {
                render_track(&ctx, &mut value, vec![press(p, true)], 1.01);
                render_track(&ctx, &mut value, vec![press(p, false)], 1.02);
            }
            value
        };
        let normal = click(false);
        assert!(normal < 0.);
        assert_eq!(click(true), normal);
    }

    #[test]
    fn reset_requires_two_close_clicks_on_the_same_track() {
        let ctx = Context::default();
        let mut value = 1.;
        let (track, _) = render_track(&ctx, &mut value, vec![], 0.);
        let p = track.rect.center() + vec2(45., 0.);
        for t in [1., 1.2] {
            render_track(&ctx, &mut value, vec![egui::Event::PointerMoved(p)], t);
            render_track(&ctx, &mut value, vec![press(p, true)], t + 0.01);
            render_track(&ctx, &mut value, vec![press(p, false)], t + 0.02);
            if t == 1. {
                assert!(value > 1.);
            }
        }
        assert_eq!(value, 0.);
    }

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
            for (width, high) in [(224., false), (260., true), (340., false)] {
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
