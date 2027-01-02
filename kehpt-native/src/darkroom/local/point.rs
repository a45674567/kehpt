//! Point Colour selection and shifts are one portable local mask.
//! Picking is delegated to the same full-resolution sampler as Colour range.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::darkroom) enum Pick {
    New,
    Limit(usize),
    Swatch {
        mask: usize,
        exclude: bool,
        replace: Option<usize>,
    },
}

fn selection(rgb: [u8; 3]) -> Value {
    json!({"version":1,"samples":[rgb],"exclude":[],"hue":30,"saturation":40,
        "luminance":30,"feather":50,"shift":[0,0,0]})
}

pub(super) fn apply(settings: &mut Value, pick: Pick, rgb: [u8; 3]) -> Result<usize, &'static str> {
    let (i, exclude, replace) = match pick {
        Pick::New => {
            if items(settings, "gradients").len() >= 8 {
                return Err("This version already has eight masks.");
            }
            return Ok(append(
                settings,
                "gradients",
                json!({"shape":"colour","point_colour":selection(rgb),
                "invert":false,"feather":55,"exposure":0.,"saturation":0}),
            ));
        }
        Pick::Limit(i) => {
            let mask = settings["gradients"]
                .get_mut(i)
                .ok_or("Select an existing mask.")?;
            if mask["colour"].is_object()
                || mask["point_colour"].is_object()
                || mask["shape"] == "colour"
            {
                return Err("This mask already selects a colour.");
            }
            mask["point_colour"] = selection(rgb);
            return Ok(i);
        }
        Pick::Swatch {
            mask,
            exclude,
            replace,
        } => (mask, exclude, replace),
    };
    let range = settings["gradients"]
        .get_mut(i)
        .and_then(|m| m.get_mut("point_colour"))
        .filter(|range| range["version"] == 1)
        .ok_or("Select a Point Colour mask.")?;
    let next = json!(rgb);
    if ["samples", "exclude"]
        .iter()
        .any(|k| items(range, k).contains(&next))
    {
        return Err("This colour is already included or excluded.");
    }
    let list = range[if exclude { "exclude" } else { "samples" }]
        .as_array_mut()
        .ok_or("Invalid Point Colour samples.")?;
    if let Some(j) = replace {
        *list.get_mut(j).ok_or("Select an existing sample.")? = next;
    } else if list.len() < 5 {
        list.push(next);
    } else {
        return Err("Use up to five samples in each group.");
    }
    Ok(i)
}

impl Local {
    pub(super) fn pick_point(&mut self, pick: Pick) {
        self.start(Tool::Colour(ColourTarget::Point(pick)));
    }

    pub(super) fn point_panel(&mut self, ui: &mut Ui, mask: &mut Value) {
        if !mask["point_colour"].is_object() {
            if ui
                .button("Limit by Point Colour…")
                .on_hover_text("Intersect this mask with colours sampled on the photo.")
                .clicked()
            {
                self.pick_point(Pick::Limit(self.mask));
            }
            return;
        }
        ui.separator();
        let attached = mask["shape"] != "colour";
        ui.horizontal_wrapped(|ui| {
            theme::label(ui, "Point Colour");
            if attached
                && ui
                    .small_button("Remove limit")
                    .on_hover_text(
                        "Remove the colour selection and its shifts. Keep the underlying mask.",
                    )
                    .clicked()
            {
                mask.as_object_mut().unwrap().remove("point_colour");
            }
        });
        let Some(range) = mask.get_mut("point_colour") else {
            return;
        };
        ui.scope(|ui| {
            ui.spacing_mut().interact_size = egui::vec2(22., 24.);
            ui.spacing_mut().item_spacing = egui::vec2(3., 4.);
            ui.spacing_mut().button_padding = egui::vec2(5., 2.);
            self.swatches(ui, range, false);
            self.swatches(ui, range, true);
            ui.add_space(3.);
            theme::label(ui, "Range");
            for (key, name, min, max, default) in [
                ("hue", "Hue °", 1, 180, 30),
                ("saturation", "Saturation", 1, 100, 40),
                ("luminance", "Luminance", 1, 100, 30),
                ("feather", "Softness", 0, 100, 50),
            ] {
                control(ui, &mut range[key], name, min, max, default);
            }
            ui.add_space(3.);
            ui.horizontal_wrapped(|ui| {
                theme::label(ui, "Shift");
                if ui
                    .add_enabled(
                        range["shift"] != json!([0, 0, 0]),
                        egui::Button::new("Reset shifts"),
                    )
                    .clicked()
                {
                    range["shift"] = json!([0, 0, 0]);
                }
            });
            for (index, (name, max)) in [("Hue °", 180), ("Saturation", 100), ("Luminance", 100)]
                .into_iter()
                .enumerate()
            {
                control(ui, &mut range["shift"][index], name, -max, max, 0);
            }
            if self.overlay {
                ui.label(
                    RichText::new("Press O to see the edit without the mask.")
                        .size(12.)
                        .color(theme::sub(ui)),
                );
            }
        });
    }

    fn swatches(&mut self, ui: &mut Ui, range: &mut Value, exclude: bool) {
        let key = if exclude { "exclude" } else { "samples" };
        let name = if exclude { "Exclude" } else { "Include" };
        let samples = items(range, key);
        let mut drop_index = None;
        let pick = |replace| Pick::Swatch {
            mask: self.mask,
            exclude,
            replace,
        };
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(samples.len() < 5, egui::Button::new(format!("{name}…")))
                .clicked()
            {
                action = Some(pick(None));
            }
            match swatches::chips(ui, samples, name, exclude || samples.len() > 1) {
                Some(swatches::Swatch::Replace(j)) => action = Some(pick(Some(j))),
                Some(swatches::Swatch::Remove(j)) => drop_index = Some(j),
                None => {}
            }
        });
        if let Some(pick) = action {
            self.pick_point(pick);
        }
        if let Some(index) = drop_index {
            // An empty exclusion list is a valid, required v1 field.
            range[key].as_array_mut().unwrap().remove(index);
        }
    }
}

fn control(ui: &mut Ui, field: &mut Value, name: &str, min: i64, max: i64, default: i64) {
    let prior = field.as_i64().unwrap_or(default);
    let mut value = prior as f64;
    let narrow = ui.available_width() < 170.;
    let bounds = min as f64..=max as f64;
    let label = ui
        .horizontal(|ui| {
            let label = ui
                .allocate_ui_with_layout(
                    egui::vec2(75., 24.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(75.);
                        ui.add(
                            egui::Label::new(RichText::new(name).size(12.))
                                .sense(egui::Sense::click()),
                        )
                    },
                )
                .inner
                .on_hover_text("Double-click to reset");
            if !narrow {
                let width = ui.available_width() - 47.;
                adjustments::track(
                    ui,
                    &mut value,
                    bounds.clone(),
                    1.,
                    default as f64,
                    width,
                    label.id,
                );
            }
            ui.add_sized(
                [44., 24.],
                egui::DragValue::new(&mut value)
                    .range(bounds.clone())
                    .speed(1.)
                    .fixed_decimals(0),
            )
            .labelled_by(label.id);
            if label.double_clicked() {
                value = default as f64;
            }
            label.id
        })
        .inner;
    if narrow {
        adjustments::track(
            ui,
            &mut value,
            bounds,
            1.,
            default as f64,
            ui.available_width(),
            label,
        );
    }
    if value.round() as i64 != prior {
        *field = json!(value.round() as i64);
    }
}

#[cfg(test)]
mod tests;
