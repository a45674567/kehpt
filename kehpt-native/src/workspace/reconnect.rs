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
            if self.drive.is_some() && self.previous == self.directory {
                note(ui, "Verified copy at the recorded location");
            } else {
                note(ui, "Recorded location");
                ui.add(egui::Label::new(&self.previous).wrap().selectable(true));
                note(ui, "Reconnect to");
            }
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
                "Use the catalogue name from the last deep scan. You can verify a restored copy at the same location.",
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
        let location = if self.recover_drive {
            "Drive location"
        } else {
            "New location"
        };
        folder(ui, location, &mut self.new_location);
        let drive = self.recover_drive.then_some(self.drive.as_str());
        if let Some(request) = review_move(ui, &mut self.move_review, drive, &self.new_location) {
            self.launch(
                &request.iter().map(String::as_str).collect::<Vec<_>>(),
                false,
            );
        }
    }
}

// Keep panel layout and the reviewed command independent of the native
// workspace, which installs the macOS menu on the application thread.
fn review_move(
    ui: &mut Ui,
    review: &mut Option<Review>,
    drive: Option<&str>,
    path: &str,
) -> Option<Vec<String>> {
    if review.as_ref().is_some_and(|r| !r.matches(drive, path)) {
        *review = None;
    }
    if let Some(review) = review.as_ref() {
        review.show(ui);
    } else {
        note(ui, "Check the files at this location before reconnecting.");
    }
    let check_label = if drive.is_some() {
        "Check Drive"
    } else {
        "Check New Location"
    };
    let valid = !path.trim().is_empty() && drive.is_none_or(|d| !d.trim().is_empty());
    ui.horizontal_wrapped(|ui| {
        let token = if action(ui, check_label, valid, review.is_none()) {
            None
        } else {
            let checked = review.as_ref()?;
            if !primary(ui, "Reconnect", valid) {
                return None;
            }
            Some(checked.token.as_str())
        };
        let mut args = match drive {
            Some(name) => vec!["library", "relink", name, path],
            None => vec!["relink", path],
        };
        if let Some(token) = token {
            args.extend(["--expect", token]);
        } else {
            args.push("--dry-run");
        }
        Some(args.into_iter().map(String::from).collect())
    })
    .inner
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
        for (width, dark, same_path) in [
            (355., true, true),
            (355., true, false),
            (720., false, false),
            (720., false, true),
        ] {
            result["previous"] = if same_path {
                result["directory"].clone()
            } else {
                json!("/old")
            };
            let ctx = egui::Context::default();
            theme::install(&ctx);
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let mut review = Review::from_check(&args, &result).unwrap();
            let frame = |review: &mut Option<Review>, drive: &str| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 1000.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let right = ui.max_rect().right();
                        field(
                            ui,
                            "Catalogue name",
                            &mut drive.to_owned(),
                            "e.g. Studio archive",
                            false,
                        );
                        folder(ui, "Drive location", &mut String::from("/new"));
                        assert!(review_move(ui, review, Some(drive), "/new").is_none());
                        assert!(ui.min_rect().right() <= right + 1.);
                    });
                });
            };
            frame(&mut review, "Archive");
            assert_eq!(review.as_ref().unwrap().offline, 12);
            frame(&mut review, "Other drive");
            assert!(review.is_none());
        }
    }
}
