//! The graph and export share one curve interpolator. Only explicit changes
//! enter a photo version, including when a preset has missing channels.
mod regions;
use super::*;
use egui::{pos2, vec2, Button, CollapsingHeader, Sense, Stroke};
use kehpt_render::points::interpolate;

const BANDS: [(&str, [u8; 3]); 8] = [
    ("Red", [233, 79, 70]),
    ("Orange", [248, 145, 49]),
    ("Yellow", [243, 209, 65]),
    ("Green", [92, 190, 98]),
    ("Aqua", [67, 200, 193]),
    ("Blue", [70, 139, 250]),
    ("Purple", [151, 103, 238]),
    ("Magenta", [223, 92, 180]),
];
const CHANNELS: [&str; 4] = ["RGB", "Red", "Green", "Blue"];
const LINE: [[u8; 2]; 2] = [[0, 0], [255, 255]];

#[derive(Default)]
pub(super) struct Panel {
    band: usize,
    channel: usize,
    regions: bool,
    selected: usize,
}

pub(super) fn apply_preset(settings: &mut Value, changes: &Value) {
    for (key, value) in changes.as_object().into_iter().flatten() {
        if key == "point_curves" {
            for (name, points) in value.as_object().into_iter().flatten() {
                settings[key][name] = points.clone();
            }
        } else {
            settings[key] = value.clone();
        }
    }
}

fn set_curve(settings: &mut Value, channel: &str, points: &[[u8; 2]]) {
    if points == LINE {
        if let Some(curves) = settings["point_curves"].as_object_mut() {
            curves.remove(channel);
            if curves.is_empty() {
                settings.as_object_mut().unwrap().remove("point_curves");
            }
        }
    } else {
        settings["point_curves"][channel] = json!(points);
    }
}
fn limits(points: &[[u8; 2]], index: usize) -> std::ops::RangeInclusive<u8> {
    let lo = if index > 0 {
        points[index - 1][0] + 1
    } else {
        0
    };
    let hi = points.get(index + 1).map_or(255, |p| p[0] - 1);
    lo..=hi
}
fn insert(points: &mut Vec<[u8; 2]>, point: [u8; 2]) -> usize {
    match points.binary_search_by_key(&point[0], |p| p[0]) {
        Ok(i) => i,
        Err(i) => {
            points.insert(i, point);
            i
        }
    }
}
impl Room {
    pub(super) fn colour_controls(&mut self, ui: &mut Ui, settings: &mut Value) {
        ui.separator();
        CollapsingHeader::new(RichText::new("Colour mixer").strong()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                let width = ((ui.available_width() - 14.) / 8.).floor();
                for (i, (name, [r, g, b])) in BANDS.iter().copied().enumerate() {
                    let on = self.colour.band == i;
                    let response = ui
                        .add_sized([width, 24.], Button::new("").frame(false))
                        .on_hover_text(name);
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, name)
                    });
                    if response.clicked() {
                        self.colour.band = i;
                    }
                    let center = response.rect.center();
                    ui.painter()
                        .circle_filled(center, 7.5, Color32::from_rgb(r, g, b));
                    if on || response.has_focus() || response.hovered() {
                        ui.painter().circle_stroke(
                            center,
                            10.,
                            Stroke::new(if on { 2_f32 } else { 1_f32 }, ui.visuals().text_color()),
                        );
                    }
                }
            });
            let band = BANDS[self.colour.band].0;
            ui.horizontal(|ui| {
                ui.strong(band);
                if ui.small_button("Reset band").clicked() {
                    for part in ["Hue", "Saturation", "Luminance"] {
                        let key = format!("{part}_{band}").to_lowercase();
                        if let Some(map) = settings.as_object_mut() {
                            map.remove(&key);
                        }
                    }
                }
            });
            for part in ["Hue", "Saturation", "Luminance"] {
                let key = format!("{part}_{band}").to_lowercase();
                self.adjustment(ui, settings, &key, part, -100., 100.);
            }
        });
    }
}
impl Panel {
    pub(super) fn curve(&mut self, ui: &mut Ui, settings: &mut Value) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            if ui.selectable_label(self.regions, "Regions").clicked() {
                self.regions = true;
            }
            for (i, name) in CHANNELS.iter().enumerate() {
                if ui
                    .selectable_label(!self.regions && self.channel == i, *name)
                    .clicked()
                {
                    self.regions = false;
                    self.channel = i;
                    self.selected = 0;
                }
            }
        });
        if self.regions {
            regions::show(ui, settings);
            return;
        }
        let key = CHANNELS[self.channel].to_lowercase();
        let mut points: Vec<[u8; 2]> =
            serde_json::from_value(settings["point_curves"][&key].clone())
                .unwrap_or_else(|_| LINE.to_vec());
        let Some(table) = interpolate(&points) else {
            ui.label("Invalid curve");
            return;
        };
        self.selected = self.selected.min(points.len() - 1);
        let original = points.clone();
        let side = ui.available_width().min(300.);
        let (frame, response) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
        let graph = frame.shrink(8.);
        let pos = |[x, y]: [u8; 2]| {
            pos2(
                graph.left() + graph.width() * x as f32 / 255.,
                graph.bottom() - graph.height() * y as f32 / 255.,
            )
        };
        let sample = |p: egui::Pos2| {
            [
                ((p.x - graph.left()) * 255. / graph.width()).round() as u8,
                ((graph.bottom() - p.y) * 255. / graph.height()).round() as u8,
            ]
        };
        let painter = ui.painter();
        painter.rect_filled(frame, 5., ui.visuals().extreme_bg_color);
        let grid = Stroke::new(1_f32, ui.visuals().weak_text_color().gamma_multiply(0.4));
        for x in [0, 64, 128, 192, 255] {
            painter.line_segment([pos([x, 0]), pos([x, 255])], grid);
            painter.line_segment([pos([0, x]), pos([255, x])], grid);
        }
        painter.line_segment(LINE.map(pos), grid);
        if response.clicked() || response.drag_started() {
            if let Some(p) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos())
            {
                let hit = points
                    .iter()
                    .enumerate()
                    .map(|(i, &pt)| (i, p.distance(pos(pt))))
                    .filter(|(_, d)| *d < 10.)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                self.selected = hit.map_or_else(|| insert(&mut points, sample(p)), |(i, _)| i);
            }
        }
        if response.dragged() {
            if let Some(p) = response.interact_pointer_pos() {
                let [x, y] = sample(p);
                let range = limits(&points, self.selected);
                points[self.selected] = [x.clamp(*range.start(), *range.end()), y];
            }
        }
        let stroke = match self.channel {
            1 => Color32::from_rgb(237, 94, 86),
            2 => Color32::from_rgb(62, 186, 88),
            3 => Color32::from_rgb(68, 144, 248),
            _ => ui.visuals().text_color(),
        };
        painter.add(egui::Shape::line(
            table
                .into_iter()
                .enumerate()
                .map(|(x, y)| pos([x as u8, y]))
                .collect(),
            Stroke::new(1.7_f32, stroke),
        ));
        for (i, &pt) in points.iter().enumerate() {
            painter.circle(
                pos(pt),
                if self.selected == i { 5. } else { 3. },
                if self.selected == i {
                    stroke
                } else {
                    ui.visuals().extreme_bg_color
                },
                Stroke::new(1.5_f32, stroke),
            );
        }
        response
            .on_hover_cursor(egui::CursorIcon::Crosshair)
            .on_hover_text("Click to add or select a point. Drag to move it.");
        ui.horizontal_wrapped(|ui| {
            ui.label("Point");
            ui.add(
                egui::DragValue::new(&mut self.selected)
                    .range(0..=points.len() - 1)
                    .custom_formatter(|v, _| format!("{}", v as usize + 1))
                    .custom_parser(|v| v.parse::<usize>().ok()?.checked_sub(1).map(|x| x as f64)),
            );
            ui.label("In");
            let range = limits(&points, self.selected);
            ui.add(egui::DragValue::new(&mut points[self.selected][0]).range(range));
            ui.label("Out");
            ui.add(egui::DragValue::new(&mut points[self.selected][1]).range(0..=255));
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(points.len() < 256, Button::new("Add"))
                .clicked()
            {
                if let Some(x) = (0..=255u8)
                    .filter(|x| !points.iter().any(|p| p[0] == *x))
                    .max_by_key(|x| points.iter().map(|p| p[0].abs_diff(*x)).min())
                {
                    self.selected = insert(&mut points, [x, table[x as usize]]);
                }
            }
            if ui
                .add_enabled(points.len() > 2, Button::new("Remove"))
                .clicked()
            {
                points.remove(self.selected);
                self.selected = self.selected.saturating_sub(1);
            }
            if ui.button("Reset channel").clicked() {
                points = LINE.to_vec();
                self.selected = 0;
            }
        });
        if points != original {
            set_curve(settings, &key, &points);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_presets_and_channel_resets_preserve_the_rest_of_the_grade() {
        let mut v = json!({"exposure":1.25,"point_curves":{"green":[[0,40],[255,210]]}});
        let initial = v.clone();
        apply_preset(
            &mut v,
            &json!({"point_curves":{"red":[[0,20],[255,190]]},"hue_blue":34}),
        );
        assert_eq!(v["point_curves"]["green"], initial["point_curves"]["green"]);
        assert_eq!(v["point_curves"]["red"][0][1], 20);
        set_curve(&mut v, "red", &LINE);
        assert_eq!(v["point_curves"], initial["point_curves"]);
        set_curve(&mut v, "green", &LINE);
        assert_eq!(v, json!({"exposure":1.25,"hue_blue":34}));
    }
    #[test]
    fn inserting_between_dense_anchors_preserves_strict_input_order() {
        let mut v = LINE.to_vec();
        for i in (0..=255).rev() {
            let n = insert(&mut v, [i, i]);
            assert_eq!(v[n], [i, i]);
        }
        assert_eq!(insert(&mut v, [50, 130]), 50);
        assert_eq!(v.len(), 256);
        for n in 0..=255u8 {
            assert_eq!(limits(&v, usize::from(n)), n..=n);
        }
        assert!(interpolate(&v).is_some());
    }
    #[test]
    fn visiting_channels_at_compact_width_never_normalises_an_imported_curve() {
        let ctx = Context::default();
        let mut panel = Panel::default();
        let input =
            json!({"point_curves":{"rgb":[[8,6],[84,149],[255,205]],"blue":[[0,0],[255,255]]}});
        let mut settings = input.clone();
        for channel in [0, 1, 2, 3] {
            panel.channel = channel;
            panel.selected = 255;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(208.);
                    panel.curve(ui, &mut settings);
                });
            });
            assert_eq!(settings, input);
        }
    }
}
