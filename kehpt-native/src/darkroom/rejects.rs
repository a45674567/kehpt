//! Clear rejection flags on explicitly selected versions. Originals and
//! external edit files never participate in this review.
use super::*;
use crate::canvas::quantity;
use review_history::Mark;

struct Entry {
    index: usize,
    mark: Option<Mark>,
    selected: bool,
    rated: bool,
    protected: &'static str,
}

pub(super) struct Review {
    rows: Vec<Entry>,
    preview: usize,
    selected: usize,
}

impl Review {
    pub(super) fn new(room: &Room) -> Self {
        let rows = room
            .visible
            .iter()
            .map(|&index| {
                let row = &room.photos[index];
                let protected = if room.reference == Some(index) {
                    "Pinned reference"
                } else if row["legacy"] == true {
                    "Classic edit"
                } else {
                    ""
                };
                Entry {
                    index,
                    mark: protected.is_empty().then(|| Mark::clear_reject(index, row)),
                    selected: false,
                    rated: val(row, "star") > 0,
                    protected,
                }
            })
            .collect();
        Self {
            rows,
            preview: room.active,
            selected: 0,
        }
    }

    fn select(&mut self, include: impl Fn(&Entry) -> bool) {
        self.selected = 0;
        for entry in &mut self.rows {
            entry.selected = entry.mark.is_some() && include(entry);
            self.selected += usize::from(entry.selected);
        }
    }

    fn selection(self) -> Vec<Mark> {
        self.rows
            .into_iter()
            .filter(|entry| entry.selected)
            .filter_map(|entry| entry.mark)
            .collect()
    }

    fn list(&mut self, ui: &mut Ui, photos: &[Value], root: &str, cache: &mut pictures::Cache) {
        ui.spacing_mut().item_spacing.y = 5.;
        egui::ScrollArea::vertical()
            .id_salt("rejected_versions")
            .show_rows(ui, 94., self.rows.len(), |ui, range| {
                for n in range {
                    let entry = &mut self.rows[n];
                    let i = entry.index;
                    let row = &photos[i];
                    let path = string(row, "path");
                    let width = ui.available_width();
                    let fill = if self.preview == i {
                        theme::raised(ui)
                    } else {
                        theme::panel(ui)
                    };
                    egui::Frame::new()
                        .fill(fill)
                        .inner_margin(8)
                        .corner_radius(6)
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(width - 16., 78.));
                            ui.horizontal(|ui| {
                                if !root.is_empty() && width > 370. {
                                    cache.thumbnail(ui, root, i, path);
                                }
                                ui.vertical(|ui| {
                                    ui.spacing_mut().interact_size.y = 23.;
                                    ui.spacing_mut().item_spacing.y = 3.;
                                    ui.spacing_mut().button_padding.y = 2.;
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                    let name = string(row, "name");
                                    let stars = "★".repeat(val(row, "star").clamp(0, 5) as usize);
                                    let title = format!("{name}  {stars}");
                                    if entry.mark.is_some() {
                                        if theme::check(ui, &mut entry.selected, &title)
                                            .on_hover_text(&title)
                                            .changed()
                                        {
                                            if entry.selected {
                                                self.selected += 1;
                                            } else {
                                                self.selected -= 1;
                                            }
                                            self.preview = i;
                                        }
                                    } else {
                                        ui.weak(format!("{}  ·  {title}", entry.protected));
                                    }
                                    ui.label(path).on_hover_text(path);
                                    if ui.selectable_label(self.preview == i, "Preview").clicked() {
                                        self.preview = i;
                                    }
                                });
                            });
                        });
                }
            });
    }

    fn preview(&self, ui: &mut Ui, photos: &[Value], root: &str, cache: &mut pictures::Cache) {
        let row = &photos[self.preview];
        let path = string(row, "path");
        let caption = format!("{}  ·  {}", base(path), string(row, "name"));
        ui.add(egui::Label::new(RichText::new(caption).strong()).truncate())
            .on_hover_text(path);
        cache.comparison_preview(ui, root, self.preview, row, ui.available_height().max(40.));
    }
}

impl Room {
    pub(super) fn rejects_panel(&mut self, ctx: &Context) {
        let Some(mut review) = self.rejects.take() else {
            return;
        };
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut apply = false;
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(12);
        egui::TopBottomPanel::top("reject_header").frame(frame).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Review rejects");
                ui.label(format!("{} in view",quantity(review.rows.len(),"version")));
                ui.add_space(8.);
                if ui.button("Select rated")
                    .on_hover_text("Select editable versions with at least one star")
                    .clicked()
                {
                    review.select(|entry| entry.rated);
                }
                if ui.button("Select all").clicked() {
                    review.select(|_| true);
                }
                if ui.button("Select none").clicked() {
                    review.select(|_| false);
                }
            });
            ui.label("Clear flags to return versions to the unflagged set. Stars, labels and edits stay intact.");
            ui.weak("Originals stay in place. No files are deleted.");
        });
        egui::TopBottomPanel::bottom("reject_footer")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    cancel |= theme::action(ui, "Cancel", true, false);
                    let action = format!("Clear {}", quantity(review.selected, "reject flag"));
                    apply = theme::action(ui, &action, self.ready() && review.selected > 0, true);
                    ui.weak("Undo restores these flags together.");
                });
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            if ui.available_width() >= 800. {
                ui.columns(2, |cols| {
                    review.list(&mut cols[0], &self.photos, &self.root, &mut self.pictures);
                    review.preview(&mut cols[1], &self.photos, &self.root, &mut self.pictures);
                });
            } else {
                let height = (ui.available_height() * 0.42).min(300.);
                ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
                    review.preview(ui, &self.photos, &self.root, &mut self.pictures);
                });
                review.list(ui, &self.photos, &self.root, &mut self.pictures);
            }
        });
        if !cancel {
            if apply {
                self.clear_rejects(review.selection());
            } else {
                self.rejects = Some(review);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shoot() -> Room {
        let mut room = Room {
            module: Module::Cull,
            source: Source::Rejected,
            auto: true,
            photos: vec![
                json!({"path":"A/1.nef","id":"master","name":"Original","star":4,"flag":-1,"label":"Red"}),
                json!({"path":"A/1.nef","id":"v2","name":"Mono","star":2,"flag":-1,"settings":{"look":"mono"}}),
                json!({"path":"A/2.nef","id":"master","name":"Original","flag":-1}),
                json!({"path":"A/3.nef","id":"master","name":"Original","star":3,"flag":-1,"legacy":true}),
                json!({"path":"A/4.nef","id":"master","name":"Original","star":5,"flag":-1}),
                json!({"path":"B/1.nef","id":"master","name":"Original","star":5,"flag":-1}),
                json!({"path":"A/5.nef","id":"master","name":"Original","star":5,"flag":1}),
            ],
            query: "a/".into(),
            reference: Some(4),
            ..Default::default()
        };
        room.filter();
        room
    }

    #[test]
    fn only_selected_rejects_change_and_one_undo_restores_the_filtered_versions() {
        let mut room = shoot();
        let before = room.photos.clone();
        let mut review = Review::new(&room);
        assert_eq!(review.selected, 0);
        review.select(|_| true);
        assert_eq!(review.selected, 3);
        review.select(|entry| entry.rated);
        assert_eq!(review.selected, 2);
        room.clear_rejects(review.selection());
        assert_eq!(room.visible, [2, 3, 4]);
        assert_eq!(room.pending, [0, 1]);
        let mut expected = before.clone();
        expected[0]["flag"] = json!(0);
        expected[1]["flag"] = json!(0);
        assert_eq!(room.photos, expected);
        assert!(room.history_action(false).1.contains("2 reject flags"));
        room.undo_action(false);
        assert_eq!(room.photos, before);
        assert_eq!(room.pending, [0, 1]);
        assert_eq!(room.visible, [0, 1, 2, 3, 4]);
        assert!(!room.history_action(false).0);
        room.pending.clear();
        room.source = Source::All;
        room.filters = Filters::at_least(4);
        room.filter();
        room.undo_action(true);
        assert_eq!(room.photos, expected);
        assert_eq!(room.visible, [0, 4, 6]);
        assert_eq!(room.pending, [0, 1]);
        assert_eq!(room.query, "a/");
        room.undo_action(false);
        room.decision("star", json!(5));
        assert!(!room.history_action(true).0);
    }

    #[test]
    fn changed_selection_or_version_cancels_the_entire_operation() {
        for change in 0..5 {
            let mut room = shoot();
            let mut review = Review::new(&room);
            review.select(|_| true);
            match change {
                0 => room.photos[2]["id"] = json!("different"),
                1 => room.photos[2]["flag"] = json!(1),
                2 => room.reference = Some(2),
                3 => room.filters = Filters::at_least(2),
                _ => room.blocked = true,
            }
            room.filter();
            let before = room.photos.clone();
            room.clear_rejects(review.selection());
            assert!(!room.fault.is_empty());
            assert_eq!(room.photos, before);
            assert!(room.pending.is_empty());
        }
        let mut room = shoot();
        let mut review = Review::new(&room);
        review.select(|_| true);
        room.clear_rejects(review.selection());
        room.pending.clear();
        room.photos[2]["path"] = json!("other.nef");
        let before = room.photos.clone();
        room.undo_action(false);
        assert_eq!(room.photos, before);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn save_conflicts_only_replay_surviving_local_marks() {
        for both in [false, true] {
            let mut room = shoot();
            let mut review = Review::new(&room);
            review.select(|entry| entry.rated);
            room.clear_rejects(review.selection());
            let disk = json!({"path":"A/1.nef","id":"master","flag":1});
            let local = json!({"path":"A/1.nef","id":"local","flag":0});
            room.accept_save(
                0,
                json!({"disk":disk, "local":local, "resolved":if both {"both"} else {"disk"}}),
            );
            room.undo_action(false);
            assert_eq!(room.photos[0], disk);
            assert_eq!(room.photos[1]["flag"], -1);
            assert!(!room.pending.contains(&0));
            if both {
                assert_eq!(room.photos[7]["flag"], -1);
                assert!(room.pending.contains(&7));
            }
        }
    }

    #[test]
    fn a_large_set_stays_one_action_after_the_last_visible_reject_disappears() {
        let mut room = Room {
            module: Module::Library,
            source: Source::Rejected,
            photos: (0..1_000)
                .map(|i| json!({"path":format!("{i}.jpg"),"id":"master","flag":-1}))
                .collect(),
            ..Default::default()
        };
        room.filter();
        let mut review = Review::new(&room);
        review.select(|_| true);
        room.clear_rejects(review.selection());
        assert!(room.visible.is_empty());
        room.undo_action(false);
        assert_eq!(room.visible.len(), 1000);
        assert_eq!(room.pending.len(), 1000);
        room.undo_action(true);
        assert!(room.visible.is_empty());
        assert_eq!(room.pending.len(), 1000);
    }

    #[test]
    #[ignore = "requires the kehpt engine beside the desktop test executable"]
    fn reject_review_survives_reopen_and_undo_on_two_versions_of_one_original() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("portrait.jpg");
        image::RgbImage::from_pixel(64, 48, image::Rgb([123, 100, 90]))
            .save(&original)
            .unwrap();
        let bytes = std::fs::read(&original).unwrap();
        let open = || {
            let data = engine()
                .unwrap()
                .args(["project", "open"])
                .arg(dir.path())
                .output()
                .unwrap();
            assert!(
                data.status.success(),
                "{}",
                String::from_utf8_lossy(&data.stderr)
            );
            let mut info: Value = serde_json::from_slice(&data.stdout).unwrap();
            std::mem::take(info["photos"].as_array_mut().unwrap())
        };
        let ctx = Context::default();
        let save = |room: &mut Room| {
            room.last_change = None;
            let deadline = Instant::now() + Duration::from_secs(30);
            while !room.ready() {
                room.poll(&ctx);
                assert!(
                    room.fault.is_empty() && room.conflict.is_none(),
                    "{}",
                    room.fault
                );
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let mut room = Room {
            root: dir.path().display().to_string(),
            photos: open(),
            module: Module::Cull,
            ..Default::default()
        };
        room.filter();
        room.decision("flag", json!(-1));
        room.decision("star", json!(4));
        save(&mut room);
        let mut version = room.photos[0].clone();
        version["new"] = json!(true);
        version["name"] = json!("Warm");
        version["id"] = json!("local-42");
        version["star"] = json!(3);
        room.photos.push(version);
        room.dirty_version(1);
        save(&mut room);
        room.source = Source::Rejected;
        room.filter();
        let mut review = Review::new(&room);
        review.select(|_| true);
        room.clear_rejects(review.selection());
        for expected in [0, -1, 0] {
            if expected == -1 {
                room.undo_action(false);
            } else if room.history_action(true).0 {
                room.undo_action(true);
            }
            save(&mut room);
            let reopened = open();
            assert_eq!(reopened.len(), 2);
            assert!(reopened.iter().all(|row| row["flag"] == expected));
            assert_eq!(reopened[0]["star"], 4);
            assert_eq!(reopened[1]["star"], 3);
            assert_eq!(std::fs::read(&original).unwrap(), bytes);
        }
    }

    #[test]
    fn review_and_escape_never_write_even_with_checked_rows() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = shoot();
        let before = room.photos.clone();
        let mut review = Review::new(&room);
        review.select(|_| true);
        room.rejects = Some(review);
        for width in [480., 1024., 1280.] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 620.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| room.rejects_panel(ctx));
            assert!(!output.shapes.is_empty());
            assert_eq!(room.rejects.as_ref().unwrap().selected, 3);
        }
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| room.rejects_panel(ctx));
        assert!(room.rejects.is_none() && room.pending.is_empty());
        assert_eq!(room.photos, before);
    }
}
