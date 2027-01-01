//! Resolve one stale autosave at a time. Other photos remain queued.
use super::*;

pub(super) struct Review {
    index: usize,
    disk: Value,
    token: String,
    pictures: pictures::Cache,
    confirm_discard: bool,
    changed_again: bool,
}

impl Room {
    pub(super) fn review_save(&mut self, index: usize, mut result: Value) {
        self.blocked = true;
        // The user may have made another adjustment before the worker replied.
        // Keep the latest in-memory edit, even if it was already queued again.
        self.pending.retain(|&i| i != index);
        self.pending.push_front(index);
        self.conflict = Some(Review {
            index,
            disk: result["disk"].take(),
            token: string(&result, "conflict").to_owned(),
            pictures: Default::default(),
            confirm_discard: false,
            changed_again: self.conflict.is_some(),
        });
    }

    pub(super) fn accept_save(&mut self, index: usize, mut result: Value) {
        let previous = &self.photos[index];
        let regroup = ["stack", "position"]
            .iter()
            .any(|&k| previous[k] != result["disk"][k]);
        if ["path", "stamp", "time"]
            .iter()
            .any(|&k| previous[k] != result["disk"][k])
        {
            self.order.invalidate(index);
        }
        self.photos[index] = result["disk"].take();
        if regroup {
            self.index.stacks = stacks::Index::new(&self.photos);
        }
        self.index.replace(index, &self.photos[index]);
        let forked = result["resolved"] == "both";
        let copy = self.photos.len();
        if forked {
            self.photos.push(result["local"].take());
        }
        self.review_history
            .resolve(index, self.photos.get(copy).map(|local| (copy, local)));
        // Undo belongs to the pending version, never the other writer's edit.
        for stack in [&mut self.changes, &mut self.redo] {
            stack.retain_mut(|(i, _)| {
                if *i != index {
                    return true;
                }
                *i = copy;
                forked
            });
        }
        if self.active == index {
            self.local.reset();
            self.pins = Default::default();
            self.snapshot.clear();
            if forked {
                self.select(copy);
            }
        }
        self.pending.retain(|&i| i != index);
        self.conflict = None;
        self.blocked = false;
        self.fault.clear();
        self.detail = Default::default();
        self.pictures = Default::default();
        self.filter();
        self.message = if forked {
            "Both versions saved".into()
        } else {
            "Using the version on disk".into()
        };
    }

    pub(super) fn conflict_panel(&mut self, ctx: &Context) {
        let Some(review) = self.conflict.as_mut() else {
            return;
        };
        let i = review.index;
        let local = &self.photos[i];
        let idle = self.job.is_none();
        let mut action = None;
        let mut retry = false;
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("conflict_title")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading("This version changed on disk");
                    ui.label(string(local, "path"));
                });
                if !self.fault.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                } else if review.changed_again {
                    ui.colored_label(accent(ui), "An edit changed again. Review the latest comparison before choosing.");
                } else {
                    ui.label("Keep both to save your edits as a separate version. The original photo stays in place.");
                }
            });
        egui::TopBottomPanel::bottom("conflict_buttons")
            .frame(frame)
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(12., 7.);
                if !idle {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking the saved version…");
                    });
                    return;
                }
                if !self.fault.is_empty() {
                    if theme::action(ui, "Back to pending edits", true, false) {
                        retry = true;
                    }
                } else if review.confirm_discard {
                    ui.label(
                        "Discard your unsaved changes to this version only? This cannot be undone.",
                    );
                    ui.horizontal_wrapped(|ui| {
                        if theme::action(ui, "Cancel", true, false)
                            || ctx.input(|i| i.key_pressed(Key::Escape))
                        {
                            review.confirm_discard = false;
                        }
                        if ui
                            .button(
                                RichText::new("Discard my changes")
                                    .color(ui.visuals().error_fg_color),
                            )
                            .clicked()
                        {
                            action = Some("--use-disk");
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if theme::action(ui, "Keep both", true, true) {
                            action = Some("--keep-both");
                        }
                        if theme::action(ui, "Use version on disk…", true, false) {
                            review.confirm_discard = true;
                        }
                        if self.pending.len() > 1 {
                            ui.label(format!(
                                "Other saves waiting  ·  {}",
                                self.pending.len() - 1
                            ));
                        }
                    });
                }
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            let height = (ui.available_height() - 294.).clamp(128., 460.);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(8.);
                ui.columns(2, |cols| {
                    for (index, (title, row)) in
                        [("Your changes", local), ("On disk", &review.disk)]
                            .into_iter()
                            .enumerate()
                    {
                        let ui = &mut cols[index];
                        theme::card(ui).show(ui, |ui| {
                            ui.label(RichText::new(title).font(theme::bold(16.)));
                            ui.add_space(5.);
                            review
                                .pictures
                                .comparison_preview(ui, &self.root, index, row, height);
                            ui.add_space(5.);
                            ui.label(string(row, "name"));
                            ui.label(decision_summary(row));
                        });
                    }
                });
                ui.add_space(12.);
                section(ui, "Differences");
                let differences = changes(local, &review.disk);
                if differences.is_empty() {
                    ui.label("No other visible settings differ.");
                }
                for (name, a, b) in differences {
                    ui.separator();
                    ui.columns(2, |cols| {
                        for (ui, value) in cols.iter_mut().zip([a, b]) {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(&name);
                                ui.label(value);
                            });
                        }
                    });
                }
            });
        });
        if retry {
            self.conflict = None;
            self.fault =
                "Could not resolve this edit. Retry the save to check the latest version.".into();
        } else if let Some(option) = action {
            let args = vec![
                "save".into(),
                self.root.clone(),
                option.into(),
                review.token.clone(),
            ];
            self.start(ctx, Task::Save(i), args, Some(local.clone()));
        }
    }
}

pub(super) fn decision_summary(row: &Value) -> String {
    let flag = match val(row, "flag") {
        1 => "Picked",
        -1 => "Rejected",
        _ => "Unflagged",
    };
    let rating = match val(row, "star") {
        0 => "Unrated".into(),
        1 => "1 star".into(),
        n => format!("{n} stars"),
    };
    format!("{rating}  ·  {flag}")
}

fn describe(v: &Value) -> String {
    match v {
        Value::Null => "Default".into(),
        Value::String(s) if s.is_empty() => "None".into(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.is_empty() => "None".into(),
        Value::Array(a) if a.len() <= 10 && a.iter().all(Value::is_string) => a
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(a) if a.len() == 1 => "1 entry".into(),
        Value::Array(a) => format!("{} entries", a.len()),
        Value::Object(o) => format!("{} entries", o.len()),
        _ => v.to_string(),
    }
}

fn changes(local: &Value, disk: &Value) -> Vec<(String, String, String)> {
    let mut fields = Vec::new();
    for (a, b, keys) in [
        (
            local,
            disk,
            vec![
                "title",
                "caption",
                "label",
                "keywords",
                "collections",
                "snapshots",
                "history",
            ],
        ),
        (&local["settings"], &disk["settings"], Vec::new()),
    ] {
        let names = if keys.is_empty() {
            [a, b]
                .into_iter()
                .filter_map(Value::as_object)
                .flat_map(|m| m.keys().map(String::as_str))
                .collect::<std::collections::BTreeSet<_>>()
        } else {
            keys.into_iter().collect()
        };
        for key in names {
            if a[key] == b[key] {
                continue;
            }
            let mut name = key.replace('_', " ");
            if let Some(letter) = name.get_mut(0..1) {
                letter.make_ascii_uppercase()
            }
            let left = describe(&a[key]);
            let right = describe(&b[key]);
            if left == right {
                fields.push((
                    name,
                    format!("{left} · Local"),
                    format!("{right} · Different on disk"),
                ));
            } else {
                fields.push((name, left, right));
            }
        }
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Room {
        let mut room = Room {
            photos: vec![
                json!({"id":"master","path":"a.jpg","settings":{"exposure":1.0},"star":4}),
                json!({"id":"other","path":"b.jpg","settings":{},"star":2}),
            ],
            pending: VecDeque::from([1, 0]),
            changes: vec![(0, json!({})), (1, json!({"contrast":1.2}))],
            redo: vec![(0, json!({"exposure":2.0}))],
            ..Default::default()
        };
        room.filter();
        room.review_save(
            0,
            json!({"disk":{"id":"master","star":3},"conflict":"first"}),
        );
        room
    }

    #[test]
    fn keep_both_moves_undo_to_copy_and_resumes_queue_after_fresh_review() {
        let mut room = pending();
        room.conflict.as_mut().unwrap().confirm_discard = true;
        let disk = json!({"id":"master","path":"a.jpg","settings":{"exposure":-0.5},"star":1});
        room.review_save(0, json!({"disk":disk,"conflict":"updated"}));
        let review = room.conflict.as_ref().unwrap();
        assert!(review.changed_again && !review.confirm_discard);
        assert_eq!(review.disk, disk);
        assert_eq!(room.pending, [0, 1]);
        assert!(room.blocked && !room.ready());
        let mut local = room.photos[0].clone();
        local["id"] = json!("copy");
        room.accept_save(0, json!({"disk":disk,"local":local,"resolved":"both"}));
        assert_eq!(room.active, 2);
        assert_eq!(room.visible, [0, 1, 2]);
        assert_eq!(room.pending, [1]);
        assert!(!room.blocked && room.conflict.is_none());
        assert_eq!(room.photos[2], local);
        assert_eq!(room.redo[0].0, 2);
        room.undo(false);
        assert_eq!(room.pending, [1, 2]);
        assert_eq!(room.photos[2]["settings"], json!({}));
        assert_eq!(room.photos[0], disk);
        assert_eq!(room.changes, [(1, json!({"contrast":1.2}))]);
    }

    #[test]
    fn use_disk_only_discards_changes_to_the_reviewed_photo() {
        let mut room = pending();
        room.select(1);
        let other = room.photos[1].clone();
        let disk = json!({"id":"master","path":"a.jpg","star":1});
        room.accept_save(0, json!({"disk":disk,"resolved":"disk"}));
        assert_eq!(room.photos, [disk, other]);
        assert_eq!(room.active, 1);
        assert_eq!(room.changes, [(1, json!({"contrast":1.2}))]);
        assert!(room.redo.is_empty());
        assert_eq!(room.pending, [1]);
        assert!(!room.blocked && room.conflict.is_none());
    }

    #[test]
    fn escape_cancels_discard_and_review_holds_shortcuts_and_writes() {
        for width in [640., 1260.] {
            let ctx = Context::default();
            theme::install(&ctx);
            let mut room = pending();
            room.conflict.as_mut().unwrap().confirm_discard = true;
            for key in [Key::Escape, Key::P] {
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
                assert!(!room.conflict.as_ref().unwrap().confirm_discard);
                assert_eq!(room.pending, [0, 1]);
                assert!(room.job.is_none() && room.photos[0]["flag"].is_null());
            }
        }
    }
}
