//! Bring an external edit into the open folder without reloading the project
//! or losing the photographer's other pending decisions.
use super::*;

impl Room {
    fn compare_retouch(&mut self, source: usize, local: usize) {
        self.source = Source::All;
        self.filters = Filters::default();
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
        let comparing = result["compare"] == true;
        let original = &result["original"];
        let find = |key: &Value| {
            self.photos
                .iter()
                .position(|p| p["path"] == key["path"] && p["id"] == key["id"])
        };
        let current = |i: usize, key: &Value| {
            self.photos[i]["revision"] == key["revision"] && self.photos[i]["stamp"] == key["stamp"]
        };
        let Some(source) = find(original).filter(|&i| current(i, original)) else {
            self.fault = "The source changed or moved. Reopen the folder to compare it.".into();
            return;
        };
        let index = if let Some(i) = find(&local) {
            if !current(i, &local) || i == source {
                self.fault = "The saved retouch changed. Reopen the folder to compare it.".into();
                return;
            }
            i
        } else if comparing {
            self.fault = "Reopen the folder to compare this retouch.".into();
            return;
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
        self.message = if comparing {
            "Verified source on the left, retouch on the right."
        } else if result["added"] == true {
            "Retouch added. Compare it with the source on the left."
        } else {
            "Already in Retouched. Your existing edits are intact."
        }
        .into();
    }

    pub(super) fn retouch_panel(&mut self, ui: &mut Ui, ready: bool) {
        if self.linked_project() {
            return;
        }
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
        if active
            && self.photos[self.active]["retouched_from"].is_object()
            && theme::action(ui, "Compare with source", ready, false)
        {
            self.start(
                ui.ctx(),
                Task::Retouched,
                vec!["retouch-source".into(), self.root.clone()],
                Some(self.photos[self.active].clone()),
            );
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
            filters: Filters::at_least(4),
            query: "film".into(),
            ..Default::default()
        };
        let mut result = json!({"added":true,"original":room.photos[1],"local":{"path":"Retouched/1/a-Edit.tif","id":"master",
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
    }

    #[test]
    fn verified_move_uses_the_live_version_and_rejects_stale_results() {
        let original = json!({"path":"moved/a.raw","id":"film","stamp":[105,49],"revision":"a"});
        let local = json!({"path":"Retouched/1/b.tif","id":"master","stamp":[140,34],"revision":"b",
            "retouched_from":{"id":"film","path":"a.raw"}});
        let mut room = Room {
            photos: vec![
                json!({"path":"moved/a.raw","id":"master"}),
                original.clone(),
                local.clone(),
            ],
            visible: vec![2],
            active: 2,
            module: Module::Deliver,
            ..Default::default()
        };
        let result = json!({"compare":true,"local":local,"original":original});
        room.photos[1]["star"] = json!(5);
        room.receive_retouch(result.clone());
        assert_eq!(room.comparison(2), vec![1, 2]);
        assert_eq!(room.photos[1]["star"], 5);
        assert!(room.fault.is_empty());
        room.photos[1]["revision"] = json!("new");
        room.receive_retouch(result.clone());
        assert!(!room.fault.is_empty());
        room.fault.clear();
        room.photos[1] = original;
        room.photos.pop();
        room.receive_retouch(result);
        assert_eq!(room.photos.len(), 2);
        assert!(!room.fault.is_empty());
    }
}
