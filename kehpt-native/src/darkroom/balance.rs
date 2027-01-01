//! Film conversion and white balance in the original's oriented, linear colour space.
use super::*;

fn reset_balance(linear: &mut Value) {
    if let Some(values) = linear.as_object_mut() {
        for name in ["warmth", "tint", "gains"] {
            values.remove(name);
        }
    }
}

impl Room {
    pub(super) fn balance_panel(&mut self, ui: &mut Ui, settings: &mut Value) {
        ui.separator();
        let mut enabled = settings.get("linear").is_some();
        let sampling = self.local.sampling() && !self.local.sampling_film();
        ui.horizontal_wrapped(|ui| {
            if ui.toggle_value(&mut enabled, "Linear colour")
                .on_hover_text("Process white balance and exposure before converting to display colour. RAW files use the camera white balance without automatic brightening.")
                .changed() {
                self.local.sample(false);
                if enabled {
                    settings["linear"] = json!({});
                } else if let Some(map) = settings.as_object_mut() {
                    map.remove("linear");
                }
            }
            if ui.add_enabled(sampling || self.ready(), egui::Button::new(if sampling {"Cancel"} else {"Sample grey"}).selected(sampling))
                .on_hover_text("Choose a neutral midtone after any film conversion. This enables linear colour and resets warmth and tint.")
                .clicked() {
                self.local.sample(!sampling);
                self.view = View::Loupe;
                self.before = false;
                self.zoom = 1.;
            }
        });
        self.film_panel(ui, settings);
        if self.local.sampling() {
            if self.before || self.view != View::Loupe {
                self.local.sample(false);
            } else if self.local.sampling_film() {
                ui.label("Click the clear, unexposed film border. Avoid lettering and sprocket holes. Esc cancels.");
            } else {
                ui.label("Click a neutral midtone in the photo. Esc cancels.");
            }
        }
        if !enabled {
            return;
        }
        let linear = &mut settings["linear"];
        ui.horizontal_wrapped(|ui| {
            ui.strong("White balance");
            let sampled = linear["gains"].is_array();
            let modified = sampled
                || linear["warmth"].as_i64().unwrap_or(0) != 0
                || linear["tint"].as_i64().unwrap_or(0) != 0;
            if modified {
                if ui
                    .small_button("As shot")
                    .on_hover_text("Reset white balance and keep highlight roll-off")
                    .clicked()
                {
                    reset_balance(linear);
                    self.local.sample(false);
                }
            } else {
                ui.weak("As shot");
            }
        });
        if let Some(gains) = linear["gains"].as_array() {
            let factors = gains
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| format!("{v:.2}"))
                .collect::<Vec<_>>();
            ui.weak(format!("Sample   ·   RGB  {}", factors.join(" / ")));
        }
        Self::slider(ui, linear, "warmth", "Warmth", -100.0..=100., 0.);
        Self::slider(ui, linear, "tint", "Tint", -100.0..=100., 0.);
        Self::slider(ui, linear, "rolloff", "Roll-off", 0.0..=100., 0.);
    }
    fn film_panel(&mut self, ui: &mut Ui, settings: &mut Value) {
        let sampling = self.local.sampling_film();
        let measured = settings["linear"]["negative"]["base"].is_array();
        let mut enabled = measured && settings["linear"]["negative"]["enabled"] != false;
        ui.horizontal_wrapped(|ui| {
            if measured && ui.checkbox(&mut enabled, "Film negative").changed() {
                settings["linear"]["negative"]["enabled"] = json!(enabled);
                self.local.sample(false);
            }
            let label = if sampling {
                "Cancel sample"
            } else if measured {
                "Resample base"
            } else {
                "Sample film base"
            };
            if ui.add_enabled(sampling || self.ready(), egui::Button::new(label).selected(sampling))
                .on_hover_text("Convert a negative to a positive using the unexposed film border. Enables Linear colour.")
                .clicked() {
                if sampling {
                    self.local.sample(false);
                } else {
                    self.local.sample_film();
                    self.view = View::Loupe;
                    self.before = false;
                    self.zoom = 1.;
                }
            }
        });
        if enabled {
            let film = &mut settings["linear"]["negative"];
            let base = film["base"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_f64)
                .map(|v| format!("{v:.3}"))
                .collect::<Vec<_>>();
            ui.weak(format!("Base RGB   {}", base.join(" / ")));
            Self::slider(ui, film, "range", "Range (stops)", 1.0..=10., 4.);
            Self::slider(ui, film, "gamma", "Film gamma", 0.3..=2., 0.65);
        }
    }

    pub(super) fn receive_film_base(&mut self, i: usize, mut previous: Value, result: Value) {
        if self.active != i
            || self.module != Module::Develop
            || self.visible.is_empty()
            || self.photos.get(i).is_none_or(|v| v["settings"] != previous)
        {
            self.fault = "The photo or edits changed. Sample the film base again.".into();
            return;
        }
        if !result["base"].as_array().is_some_and(|v| {
            v.len() == 3
                && v.iter()
                    .all(|x| x.as_f64().is_some_and(|n| (0.002..0.995).contains(&n)))
        }) {
            self.fault = "No usable film base returned.".into();
            return;
        }
        let film = &mut previous["linear"]["negative"];
        film["base"] = result["base"].clone();
        film["enabled"] = json!(true);
        self.last_change = None;
        self.adjust(previous);
        self.message = "Negative converted. Adjust Range and Film gamma in Colour.".into();
    }

    pub(super) fn receive_balance(&mut self, i: usize, mut previous: Value, result: Value) {
        if self.active != i
            || self.module != Module::Develop
            || self.visible.is_empty()
            || self.photos.get(i).is_none_or(|v| v["settings"] != previous)
        {
            self.fault = "The photo or edits changed. Sample grey again.".into();
            return;
        }
        if !result["gains"].as_array().is_some_and(|v| {
            v.len() == 3
                && v.iter()
                    .all(|x| x.as_f64().is_some_and(|n| (0.25..=4.).contains(&n)))
        }) {
            self.fault = "No usable white balance returned.".into();
            return;
        }
        reset_balance(&mut previous["linear"]);
        previous["linear"]["gains"] = result["gains"].clone();
        self.last_change = None;
        self.adjust(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn film_sampling_preserves_balance_and_range_and_is_undoable() {
        let prior = json!({"linear":{"tint":4,"negative":{"base":[0.5,0.4,0.3],"enabled":false,"range":5.5,"gamma":0.8}}});
        let mut r = Room {
            module: Module::Develop,
            visible: vec![0, 1],
            photos: vec![json!({"settings":prior}), json!({"settings":{}})],
            ..Default::default()
        };
        let result = json!({"base":[0.75,0.4,0.25]});
        r.receive_film_base(1, json!({}), result.clone());
        r.receive_film_base(0, json!({}), result.clone());
        r.receive_film_base(0, prior.clone(), json!({"base":[1,0,0]}));
        assert!(r.pending.is_empty());
        r.receive_film_base(0, prior.clone(), result.clone());
        assert_eq!(
            r.photos[0]["settings"],
            json!({"linear":{"tint":4,"negative":{"base":result["base"],"enabled":true,"range":5.5,"gamma":0.8}}})
        );
        r.undo(false);
        assert_eq!(r.photos[0]["settings"], prior);
        r.active = 1;
        r.receive_film_base(1, json!({}), result.clone());
        assert_eq!(
            r.photos[1]["settings"]["linear"]["negative"],
            json!({"base":result["base"],"enabled":true})
        );
    }

    #[test]
    fn sampling_resets_only_white_balance_and_rejects_late_results() {
        let prior = json!({"exposure":1,"linear":{"warmth":12,"tint":-5,"rolloff":63}});
        let mut r = Room {
            module: Module::Develop,
            visible: vec![0, 1],
            photos: vec![json!({"settings":prior}), json!({"settings":{}})],
            ..Default::default()
        };
        let result = json!({"gains":[1.2,1.,0.8]});
        r.receive_balance(1, json!({}), result.clone());
        r.receive_balance(0, json!({}), result.clone());
        r.receive_balance(0, prior.clone(), json!({"gains":[1,1,0]}));
        assert!(r.pending.is_empty());
        r.receive_balance(0, prior.clone(), result.clone());
        assert_eq!(
            r.photos[0]["settings"],
            json!({"exposure":1,"linear":{"rolloff":63,"gains":result["gains"]}})
        );
        r.undo(false);
        assert_eq!(r.photos[0]["settings"], prior);
        r.active = 1;
        r.receive_balance(1, json!({}), result.clone());
        assert_eq!(r.photos[1]["settings"]["linear"], result);
    }
}
