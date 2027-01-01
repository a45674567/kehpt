//! A path change is independent of a refresh. Keep the photographer's
//! choices, but never carry a prior copy approval across a move.
use super::*;

impl Migration {
    pub(super) fn can_locate(&self, root: &str, project: &Value) -> bool {
        (self.refresh || self.resume)
            && !root.is_empty()
            && self.destination == root
            && project["catalog"] == self.path
    }

    pub(super) fn locate_catalog(&mut self, ui: &mut Ui) -> Option<(Task, Vec<String>)> {
        let clicked = ui
            .horizontal_wrapped(|ui| {
                let select = ui.button("Locate catalog…").clicked();
                ui.label("Use an unchanged catalog that moved or was renamed.");
                select
            })
            .inner;
        if !clicked {
            return None;
        }
        let file = rfd::FileDialog::new()
            .set_title("Locate the same Lightroom Classic catalog")
            .add_filter("Lightroom Classic", &["lrcat"])
            .pick_file()?;
        Some(self.catalog_action(file.display().to_string(), None))
    }

    fn catalog_action(&mut self, file: String, token: Option<String>) -> (Task, Vec<String>) {
        self.plan["plan"] = Value::Null;
        let mut args = vec!["locate-catalog".into(), self.destination.clone(), file];
        if let Some(plan) = token {
            args.extend(["--write".into(), "--expect".into(), plan]);
        }
        (Task::LocateCatalog, args)
    }

    pub(super) fn confirm_catalog(&mut self, ui: &mut Ui) -> Option<(Task, Vec<String>)> {
        ui.heading("Use this catalog location?");
        ui.add_space(8.);
        ui.label("The catalog matches the last copy. Only the saved location will change. Photos, presets and edits stay where they are.");
        section(ui, "Previous location");
        ui.label(string(&self.catalog_review, "previous"));
        section(ui, "Verified location");
        ui.label(string(&self.catalog_review, "catalog"));
        ui.add_space(12.);
        ui.separator();
        ui.label("Check the migration separately when your photo drives are connected.");
        let mut cancel =
            ui.is_enabled() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let save = ui
            .horizontal_wrapped(|ui| {
                cancel |= ui.button("Cancel").clicked();
                theme::action(ui, "Save location", true, true)
            })
            .inner;
        if cancel {
            self.catalog_review = Value::Null;
            return None;
        }
        save.then(|| {
            self.catalog_action(
                string(&self.catalog_review, "catalog").to_owned(),
                Some(string(&self.catalog_review, "plan").to_owned()),
            )
        })
    }
}

impl Room {
    pub(crate) fn catalog_checked(&mut self, mut value: Value) {
        if value["written"] == true {
            self.migration.path = string(&value, "catalog").to_owned();
            self.info["project"] = value["project"].take();
            self.migration.catalog_review = Value::Null;
            self.message = "Catalog location saved".into();
        } else if value["previous"] != self.migration.path {
            self.fault = "The catalog location changed. Reopen the project and try again.".into();
        } else {
            self.migration.catalog_review = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(resume: bool) -> Room {
        let project = json!({"catalog":"old.lrcat","noInstalled":true});
        let mut migration = Migration::existing(&project, "Trip", resume);
        migration.plan =
            json!({"plan":"old-check","files":1,"resumeIssues":[],"roots":{"10":"old"}});
        migration.map.insert("10".into(), "Drive".into());
        Room {
            root: "Trip".into(),
            info: json!({"project":project}),
            migration,
            ..Default::default()
        }
    }

    #[test]
    fn changing_the_location_invalidates_the_copy_and_keeps_drive_choices() {
        for resume in [true, false] {
            let mut room = room(resume);
            let m = &mut room.migration;
            assert!(m.can_locate(&room.root, &room.info["project"]));
            assert!(!m.can_locate("Other", &room.info["project"]));
            assert!(m.can_copy());
            let (_, check) = m.catalog_action("new.lrcat".into(), None);
            assert_eq!(check, ["locate-catalog", "Trip", "new.lrcat"]);
            assert!(!m.can_copy());
            room.catalog_checked(
                json!({"previous":"another.lrcat","catalog":"new.lrcat","plan":"bad"}),
            );
            assert!(room.migration.catalog_review.is_null() && !room.fault.is_empty());
            room.catalog_checked(
                json!({"previous":"old.lrcat","catalog":"new.lrcat","plan":"review"}),
            );
            assert_eq!(room.migration.path, "old.lrcat");
            let (_, save) = room
                .migration
                .catalog_action("new.lrcat".into(), Some("review".into()));
            assert_eq!(
                save,
                [
                    "locate-catalog",
                    "Trip",
                    "new.lrcat",
                    "--write",
                    "--expect",
                    "review"
                ]
            );
            room.catalog_checked(json!({"written":true,"catalog":"new.lrcat","project":{"catalog":"new.lrcat","noInstalled":true}}));
            let m = room.migration;
            assert!(m.catalog_review.is_null() && !m.can_copy());
            assert_eq!(room.info["project"]["catalog"], "new.lrcat");
            assert_eq!(
                m.args(false),
                [
                    "migrate",
                    "new.lrcat",
                    "Trip",
                    "--root",
                    "10=Drive",
                    "--no-installed",
                    if resume { "--resume" } else { "--refresh" }
                ]
            );
            assert!(room.job.is_none());
        }
    }

    #[test]
    fn escape_leaves_the_original_path_and_does_not_start_a_refresh() {
        for (width, dark) in [(560., false), (1280., true)] {
            let mut room = room(false);
            let next = format!("{}Trip.lrcat", "Weddings and portraits/".repeat(14));
            room.catalog_checked(json!({"previous":"old.lrcat","catalog":next,"plan":"review"}));
            let ctx = Context::default();
            theme::install(&ctx);
            theme::appearance(&ctx, dark);
            for cancel in [false, true] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 410.),
                    )),
                    events: if cancel {
                        vec![egui::Event::Key {
                            key: Key::Escape,
                            physical_key: None,
                            repeat: false,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        }]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                };
                let result = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| room.migration(ui));
                });
                assert!(!result.shapes.is_empty());
                assert_eq!(room.migration.catalog_review.is_null(), cancel);
                assert_eq!(room.migration.path, "old.lrcat");
                assert!(room.job.is_none());
            }
        }
    }
}
