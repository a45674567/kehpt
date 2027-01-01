//! Review one verified backup at a time, for one photo or the whole project.
use super::*;

#[derive(Default)]
pub(super) struct Review {
    report: Value,
    selected: usize,
    confirm: bool,
    pictures: pictures::Cache,
}

impl Review {
    pub(super) fn new(report: Value) -> Self {
        Self {
            report,
            ..Self::default()
        }
    }
}

fn restore_args(root: &str, photo: Option<&str>, token: Option<String>) -> Vec<String> {
    let mut args = vec!["restore".into(), root.to_owned()];
    if let Some(path) = photo {
        args.push(format!("--photo={path}"));
    }
    if let Some(token) = token {
        args.extend(["--write".into(), "--expect".into(), token]);
    }
    args
}

impl Room {
    pub(super) fn scan_backups(&mut self, ctx: &Context) {
        self.check_backups(ctx, None);
    }

    pub(super) fn check_backups(&mut self, ctx: &Context, photo: Option<String>) {
        if self.ready() {
            let args = restore_args(&self.root, photo.as_deref(), None);
            self.restore = Some(Review::new(json!({"photo":photo})));
            self.start(ctx, Task::Restore, args, None);
        }
    }

    pub(super) fn restore_panel(&mut self, ctx: &Context) {
        let ready = self.ready();
        let Some(review) = &mut self.restore else {
            return;
        };
        let choices = review.report["choices"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        let failed = !self.fault.is_empty();
        let mut back = false;
        let mut scan = false;
        let mut all = false;
        let scope = review.report["photo"].as_str().map(str::to_owned);
        let mut token = None;
        let mut scroll = false;
        if ready && ctx.input(|i| i.key_pressed(Key::Escape)) {
            if review.confirm {
                review.confirm = false;
            } else {
                back = true;
            }
        }
        if ready && !failed && !review.confirm && !choices.is_empty() {
            let delta = ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                    1
                } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                    -1
                } else {
                    0
                }
            });
            if delta != 0 {
                review.selected = review
                    .selected
                    .saturating_add_signed(delta)
                    .min(choices.len() - 1);
                scroll = true;
            }
        }
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("restore_header")
            .frame(frame)
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(12., 7.);
                ui.horizontal_wrapped(|ui| {
                    back |= theme::action(ui, "Back", ready, false);
                    ui.heading("Restore edits");
                    if let Some(path) = &scope {
                        ui.strong(base(path)).on_hover_text(path);
                    }
                    if ready && !failed && !choices.is_empty() {
                        if choices.len() == 1 {
                            ui.label("1 backup");
                        } else {
                            ui.label(format!(
                                "{} of {} backups",
                                review.selected + 1,
                                choices.len()
                            ));
                        }
                    }
                    scan = theme::action(ui, "Check again", ready && !review.confirm, false);
                    if scope.is_some() {
                        all = theme::action(
                            ui,
                            "Check whole project",
                            ready && !review.confirm,
                            false,
                        );
                    }
                });
            });
        if ready && !failed {
            if let Some(row) = choices.get(review.selected) {
                egui::TopBottomPanel::bottom("restore_choice")
                    .frame(frame)
                    .show(ctx, |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(12., 7.);
                        if review.confirm {
                            let path = string(row, "path");
                            let date = string(row, "date");
                            ui.strong(format!("Restore backup {} of {} for {path}?", review.selected + 1, choices.len()));
                            ui.label(format!("{date}  ·  {}  ·  {}", conflict::decision_summary(row), details(row)));
                            if row["damaged"].is_string() {
                                ui.label("Kehpt will preserve the damaged file in the recovery folder before replacing it.");
                            } else {
                                ui.label("Kehpt will create a new edit file beside the photo.");
                            }
                            ui.horizontal_wrapped(|ui| {
                                if theme::action(ui, "Cancel", true, false) {
                                    review.confirm = false;
                                }
                                if theme::action(ui, "Restore edits", true, true) {
                                    token = Some((string(row, "path").to_owned(), string(row, "plan").to_owned()));
                                }
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                if theme::action(ui, "Restore this backup…", true, true) {
                                    review.confirm = true;
                                }
                                ui.label("The original photo stays unchanged.");
                            });
                        }
                    });
            }
        }
        if ready && !failed && !choices.is_empty() {
            let width = (ctx.screen_rect().width() * 0.32).clamp(208., 360.);
            egui::SidePanel::left("backup_list")
                .exact_width(width)
                .resizable(false)
                .frame(frame)
                .show(ctx, |ui| {
                    section(ui, "Edit backups");
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_enabled_ui(!review.confirm, |ui| {
                            let mut path = "";
                            for (i, choice) in choices.iter().enumerate() {
                                if path != string(choice, "path") {
                                    path = string(choice, "path");
                                    ui.add_space(10.);
                                    ui.strong(path);
                                    ui.label(if choice["damaged"].is_string() {
                                        "Damaged edit file"
                                    } else {
                                        "Missing edit file"
                                    });
                                    ui.add_space(4.);
                                }
                                let n = val(choice, "versions");
                                let count = if n == 1 {
                                    "1 version".into()
                                } else {
                                    format!("{n} versions")
                                };
                                let label = format!(
                                    "{}\n{}  ·  {}\n{}",
                                    string(choice, "date"),
                                    count,
                                    conflict::decision_summary(choice),
                                    details(choice)
                                );
                                let response = ui.add_sized(
                                    [ui.available_width(), 72.],
                                    egui::SelectableLabel::new(i == review.selected, label),
                                );
                                if response.clicked() {
                                    review.selected = i;
                                }
                                if scroll && review.selected == i {
                                    response.scroll_to_me(None);
                                }
                            }
                        });
                        notices(ui, &review.report);
                    });
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            if !ready {
                ui.centered_and_justified(|ui| ui.spinner());
                return;
            }
            let height = (ui.available_height() - 195.).clamp(140., 510.);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(12.);
                if failed {
                    ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                    ui.label("Check again to review the current files.");
                } else if let Some(row) = choices.get(review.selected) {
                    theme::card(ui).show(ui, |ui| {
                        ui.heading(string(row, "path"));
                        ui.label(string(row, "date"));
                        if shared_time(choices, review.selected) {
                            ui.label("Several backups show this time. Compare the previews and edit details before restoring.");
                        }
                        ui.add_space(8.);
                        if row["settings"].is_object() {
                            review.pictures.comparison_preview(
                                ui, &self.root, review.selected, row, height,
                            );
                        } else {
                            ui.label("Preview unavailable for this backup.");
                        }
                        ui.add_space(6.);
                        ui.label(format!("{}  ·  {}", string(row, "name"), conflict::decision_summary(row)));
                        ui.weak(details(row));
                        let n = val(row, "versions");
                        if n > 1 {
                            ui.label(format!("Previewing the first version. All {n} versions will be restored."));
                        }
                        if row["companions"] == true {
                            ui.label("Kehpt will use these edits and leave companion files in place.");
                        }
                    });
                } else {
                    ui.heading("No matching backups");
                    if let Some(path) = &scope {
                        ui.strong(path);
                        if let Some(reason) = review.report["skipped"][0]["reason"].as_str() {
                            ui.label(reason);
                        } else {
                            ui.label("No verified backup matches this photo. Check the whole project to look for other missing edits.");
                        }
                    } else {
                        ui.label("Kehpt only offers backups for missing or damaged edit files.");
                        ui.label("Open the whole project folder with its original photos and recovery files.");
                    }
                    notices(ui, &review.report);
                }
            });
        });
        if back {
            self.restore = None;
            if failed {
                self.open(ctx, self.root.clone());
            }
        } else if all {
            self.scan_backups(ctx);
        } else if scan {
            self.check_backups(ctx, scope);
        } else if let Some((path, plan)) = token {
            // A project-wide review still restores just one photo. Only recheck
            // its potential duplicates and its backup before applying the plan.
            let args = restore_args(&self.root, Some(&path), Some(plan));
            self.restore = Some(Review::new(json!({"photo":path})));
            self.start(ctx, Task::Restore, args, None);
        }
    }
}

// The engine groups by photo, then orders backups by modification time.
// Copying a project can give different edits the same displayed timestamp.
fn shared_time(choices: &[Value], index: usize) -> bool {
    let Some(row) = choices.get(index) else {
        return false;
    };
    [index.checked_sub(1), Some(index + 1)]
        .into_iter()
        .flatten()
        .filter_map(|i| choices.get(i))
        .any(|other| other["path"] == row["path"] && other["date"] == row["date"])
}

fn details(row: &Value) -> String {
    let count = val(row, "history");
    let history = match count {
        0 => "No earlier adjustments".into(),
        1 => "1 history entry".into(),
        n => format!("{n} history entries"),
    };
    if !row["settings"].is_object() {
        return history;
    }
    let ev = row["settings"]["exposure"].as_f64().unwrap_or_default();
    format!("Exposure {ev:+.2} EV  ·  {history}")
}

fn notices(ui: &mut Ui, report: &Value) {
    let stats = &report["scan"];
    if val(stats, "backupFiles") > 0 {
        ui.add_space(8.);
        ui.weak(format!(
            "Checked {} of {} originals by content",
            val(stats,"hashed"), val(stats,"photos")
        )).on_hover_text("Only files with the same size can be duplicates. Kehpt checks their contents before restoring.");
    }
    let invalid = val(report, "invalid");
    if invalid > 0 {
        ui.add_space(8.);
        ui.label(format!("Unverified backups skipped  ·  {invalid}"));
    }
    if report["photo"].is_string() {
        return;
    }
    if let Some(skipped) = report["skipped"].as_array().filter(|s| !s.is_empty()) {
        ui.collapsing(format!("Left unchanged  ·  {}", skipped.len()), |ui| {
            for item in skipped {
                ui.strong(string(item, "path"));
                ui.label(string(item, "reason"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_backups_warn_only_for_the_same_photo_and_display_time() {
        let choices = [
            json!({"path":"one.jpg","date":"Today"}),
            json!({"path":"one.jpg","date":"Yesterday"}),
            json!({"path":"one.jpg","date":"Yesterday"}),
            json!({"path":"two.jpg","date":"Yesterday"}),
        ];
        assert!(!shared_time(&choices, 0));
        assert!(shared_time(&choices, 1));
        assert!(shared_time(&choices, 2));
        assert!(!shared_time(&choices, 3));
    }

    #[test]
    fn restore_scopes_the_write_to_the_reviewed_row_even_with_unusual_names() {
        assert_eq!(restore_args("Trip", None, None), ["restore", "Trip"]);
        assert_eq!(
            restore_args("Trip", Some("-Day one/frame.jpg"), Some("review".into())),
            [
                "restore",
                "Trip",
                "--photo=-Day one/frame.jpg",
                "--write",
                "--expect",
                "review"
            ]
        );
    }

    #[test]
    fn backup_navigation_and_cancel_never_write_or_leak_shortcuts() {
        for (width, dark) in [(640., false), (1260., true)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            let mut room = Room {
                photos: vec![json!({"path":"test.jpg","star":3})],
                visible: vec![0],
                restore: Some(Review::new(json!({"choices":[
                    {"path":"test.jpg","settings":{},"date":"Today","versions":2,"plan":"first"},
                    {"path":"test.jpg","settings":{},"date":"Yesterday","versions":1,"plan":"second"}
                ]}))),
                ..Default::default()
            };
            for key in [
                Key::ArrowDown,
                Key::P,
                Key::ArrowUp,
                Key::Escape,
                Key::Escape,
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 480.),
                    )),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    room.show(ctx, false);
                });
                assert!(!output.shapes.is_empty());
                if let Some(review) = &mut room.restore {
                    assert_eq!(review.selected, 1);
                    if key == Key::ArrowDown {
                        review.confirm = true;
                    }
                    if key == Key::Escape {
                        assert!(!review.confirm);
                    }
                }
                assert!(
                    room.job.is_none()
                        && room.pending.is_empty()
                        && room.photos[0]["flag"].is_null()
                );
            }
            assert!(room.restore.is_none());
        }
    }
}
