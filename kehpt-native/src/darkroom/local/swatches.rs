//! The picker reads the same pre-mask image that the renderer uses.
//! Only sRGB samples enter the sidecar. Picking never changes global colour.
use super::*;

fn selection(rgb: [u8; 3]) -> Value {
    json!({"samples":[rgb], "tolerance":12, "fade":14})
}

fn apply_sample(
    settings: &mut Value,
    target: ColourTarget,
    rgb: [u8; 3],
) -> Result<usize, &'static str> {
    let i = match target {
        ColourTarget::Point(pick) => return point::apply(settings, pick, rgb),
        ColourTarget::New => {
            if items(settings, "gradients").len() >= 8 {
                return Err("This version already has eight masks.");
            }
            return Ok(append(
                settings,
                "gradients",
                json!({"shape":"colour","colour":selection(rgb),
                "invert":false,"exposure":0.,"saturation":0,"feather":55}),
            ));
        }
        ColourTarget::Add(i) | ColourTarget::Replace(i, _) => i,
    };
    let mask = settings["gradients"]
        .get_mut(i)
        .ok_or("Select an existing mask.")?;
    if mask["point_colour"].is_object() {
        return Err("This mask already uses Point Colour.");
    }
    if mask["colour"].is_null() && matches!(target, ColourTarget::Add(_)) {
        mask["colour"] = selection(rgb);
        return Ok(i);
    }
    let samples = mask["colour"]["samples"]
        .as_array_mut()
        .ok_or("Invalid colour samples.")?;
    let next = json!(rgb);
    if samples.contains(&next) {
        return Err("This colour is already selected.");
    }
    match target {
        ColourTarget::Replace(_, j) => {
            *samples.get_mut(j).ok_or("Select an existing colour.")? = next
        }
        ColourTarget::Add(_) if samples.len() < 5 => samples.push(next),
        _ => return Err("Use up to five samples in one mask."),
    }
    Ok(i)
}

impl Room {
    pub(in crate::darkroom) fn receive_colour(
        &mut self,
        i: usize,
        target: ColourTarget,
        mut previous: Value,
        result: Value,
    ) {
        if self.local.tool != Tool::Colour(target) {
            return;
        }
        self.local.start(Tool::Idle);
        if self.active != i
            || self.module != Module::Develop
            || self.local.tab != Tab::Masks
            || self.visible.is_empty()
            || self.photos.get(i).is_none_or(|v| v["settings"] != previous)
        {
            self.fault = "The photo or edits changed. Sample the colour again.".into();
            return;
        }
        let Ok(rgb) = serde_json::from_value::<[u8; 3]>(result["rgb"].clone()) else {
            self.fault = "No usable colour returned.".into();
            return;
        };
        match apply_sample(&mut previous, target, rgb) {
            Ok(index) => {
                self.display_mask(index);
                self.last_change = None;
                self.adjust(previous);
            }
            Err(message) => self.local.note = message.into(),
        }
    }
}

impl Local {
    pub(super) fn swatch_panel(&mut self, ui: &mut Ui, mask: &mut Value) {
        let independent = mask["shape"] == "colour";
        if !independent {
            let mut limit = mask["colour"].is_object();
            if ui
                .checkbox(&mut limit, "Limit by colour")
                .on_hover_text("Select colours to keep after painting or inverting the mask.")
                .changed()
            {
                if limit {
                    self.start(Tool::Colour(ColourTarget::Add(self.mask)));
                } else if let Some(map) = mask.as_object_mut() {
                    map.remove("colour");
                }
            }
        }
        if !mask["colour"].is_object() {
            return;
        }
        let range = &mut mask["colour"];
        let samples = items(range, "samples");
        let action = ui
            .horizontal_wrapped(|ui| {
                let action = chips(ui, samples, "sample", samples.len() > 1);
                if samples.len() < 5 && ui.button("+ Sample").clicked() {
                    self.start(Tool::Colour(ColourTarget::Add(self.mask)));
                }
                action
            })
            .inner;
        match action {
            Some(Swatch::Replace(j)) => {
                self.start(Tool::Colour(ColourTarget::Replace(self.mask, j)))
            }
            Some(Swatch::Remove(j)) => remove(range, "samples", j),
            None => {}
        }
        Room::slider(ui, range, "tolerance", "Tolerance", 0.0..=100., 12.);
        Room::slider(ui, range, "fade", "Colour fade", 0.0..=100., 14.);
    }
}

pub(super) enum Swatch {
    Replace(usize),
    Remove(usize),
}

pub(super) fn chips(ui: &mut Ui, samples: &[Value], name: &str, removable: bool) -> Option<Swatch> {
    let mut action = None;
    for (j, v) in samples.iter().enumerate() {
        let Ok([r, g, b]) = serde_json::from_value::<[u8; 3]>(v.clone()) else {
            continue;
        };
        let colour = Color32::from_rgb(r, g, b);
        let linear = egui::Rgba::from(colour);
        let y = 0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b();
        let ink = if y > 0.179 {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        ui.allocate_ui_with_layout(
            egui::vec2(if removable { 55. } else { 28. }, 24.),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                ui.spacing_mut().interact_size.x = 20.;
                let title = RichText::new((j + 1).to_string()).color(ink).strong();
                let swatch = ui.add_sized([28., 24.], egui::Button::new(title).fill(colour));
                if swatch
                    .on_hover_text(format!("Replace {name} {} · RGB {r}, {g}, {b}", j + 1))
                    .clicked()
                {
                    action = Some(Swatch::Replace(j));
                }
                if removable
                    && ui
                        .add_sized([22., 24.], egui::Button::new("×").frame(false))
                        .on_hover_text(format!("Remove {name} {}", j + 1))
                        .clicked()
                {
                    action = Some(Swatch::Remove(j));
                }
            },
        );
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_preserves_strokes_and_range_and_rejects_duplicate_samples() {
        let mut s = json!({"gradients":[{"shape":"brush","strokes":[{"points":[[500,200]]}],"luminance":{"low":10,"high":70,"fade":10}}]});
        let before = s.clone();
        for i in 1..=5 {
            assert_eq!(apply_sample(&mut s, ColourTarget::Add(0), [i, 0, 0]), Ok(0));
        }
        let full = s.clone();
        for target in [
            ColourTarget::Add(0),
            ColourTarget::Replace(0, 6),
            ColourTarget::Add(1),
        ] {
            assert!(apply_sample(&mut s, target, [12, 0, 0]).is_err());
        }
        assert!(apply_sample(&mut s, ColourTarget::Replace(0, 4), [1, 0, 0]).is_err());
        assert_eq!(full, s);
        apply_sample(&mut s, ColourTarget::Replace(0, 4), [11, 0, 0]).unwrap();
        assert_eq!(s["gradients"][0]["colour"]["samples"][4], json!([11, 0, 0]));
        s["gradients"][0].as_object_mut().unwrap().remove("colour");
        assert_eq!(s, before);
    }

    #[test]
    fn late_cancelled_and_invalid_results_never_modify_another_edit() {
        let mut room = Room {
            module: Module::Develop,
            photos: vec![json!({"settings":{}})],
            visible: vec![0],
            ..Default::default()
        };
        room.local.tab = Tab::Masks;
        let target = ColourTarget::New;
        let result = json!({"rgb":[24,57,86]});
        room.receive_colour(0, target, json!({}), result.clone());
        room.local.start(Tool::Colour(target));
        room.receive_colour(0, target, json!({"exposure":1}), result.clone());
        room.local.start(Tool::Colour(target));
        room.receive_colour(1, target, json!({}), result.clone());
        room.local.start(Tool::Colour(target));
        room.receive_colour(0, target, json!({}), json!({"rgb":[999,0,0]}));
        assert!(room.pending.is_empty());
        assert_eq!(room.photos[0]["settings"], json!({}));
        room.local.start(Tool::Colour(target));
        room.receive_colour(0, target, json!({}), result);
        let s = &room.photos[0]["settings"];
        assert_eq!(
            s["gradients"][0]["colour"]["samples"],
            json!([[24, 57, 86]])
        );
        assert_eq!(room.local.overlay(s), Some(0));
        room.local.start(Tool::Colour(ColourTarget::Add(0)));
        assert_eq!(room.local.overlay(s), None);
        room.undo(false);
        assert_eq!(room.photos[0]["settings"], json!({}));
    }

    #[test]
    fn five_swatches_fit_both_panels_without_dirtying_the_mask() {
        for (width, mode, contrast) in [
            (230., egui::Theme::Light, true),
            (360., egui::Theme::Dark, false),
        ] {
            let ctx = Context::default();
            theme::install(&ctx);
            ctx.set_theme(mode);
            theme::appearance(&ctx, contrast);
            let mut room = Room::default();
            let mut s = json!({});
            apply_sample(&mut s, ColourTarget::New, [0; 3]).unwrap();
            room.display_mask(0);
            for i in 0..=4 {
                if i > 0 {
                    apply_sample(&mut s, ColourTarget::Add(0), [i * 60; 3]).unwrap();
                }
                let before = s.clone();
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(width, 1200.),
                        )),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            room.mask_panel(ui, &mut s);
                            assert!(
                                ui.min_rect().width() <= available + 1.,
                                "{} > {available}",
                                ui.min_rect().width()
                            );
                        });
                    });
                }
                assert_eq!(before, s);
                assert!(room.pending.is_empty());
            }
        }
    }
}
