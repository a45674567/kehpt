//! Only reconnect the locations and verified originals shown for review.
use super::*;

#[derive(serde::Deserialize)]
pub(super) struct Review {
    #[serde(skip)]
    input: String,
    drive: Option<String>,
    previous: String,
    directory: String,
    files: usize,
    #[serde(default)]
    offline: usize,
    #[serde(rename = "planToken")]
    token: String,
}

impl Review {
    pub(super) fn from_check(
        args: &[String],
        result: &serde_json::Value,
    ) -> Result<Option<Self>, String> {
        let (drive, input) = match args {
            [cmd, path, flag] if cmd == "relink" && flag == "--dry-run" => (None, path),
            [cmd, sub, name, path, flag]
                if cmd == "library" && sub == "relink" && flag == "--dry-run" =>
            {
                (Some(name), path)
            }
            _ => return Ok(None),
        };
        let invalid =
            "Couldn’t confirm the move. Check that the desktop and engine versions match.";
        let mut review: Self = serde_json::from_value(result.clone()).map_err(|_| invalid)?;
        if result["dry_run"] != true
            || result["relinked"] != false
            || review.drive.as_ref() != drive
            || review.files == 0
            || review.previous.is_empty()
            || review.directory.is_empty()
            || review.token.len() != 64
            || !review.token.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(invalid.into());
        }
        review.input = input.clone();
        Ok(Some(review))
    }

    fn matches(&self, drive: Option<&str>, path: &str) -> bool {
        self.drive.as_deref() == drive && self.input == path
    }

    fn show(&self, ui: &mut Ui) {
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.;
            let files = if self.files == 1 {
                "1 file verified".to_owned()
            } else {
                format!("{} files verified", count(self.files))
            };
            label(ui, &files);
            if self.offline > 0 {
                note(
                    ui,
                    format!("Still missing at the last scan · {}", count(self.offline)),
                );
            }
            ui.separator();
            note(ui, "Recorded location");
            ui.add(egui::Label::new(&self.previous).wrap().selectable(true));
            note(ui, "Reconnect to");
            ui.add(egui::Label::new(&self.directory).wrap().selectable(true));
        });
        note(ui,"Kehpt will recheck the files and back up the database before updating links. Originals stay in place.");
    }
}

impl Workspace {
    pub(super) fn reconnect(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for (kind, name) in [(false, "Shoot"), (true, "Library drive")] {
                if choice(ui, name, self.recover_drive == kind) {
                    self.recover_drive = kind;
                }
            }
        });
        if self.recover_drive {
            note(
                ui,
                "Use the catalogue name of a drive that had a deep scan before it moved.",
            );
            field(
                ui,
                "Catalogue name",
                &mut self.drive,
                "e.g. Studio archive",
                false,
            );
        } else {
            let mut original = self.shoot.clone();
            folder(ui, "Original location", &mut original);
            if original != self.shoot {
                let destination = self.new_location.clone();
                self.select_shoot(original);
                self.new_location = destination;
            }
            if action(ui, "Verify Originals", !self.shoot.is_empty(), false) {
                self.launch(&["verify", &self.shoot.clone()], false);
            }
            ui.collapsing("Renamed photos inside this shoot", |ui| {
                note(ui,"Find missing originals by matching verified contents. Reconnect updates the project and makes a backup. Sidecars stay in place.");
                let shoot = self.shoot.clone();
                if action(ui,"Find Matches",!shoot.is_empty(),false) {
                    self.launch(&["relink-renamed",&shoot,"--dry-run"],false);
                }
                if let Some(plan)=&self.rename_plan {
                    egui::ScrollArea::vertical().id_salt("rename-preview").max_height(160.).show(ui,|ui| {
                        for change in plan["renamed"].as_array().into_iter().flatten(){
                            ui.label(format!("{} → {}",change["from"].as_str().unwrap_or_default(),change["to"].as_str().unwrap_or_default()));
                        }
                    });
                    let token=plan["planToken"].as_str().unwrap_or_default().to_owned();
                    if action(ui,"Reconnect Matches",!token.is_empty(),true) {
                        self.launch(&["relink-renamed",&shoot,"--expect",&token],false);
                    }
                }
            });
        }
        ui.add_space(8.);
        folder(ui, "New location", &mut self.new_location);
        let path = self.new_location.clone();
        let drive = self.recover_drive.then(|| self.drive.clone());
        if self
            .move_review
            .as_ref()
            .is_some_and(|r| !r.matches(drive.as_deref(), &path))
        {
            self.move_review = None;
        }
        let token = self.move_review.as_ref().map(|review| review.token.clone());
        let mut args = if let Some(name) = &drive {
            vec!["library", "relink", name.as_str(), &path]
        } else {
            vec!["relink", &path]
        };
        if let Some(review) = &self.move_review {
            review.show(ui);
        } else {
            note(
                ui,
                "Check the files at the new location before reconnecting.",
            );
        }
        let valid = !path.trim().is_empty() && drive.as_ref().is_none_or(|d| !d.trim().is_empty());
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Check New Location", valid, self.move_review.is_none()) {
                args.push("--dry-run");
                self.launch(&args, false);
            } else if let Some(token) = token.as_deref().filter(|_| primary(ui, "Reconnect", valid))
            {
                args.extend(["--expect", token]);
                self.launch(&args, false);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response() -> serde_json::Value {
        json!({"previous":"/old/shoot","directory":"/new/shoot","files":1034,
               "dry_run":true,"relinked":false,"planToken":"a".repeat(64)})
    }

    #[test]
    fn check_requires_a_valid_preview_and_preserves_the_exact_input() {
        let args = ["relink", "../new/shoot", "--dry-run"].map(String::from);
        let review = Review::from_check(&args, &response()).unwrap().unwrap();
        assert!(review.matches(None, "../new/shoot"));
        assert!(!review.matches(None, "/other"));
        assert!(!review.matches(Some("Archive"), "../new/shoot"));
        for (field, value) in [
            ("files", json!(0)),
            ("planToken", json!(null)),
            ("planToken", json!("wrong")),
            ("relinked", json!(true)),
            ("drive", json!("Archive")),
            ("dry_run", json!(false)),
        ] {
            let mut result = response();
            result[field] = value;
            assert!(Review::from_check(&args, &result).is_err());
        }
        let args = ["relink-renamed", "../new/shoot", "--dry-run"].map(String::from);
        assert!(Review::from_check(&args, &response()).unwrap().is_none());
    }

    #[test]
    fn drive_review_fits_the_panel_and_clears_after_changing_inputs() {
        let args = ["library", "relink", "Archive", "/new", "--dry-run"].map(String::from);
        let mut result = response();
        result["drive"] = json!("Archive");
        result["offline"] = json!(12);
        result["directory"] = json!(format!("/new/{}", "a".repeat(150)));
        for (width, dark) in [(355., true), (720., false)] {
            let ctx = egui::Context::default();
            let mut app = Workspace::new(&ctx, true);
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            app.recover_drive = true;
            app.drive = "Archive".into();
            app.new_location = "/new".into();
            app.move_review = Review::from_check(&args, &result).unwrap();
            let frame = |app: &mut Workspace| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 1000.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let right = ui.max_rect().right();
                        app.reconnect(ui);
                        assert!(ui.min_rect().right() <= right + 1.);
                    });
                });
            };
            frame(&mut app);
            assert_eq!(app.move_review.as_ref().unwrap().offline, 12);
            app.drive = "Other drive".into();
            frame(&mut app);
            assert!(app.move_review.is_none());
        }
    }
}
