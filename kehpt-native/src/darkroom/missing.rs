//! Browse a migration snapshot without touching source drives.
use super::*;
use egui::{Align, Layout};

struct Row {
    path: String,
    lower: String,
    root: Option<i64>,
}

pub(super) struct Review {
    saved: bool,
    roots: Value,
    counts: BTreeMap<i64, usize>,
    rows: Vec<Row>,
    root: Option<i64>,
    query: String,
    visible: Vec<usize>,
    copied: bool,
    reset: bool,
}

impl Review {
    pub(super) fn new(report: &Value, saved: bool) -> Self {
        let roots = report["roots"].clone();
        let mut counts = BTreeMap::new();
        let paths = report["missing"].as_array().map_or(&[][..], Vec::as_slice);
        let ids = report["missingRootIds"]
            .as_array()
            .filter(|ids| ids.len() == paths.len() && (!saved || report["verified"] == true));
        let mut rows = Vec::with_capacity(paths.len());
        for (i, path) in paths.iter().enumerate() {
            let Some(path) = path.as_str() else { continue };
            let root = ids
                .and_then(|ids| ids[i].as_i64())
                .filter(|id| roots[id.to_string()].is_string());
            if let Some(id) = root {
                *counts.entry(id).or_default() += 1;
            }
            rows.push(Row {
                path: path.into(),
                lower: path.to_lowercase(),
                root,
            });
        }
        let root = (counts.len() == 1 && counts.values().next() == Some(&rows.len()))
            .then(|| *counts.keys().next().unwrap());
        Self {
            saved,
            roots,
            counts,
            root,
            query: String::new(),
            visible: (0..rows.len()).collect(),
            rows,
            copied: false,
            reset: true,
        }
    }

    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        let terms = library_index::terms(&query);
        self.visible.clear();
        self.visible
            .extend(self.rows.iter().enumerate().filter_map(|(i, row)| {
                (self.root.is_none_or(|id| row.root == Some(id))
                    && terms.iter().all(|word| row.lower.contains(word)))
                .then_some(i)
            }));
        self.copied = false;
        self.reset = true;
    }

    fn locate(&self, room: &mut Room, folder: PathBuf) {
        let Some(id) = self.root else { return };
        if self.saved {
            room.migration = Migration::existing(&room.info["project"], &room.root, false);
            room.migration.plan = json!({"roots":self.roots});
        }
        room.migration
            .map
            .insert(id.to_string(), folder.display().to_string());
        // A prior approval only covers the exact locations that were checked.
        room.migration.plan["plan"] = Value::Null;
    }

    fn controls(&mut self, ui: &mut Ui) -> bool {
        let mut locate = false;
        let before = self.root;
        if self.counts.is_empty() {
            ui.label("This older report has no drive details. Check the migration again to locate folders.");
        } else {
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("missing-root")
                    .selected_text(self.root.map_or_else(
                        || "All locations".into(),
                        |id| format!("Root {id}   ·   {}", self.counts[&id]),
                    ))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.root, None, "All locations");
                        for (&id, count) in &self.counts {
                            let path = string(&self.roots, &id.to_string());
                            ui.selectable_value(
                                &mut self.root,
                                Some(id),
                                format!("Root {id}   ·   {count}"),
                            )
                            .on_hover_text(path);
                        }
                    });
                locate = theme::action(ui, "Locate folder…", self.root.is_some(), false);
                if self.root.is_none() {
                    ui.weak("Choose a root to locate its folder.");
                }
            });
            if let Some(id) = self.root {
                let path = string(&self.roots, &id.to_string());
                ui.add(egui::Label::new(path).truncate())
                    .on_hover_text(path);
            }
        }
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(egui::Id::new("missing-search"))
                .hint_text("Search by filename or folder")
                .desired_width(f32::INFINITY),
        );
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
            field.request_focus();
        }
        if field.changed() || before != self.root {
            self.filter();
        }
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} of {} originals",
                self.visible.len(),
                self.rows.len()
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::action(
                    ui,
                    if self.copied { "Copied" } else { "Copy paths" },
                    !self.visible.is_empty(),
                    false,
                ) {
                    ui.ctx().copy_text(
                        self.visible
                            .iter()
                            .map(|&i| self.rows[i].path.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    self.copied = true;
                }
            });
        });
        locate
    }

    fn list(&mut self, ui: &mut Ui) {
        ui.separator();
        if self.visible.is_empty() {
            ui.label("No originals match this search.");
            return;
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("missing-paths")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reset) {
            area = area.vertical_scroll_offset(0.);
        }
        let height = ui.text_style_height(&egui::TextStyle::Body) * 2. + 16.;
        area.show_rows(ui, height, self.visible.len(), |ui, range| {
            for pos in range {
                let row = &self.rows[self.visible[pos]];
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_height(height);
                        ui.spacing_mut().item_spacing.y = 2.;
                        let name = base(&row.path);
                        let title = row
                            .root
                            .map_or_else(|| name.into(), |id| format!("{name}    ·    Root {id}"));
                        ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                        ui.add(
                            egui::Label::new(RichText::new(&row.path).color(theme::sub(ui)))
                                .truncate(),
                        )
                        .on_hover_text(&row.path);
                    },
                );
            }
        });
    }
}

impl Room {
    pub(super) fn missing_panel(&mut self, ctx: &Context) {
        let Some(mut review) = self.missing_review.take() else {
            return;
        };
        let mut back = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let mut locate = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(820.);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        back |= ui.button("Back").clicked();
                        ui.heading("Missing originals");
                    });
                    ui.add_space(6.);
                    ui.label(if review.saved {
                        "Last completed Lightroom copy. Source drives have not been checked again."
                    } else {
                        "Last migration check. Locating a folder requires a new check before copying."
                    });
                    ui.add_space(6.);
                    locate = review.controls(ui);
                    review.list(ui);
                });
            });
        });
        if back {
            return;
        }
        if locate {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("Choose the folder for this Lightroom root")
                .pick_folder()
            {
                review.locate(self, dir);
                return;
            }
        }
        self.missing_review = Some(review);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_paths_stay_separate_and_remapping_requires_a_new_check() {
        let report = json!({"roots":{"10":"Photos","20":"Photos"},"missingRootIds":[10,20,20],
            "missing":["Photos/Été Day 1/1.CR3","Photos/Été Day 1/1.CR3","Photos/Day 12/2.jpg"],"verified":true});
        let mut review = Review::new(&report, true);
        assert_eq!(review.root, None);
        review.query = "\"été day 1\" .cr3".into();
        review.filter();
        assert_eq!(review.visible, [0, 1]);
        review.root = Some(20);
        review.filter();
        assert_eq!(review.visible, [1]);
        let mut room = Room {
            root: "Moved".into(),
            info: json!({"project":{"catalog":"work.lrcat","noInstalled":true}}),
            ..Default::default()
        };
        review.locate(&mut room, "Drive".into());
        assert!(room.migration.refresh && room.migration.open && room.migration.no_installed);
        assert_eq!(room.migration.destination, "Moved");
        assert_eq!(room.migration.map["20"], "Drive");
        assert_eq!(room.migration.plan["roots"], report["roots"]);
        assert!(room.job.is_none());
        room.migration.plan["plan"] = json!("prior check");
        review.saved = false;
        review.root = Some(10);
        review.locate(&mut room, "Other".into());
        assert!(room.migration.plan["plan"].is_null());
        assert_eq!(room.migration.map["10"], "Other");
        assert_eq!(room.migration.map["20"], "Drive");
        assert!(room.job.is_none());
    }

    #[test]
    fn legacy_paths_are_searchable_without_offering_unverified_drive_ids() {
        let mut review = Review::new(
            &json!({"roots":{"10":"Photos"},"missingRootIds":[10],
            "missing":[r"Z:\Photos\Day 12\2.jpg"]}),
            true,
        );
        assert!(review.root.is_none() && review.counts.is_empty());
        review.query = "day JPG".into();
        review.filter();
        assert_eq!(review.visible, [0]);
        review.query = "nef".into();
        review.filter();
        assert!(review.visible.is_empty());
    }

    #[test]
    fn offline_review_draws_only_visible_rows_and_keeps_shortcuts_local() {
        let report = json!({"missing":(0..100_000).map(|i| format!("Photos/Day 1/{i}.jpg")).collect::<Vec<_>>(),
            "missingRootIds":vec![10;100_000],"roots":{"10":"Photos"},"verified":true});
        for (dark, width) in [(true, 1200.), (false, 600.)] {
            let ctx = Context::default();
            theme::install(&ctx);
            theme::appearance(&ctx, dark);
            let mut room = Room {
                missing_review: Some(Review::new(&report, true)),
                photos: vec![json!({"star":4})],
                ..Default::default()
            };
            let frame = |room: &mut Room, key, modifiers| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 440.),
                        )),
                        events: vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            repeat: false,
                            pressed: true,
                            modifiers,
                        }],
                        ..Default::default()
                    },
                    |ctx| {
                        room.show(ctx, false);
                    },
                )
                .shapes
                .len()
            };
            let shapes = frame(&mut room, Key::Num1, egui::Modifiers::NONE);
            assert!((10..400).contains(&shapes), "{shapes} shapes");
            frame(&mut room, Key::F, egui::Modifiers::COMMAND);
            assert!(ctx.memory(|m| m.has_focus(egui::Id::new("missing-search"))));
            let review = room.missing_review.as_mut().unwrap();
            assert_eq!(review.root, Some(10));
            review.query = "99999.jpg".into();
            review.filter();
            assert_eq!(review.visible, [99999]);
            frame(&mut room, Key::Escape, egui::Modifiers::NONE);
            assert!(room.missing_review.is_none() && room.job.is_none());
            assert_eq!(room.photos[0]["star"], 4);
        }
    }
}
