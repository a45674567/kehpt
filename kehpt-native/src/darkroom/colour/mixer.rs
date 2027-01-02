//! All five layouts edit the same sparse HSL fields. The current view and
//! selected band live on the inspector, outside the photo's undo history.
use super::*;
use kehpt_render::colour::mixer_slot;

pub(super) const PARTS: [&str; 3] = ["Hue", "Saturation", "Luminance"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Band,
    Channel(usize),
    All,
}

fn reset(settings: &mut Value, band: Option<usize>) {
    if let Some(map) = settings.as_object_mut() {
        map.retain(|key, _| !mixer_slot(key).is_some_and(|(b, _)| band.is_none_or(|i| i == b)));
    }
}

impl Panel {
    pub(super) fn mixer(&mut self, ui: &mut Ui, settings: &mut Value, available: bool) -> bool {
        let mut toggle = false;
        ui.spacing_mut().item_spacing = vec2(3., 3.);
        ui.spacing_mut().interact_size = vec2(24., 24.);
        ui.spacing_mut().button_padding = vec2(3., 2.);
        self.views(ui);
        match self.mixer_view {
            View::Band => {
                self.swatches(ui);
                let has_band = settings.as_object().is_some_and(|map| {
                    map.keys()
                        .filter_map(|k| mixer_slot(k))
                        .any(|(i, _)| self.band == i)
                });
                ui.horizontal(|ui| {
                    ui.strong(BANDS[self.band].0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(has_band, Button::new("Reset band"))
                            .clicked()
                        {
                            reset(settings, Some(self.band));
                        }
                    });
                });
                for (channel, name) in PARTS.iter().enumerate() {
                    row(ui, settings, self.band, channel, name, 75., false);
                }
            }
            view => {
                for (channel, name) in PARTS.iter().enumerate() {
                    if view == View::All || view == View::Channel(channel) {
                        if channel > 0 && view == View::All {
                            ui.add_space(5.);
                            ui.separator();
                        }
                        ui.add_space(2.);
                        if view == View::All {
                            theme::label(ui, name);
                        } else {
                            toggle = target_button(ui, name, self.target.is_some(), available);
                            if let Some(target) = &self.target {
                                ui.label(
                                    RichText::new(target.hint()).size(12.).color(theme::sub(ui)),
                                );
                            }
                        }
                        for (band, (name, _)) in BANDS.iter().enumerate() {
                            let affected = self.target.as_ref().is_some_and(|t| t.affected(band));
                            row(ui, settings, band, channel, name, 58., affected);
                        }
                    }
                }
            }
        }
        let has_mix = settings
            .as_object()
            .is_some_and(|map| map.keys().any(|k| mixer_slot(k).is_some()));
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 24.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if ui
                    .add_enabled(has_mix, Button::new("Reset mixer"))
                    .on_hover_text("Clear Hue, Saturation and Luminance for all eight colours.")
                    .clicked()
                {
                    reset(settings, None);
                }
            },
        );
        toggle
    }

    fn views(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 12.) / 5.;
            for (label, tip, view) in [
                ("Band", "One colour at a time", View::Band),
                ("Hue", "Hue", View::Channel(0)),
                ("Sat", "Saturation", View::Channel(1)),
                ("Lum", "Luminance", View::Channel(2)),
                ("All", "All three channels", View::All),
            ] {
                let on = self.mixer_view == view;
                let button = if on {
                    Button::new(RichText::new(label).strong().color(theme::on_accent(ui)))
                        .fill(theme::accent_bg(ui))
                        .stroke(Stroke::new(1_f32, theme::paper(ui)))
                } else {
                    Button::new(label)
                };
                let tab = ui.add_sized([w, 26.], button).on_hover_text(tip);
                tab.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        tab.enabled(),
                        on,
                        tip,
                    )
                });
                if tab.clicked() && !on {
                    self.cancel_target();
                    self.mixer_view = view;
                }
            }
        });
    }

    fn swatches(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 21.) / 8.;
            for (i, (name, [r, g, b])) in BANDS.iter().copied().enumerate() {
                let on = self.band == i;
                let response = ui
                    .add_sized([width, 26.], Button::new("").frame(false))
                    .on_hover_text(name);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::RadioButton,
                        response.enabled(),
                        on,
                        name,
                    )
                });
                if response.clicked() {
                    self.band = i;
                }
                if response.has_focus() {
                    ui.painter().rect_stroke(
                        response.rect,
                        4.,
                        (1.5, theme::paper(ui)),
                        egui::StrokeKind::Inside,
                    );
                }
                let center = response.rect.center();
                ui.painter()
                    .circle_filled(center, 7.5, Color32::from_rgb(r, g, b));
                if on || response.hovered() {
                    ui.painter().circle_stroke(
                        center,
                        10.,
                        Stroke::new(if on { 2_f32 } else { 1_f32 }, theme::paper(ui)),
                    );
                }
            }
        });
    }
}

fn target_button(ui: &mut Ui, name: &str, on: bool, available: bool) -> bool {
    ui.horizontal(|ui| {
        theme::label(ui, name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if on { "Done" } else { "On photo" };
            ui.add_enabled(available, Button::new(label).selected(on))
                .on_hover_text(if on {
                    "Stop adjusting on the photo."
                } else {
                    "Drag on the edited Fit photo to adjust this channel."
                })
                .on_disabled_hover_text(
                    "Use Fit on the edited colour photo. Turn off pins and other sampling tools.",
                )
                .clicked()
        })
        .inner
    })
    .inner
}

fn row(
    ui: &mut Ui,
    settings: &mut Value,
    band: usize,
    channel: usize,
    label: &str,
    width: f32,
    affected: bool,
) {
    let name = format!("{} {}", BANDS[band].0, PARTS[channel]);
    let key = format!("{}_{}", PARTS[channel], BANDS[band].0).to_ascii_lowercase();
    let prior = settings[&key].as_f64().unwrap_or_default();
    let mut value = prior;
    let mut changed = false;
    ui.push_id(&key, |ui| {
        ui.horizontal(|ui| {
            let title = ui
                .allocate_ui_with_layout(
                    vec2(width, 24.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(width);
                        let text = RichText::new(label).size(12.);
                        let text = if affected {
                            let rect = ui.max_rect().expand2(vec2(2., -1.));
                            ui.painter().rect_filled(rect, 4., theme::accent_bg(ui));
                            text.strong().color(theme::on_accent(ui))
                        } else {
                            text
                        };
                        ui.add(egui::Label::new(text).sense(Sense::click()))
                    },
                )
                .inner
                .on_hover_text(format!("{name} · Double-click to reset"));
            let length = (ui.available_width() - 47.).max(40.);
            let slider =
                adjustments::track_input(ui, &mut value, -100.0..=100., 1., 0., length, title.id)
                    .on_hover_text(format!(
                        "{name} · Shift-drag for fine adjustment. Double-click to reset."
                    ));
            changed |= slider.changed();
            // A Shift press starts a relative drag. Keep that anchor until
            // release, even if Shift is released before the pointer.
            let anchor = slider.id.with("fine");
            if slider.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin().filter(|_| i.modifiers.shift));
                ui.data_mut(|d| d.insert_temp(anchor, origin.map(|p| (p.x, prior))));
            }
            if slider.dragged() || slider.drag_stopped() {
                if let Some((x, base)) = ui
                    .data(|d| d.get_temp::<Option<(f32, f64)>>(anchor))
                    .flatten()
                {
                    if let Some(pos) = slider.interact_pointer_pos() {
                        value = (base + f64::from((pos.x - x) / 5.).round()).clamp(-100., 100.);
                        changed = true;
                    }
                }
            }
            let number = ui
                .add_sized(
                    [44., 24.],
                    egui::DragValue::new(&mut value)
                        .range(-100.0..=100.)
                        .clamp_existing_to_range(false)
                        .speed(1.)
                        .fixed_decimals(0)
                        .custom_formatter(|n, _| {
                            if n > 0. {
                                format!("+{n:.0}")
                            } else {
                                format!("{n:.0}")
                            }
                        }),
                )
                .labelled_by(title.id)
                .on_hover_text(format!("{name} · Click to type a value from −100 to +100."));
            changed |= number.changed();
            if title.double_clicked() {
                value = 0.;
                changed = true;
            }
            paint(ui, &slider, value, band, channel);
        });
    });
    if changed && value.round() != prior {
        settings[&key] = json!(value.round() as i64);
    }
}

fn stops(band: usize, channel: usize) -> [Color32; 3] {
    let colour = |i: usize| {
        let [r, g, b] = BANDS[i % BANDS.len()].1;
        Color32::from_rgb(r, g, b)
    };
    let c = colour(band);
    match channel {
        0 => [colour(band + BANDS.len() - 1), c, colour(band + 1)],
        1 => [
            Color32::from_gray(140),
            Color32::from_rgb(c.r() / 2 + 70, c.g() / 2 + 70, c.b() / 2 + 70),
            c,
        ],
        _ => [Color32::from_gray(26), c, Color32::from_gray(248)],
    }
}

fn paint(ui: &Ui, slider: &egui::Response, value: f64, band: usize, channel: usize) {
    let r = slider.rect;
    if !ui.is_rect_visible(r) {
        return;
    }
    let rail = adjustments::track_rail(r);
    let y = r.center().y;
    let painter = ui.painter();
    let mut mesh = egui::Mesh::default();
    for (i, colour) in stops(band, channel).into_iter().enumerate() {
        let x = egui::lerp(rail, i as f32 * 0.5);
        mesh.colored_vertex(pos2(x, y - 2.), colour);
        mesh.colored_vertex(pos2(x, y + 2.), colour);
    }
    mesh.indices.extend([0, 1, 2, 1, 2, 3, 2, 3, 4, 3, 4, 5]);
    painter.add(mesh);
    painter.vline(r.center().x, y - 4.5..=y + 4.5, (1., theme::paper(ui)));
    let x = egui::lerp(rail, ((value + 100.) / 200.).clamp(0., 1.) as f32);
    let centre = pos2(x, y);
    let radius = if slider.hovered() || slider.dragged() {
        6.
    } else {
        5.
    };
    painter.circle(
        centre,
        radius,
        Color32::WHITE,
        (1.5, Color32::from_gray(32)),
    );
    if slider.has_focus() {
        painter.circle_stroke(centre, 8., (1.5, theme::paper(ui)));
    }
}

#[cfg(test)]
mod tests;
