//! Bring an external edit into the open folder without reloading the project
//! or losing the photographer's other pending decisions.
use super::*;

impl Room {
    fn retouch_source(&self, local: &Value) -> Option<usize> {
        let origin = &local["retouched_from"];
        let path = origin["path"].as_str()?;
        let id = origin["id"].as_str()?;
        self.photos.iter().position(|row| {
            row["path"] == path
                && row["id"] == id
                && if row["source"].is_null() {
                    row["stamp"].is_array() && row["stamp"] == local["retouched_stamp"]
                } else {
                    row["source"] == origin["source"]
                }
                && row["path"] != local["path"]
        })
    }

    fn compare_retouch(&mut self, source: usize, local: usize) {
        self.source = Source::All;
        self.min_star = 0;
        self.query.clear();
        self.filter();
        self.select(local);
        self.select_module(Module::Library);
        self.view = View::Compare;
        self.reference = Some(source);
        self.zoom = 1.;
        self.detail = Default::default();
    }

    pub(in crate::darkroom) fn receive_retouch(&mut self, mut result: Value) {
        let local = result["local"].take();
        let Some(source) = self.retouch_source(&local) else {
            self.fault = "Retouch saved. Reopen the folder to see it.".into();
            return;
        };
        let index = if let Some(i) = self
            .photos
            .iter()
            .position(|p| p["path"] == local["path"] && p["id"] == local["id"])
        {
            if self.photos[i]["revision"] != local["revision"]
                || self.photos[i]["stamp"] != local["stamp"]
            {
                self.fault = "The saved retouch changed. Reopen the folder to compare it.".into();
                return;
            }
            i
        } else {
            self.photos.push(local);
            if let Some(folders) = self.info["folders"].as_array_mut() {
                if !folders.iter().any(|v| v == "Retouched") {
                    folders.push(json!("Retouched"));
                    folders.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
                }
            }
            self.photos.len() - 1
        };
        self.compare_retouch(source, index);
        self.message = if result["added"] == true {
            "Retouch added. Compare it with the source on the left."
        } else {
            "Already in Retouched. Your existing edits are intact."
        }
        .into();
    }

    pub(super) fn retouch_panel(&mut self, ui: &mut Ui, ready: bool) {
        ui.separator();
        section(ui, "Return from editor");
        let active = !self.visible.is_empty() && self.photos[self.active]["legacy"] != true;
        if active {
            let row = &self.photos[self.active];
            let path = string(row, "path");
            let file = path.rsplit('/').next().unwrap_or(path);
            let title = format!("{file}  ·  {}", string(row, "name"));
            ui.add(egui::Label::new(RichText::new(title).strong()).truncate())
                .on_hover_text(path);
            ui.label("Add a flattened JPEG or TIFF for this version. The copy starts unflagged.");
        }
        if theme::action(ui, "Add retouched copy…", ready && active, false) {
            if let Some(file) = rfd::FileDialog::new()
                .set_title("Choose a finished photo outside the project")
                .add_filter("JPEG or TIFF", &["jpg", "jpeg", "tif", "tiff"])
                .pick_file()
            {
                let Some(file) = file.to_str() else {
                    self.fault = "Choose a photo with a readable path.".into();
                    return;
                };
                self.start(
                    ui.ctx(),
                    Task::Retouched,
                    vec!["retouched".into(), self.root.clone(), file.to_owned()],
                    Some(self.photos[self.active].clone()),
                );
            }
        }
        if active && self.photos[self.active]["retouched_from"].is_object() {
            if let Some(source) = self.retouch_source(&self.photos[self.active]) {
                if theme::action(ui, "Compare with source", ready, false) {
                    self.compare_retouch(source, self.active);
                }
            } else {
                ui.weak("Source version unavailable.");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_compares_the_selected_version_once_and_keeps_existing_decisions() {
        let mut room = Room {
            info: json!({"folders":["Shoot"]}),
            photos: vec![
                json!({"path":"a.raw","id":"master","source":"A"}),
                json!({"path":"a.raw","id":"film","source":"A"}),
            ],
            active: 1,
            visible: vec![1],
            module: Module::Deliver,
            min_star: 4,
            query: "film".into(),
            ..Default::default()
        };
        let mut result = json!({"added":true,"local":{"path":"Retouched/1/a-Edit.tif","id":"master",
            "revision":"v1","stamp":[43,12],"retouched_from":{"id":"film","source":"A","path":"a.raw"}}});
        room.receive_retouch(result.clone());
        assert!(room.module == Module::Library && room.view == View::Compare);
        assert_eq!(room.comparison(2), vec![1, 2]);
        assert_eq!(room.visible, vec![0, 1, 2]);
        assert_eq!(room.info["folders"], json!(["Retouched", "Shoot"]));
        room.photos[2]["flag"] = json!(1);
        result["added"] = json!(false);
        room.receive_retouch(result.clone());
        assert_eq!(room.photos.len(), 3);
        assert_eq!(room.photos[2]["flag"], 1);
        result["local"]["revision"] = json!("v2");
        room.receive_retouch(result);
        assert!(!room.fault.is_empty());
        room.photos[1]["source"] = Value::Null;
        room.photos[1]["stamp"] = json!([105, 48]);
        room.photos[2]["retouched_stamp"] = json!([105, 48]);
        assert_eq!(room.retouch_source(&room.photos[2]), Some(1));
        room.photos[1]["stamp"] = json!([105, 49]);
        assert_eq!(room.retouch_source(&room.photos[2]), None);
        room.photos[1]["source"] = json!("replacement");
        assert_eq!(room.retouch_source(&room.photos[2]), None);
    }
}
