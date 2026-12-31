//! Explicit model setup and optional background inference. Never load a
//! runtime path from the photo folder or include one in a saved version.
use super::*;

impl Room {
    pub(super) fn auto_masks(&mut self, ui: &mut Ui, s: &Value) {
        let layers = s["gradients"].as_array().map_or(&[][..], Vec::as_slice);
        let selected = layers.get(self.local.mask);
        let supported =
            selected.is_some_and(|v| matches!(string(v, "shape"), "subject" | "brush" | "matte"));
        let ready = self.ready();
        let mut request = None;
        if theme::action(ui, "Select subject", ready && layers.len() < 8, true) {
            request = Some((None, false));
        }
        if theme::action(
            ui,
            "Select with fine edges",
            ready && layers.len() < 8,
            false,
        ) {
            request = Some((None, true));
        }
        if theme::action(ui, "Refine selected mask", ready && supported, false) {
            request = Some((Some(self.local.mask), false));
        }
        ui.weak("Refine a subject or brush mask with ViTMatte. Check the edges before delivery.");
        if let Some((refine, fine)) = request {
            let mut args = vec!["mask".into(), self.root.clone()];
            if let Some(index) = refine {
                args.extend(["--refine".into(), index.to_string()]);
            }
            if fine {
                args.push("--fine-edges".into());
            }
            self.start(
                ui.ctx(),
                Task::Mask(self.active, refine, s.clone()),
                args,
                Some(self.photos[self.active].clone()),
            );
        }
        ui.collapsing("Model setup",|ui|{
            ui.label("Choose a trusted ONNX Runtime library for this session. Models come from Hugging Face. Review their terms before commercial use.");
            self.model_tools.choose_onnx(ui);
            for (name,flag) in [("BiRefNet Lite · 192 MB","--subject"),("ViTMatte · 104 MB","--matting")]{
                if theme::action(ui,&format!("Download {name}"),self.ready(),false){
                    self.start(ui.ctx(),Task::Setup,vec!["setup".into(),flag.into()],None);
                }
            }
            ui.weak("Runs locally at 512 pixels. Saved masks travel inside the project.");
        });
    }
    pub(super) fn receive_mask(
        &mut self,
        i: usize,
        refine: Option<usize>,
        mut previous: Value,
        mut result: Value,
    ) {
        if self.active != i
            || self.photos.get(i).is_none_or(|v| v["settings"] != previous)
            || self.visible.is_empty()
            || self.module != Module::Develop
        {
            self.fault = "The photo or its edits changed. The new mask was not applied.".into();
            return;
        }
        let layer = result["layer"].take();
        if layer["shape"] != "matte" || !layer["asset"].is_string() {
            self.fault = "No usable mask returned.".into();
            return;
        }
        if previous["gradients"].is_null() {
            previous["gradients"] = json!([]);
        }
        let Some(layers) = previous["gradients"].as_array_mut() else {
            return;
        };
        let selected = if let Some(index) = refine {
            let Some(slot) = layers.get_mut(index) else {
                return;
            };
            *slot = layer;
            index
        } else {
            if layers.len() >= 8 {
                return;
            }
            layers.push(layer);
            layers.len() - 1
        };
        self.last_change = None;
        self.adjust(previous);
        self.display_mask(selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_masks_cannot_overwrite_edits_or_follow_navigation() {
        let mut r = Room {
            module: Module::Develop,
            photos: vec![json!({"settings":{}}), json!({"settings":{}})],
            ..Default::default()
        };
        r.filter();
        let result = json!({"layer":{"shape":"matte","asset":"a".repeat(64)}});
        r.select(1);
        r.receive_mask(0, None, json!({}), result.clone());
        assert!(r.pending.is_empty());
        r.select(0);
        r.photos[0]["settings"] = json!({"exposure":0.4});
        r.receive_mask(0, None, json!({}), result.clone());
        assert!(r.pending.is_empty());
        let current = r.photos[0]["settings"].clone();
        r.receive_mask(0, None, current.clone(), result.clone());
        let first = r.photos[0]["settings"].clone();
        assert_eq!(first["gradients"][0], result["layer"]);
        r.receive_mask(0, Some(0), first, result);
        assert_eq!(
            r.photos[0]["settings"]["gradients"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        r.undo(false);
        assert_eq!(r.photos[0]["settings"], current);
    }
}
