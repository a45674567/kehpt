//! Last explicit import check. Never infer an absent edit from a directory
//! listing alone, and keep the report separate from portable photo settings.
use super::*;
use egui::{Frame, ScrollArea};

#[derive(Default)]
pub(super) struct Review {
    pub open: bool,
    root: String,
    scroll_to_selection: bool,
    pictures: pictures::Cache,
    confirm: Option<String>,
    manifest: String,
    backup: String,
    report: Value,
    filter: &'static str,
    visible: Vec<usize>,
    selected: usize,
    // Library path -> issue and first open project version.
    affected: BTreeMap<String, (usize, Option<usize>)>,
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn state(row: &Value) -> &'static str {
    match string(row, "status") {
        "verified" => "Verified",
        "changed" => "Changed",
        "missing" => "Missing",
        _ => "Unreadable",
    }
}

fn kind(row: &Value) -> &'static str {
    match string(row, "kind") {
        "xmp" => "XMP",
        "greycard" => "Greycard",
        _ => "Photo",
    }
}

impl Review {
    fn args(&self, root: &str) -> Vec<String> {
        let mut args = vec![
            "verify-import".into(),
            self.manifest.clone(),
            "--review".into(),
            "--library".into(),
            root.into(),
        ];
        if !self.backup.is_empty() {
            args.extend(["--backup".into(), self.backup.clone()]);
        }
        args
    }

    fn restore_args(&self) -> Option<Vec<String>> {
        let token = self.confirm.as_deref()?;
        let index = *self.visible.get(self.selected)?;
        let row = &self.report["issues"][index];
        if self.backup.is_empty() || token.is_empty() || row["restore_token"] != token {
            return None;
        }
        let mut args = self.args(&self.root);
        args.retain(|s| s != "--review");
        args.extend(["--restore-edit".into(), token.to_owned()]);
        Some(args)
    }

    fn filter(&mut self, filter: &'static str) {
        self.confirm = None;
        self.filter = filter;
        self.selected = 0;
        self.visible = rows(&self.report["issues"])
            .iter()
            .enumerate()
            .filter(|(_, r)| filter.is_empty() || r["status"] == filter)
            .map(|(i, _)| i)
            .collect();
    }

    pub(super) fn receive(&mut self, report: Value, photos: &[Value]) {
        self.pictures = Default::default();
        self.affected.clear();
        self.scroll_to_selection = true;
        for (i, issue) in rows(&report["issues"]).iter().enumerate() {
            if issue["location"] != "library" {
                continue;
            }
            for owner in rows(&issue["photos"]) {
                let index = self
                    .affected
                    .entry(string(owner, "path").to_owned())
                    .or_insert((i, None));
                let previous = &report["issues"][index.0];
                if issue["kind"] == "photo"
                    || (issue["status"] == "missing" && previous["kind"] != "photo")
                {
                    index.0 = i;
                }
            }
        }
        for (i, row) in photos.iter().enumerate() {
            if let Some((_, first)) = self.affected.get_mut(string(row, "path")) {
                first.get_or_insert(i);
            }
        }
        self.report = report;
        self.filter("");
    }

    pub(super) fn badge(&self, path: &str) -> Option<&'static str> {
        let &(i, _) = self.affected.get(path)?;
        let issue = &self.report["issues"][i];
        Some(match (string(issue, "kind"), string(issue, "status")) {
            ("photo", "missing") => "Photo missing",
            ("photo", _) => "Check photo",
            (_, "missing") => "Edit missing",
            (_, "changed") => "Edit changed",
            _ => "Check edit",
        })
    }

    fn choose(&mut self, root: &str) -> bool {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose summary.json for this import")
            .set_directory(PathBuf::from(root).join("kehpt_import_logs"))
            .add_filter("Import summary", &["json"])
            .pick_file()
        else {
            return false;
        };
        *self = Self {
            open: true,
            root: root.to_owned(),
            manifest: path.display().to_string(),
            ..Default::default()
        };
        true
    }
}

impl Room {
    fn run_import_check(&mut self, ctx: &Context) {
        self.import_check.receive(Value::Null, &[]);
        self.start(
            ctx,
            Task::ImportCheck,
            self.import_check.args(&self.root),
            None,
        );
    }

    pub(super) fn import_check_button(&mut self, ui: &mut Ui) {
        if self.import_check.manifest.is_empty() {
            if theme::action(ui, "Check Import Files…", self.ready(), false)
                && self.import_check.choose(&self.root)
            {
                self.run_import_check(ui.ctx());
            }
            return;
        }
        let n = val(&self.import_check.report, "failed");
        let title = if n == 0 {
            "Last Import Check".into()
        } else {
            format!("Review Import  ·  {n}")
        };
        if theme::action(ui, &title, self.ready(), false) {
            let review = &mut self.import_check;
            if let Some((issue, _)) = self
                .photos
                .get(self.active)
                .and_then(|p| review.affected.get(string(p, "path")))
                .copied()
            {
                review.filter("");
                review.selected = issue;
                review.scroll_to_selection = true;
            }
            self.fault.clear();
            review.open = true;
        }
    }

    pub(super) fn import_check_panel(&mut self, ctx: &Context) {
        let ready = self.ready();
        let review = &mut self.import_check;
        let mut back = ready && ctx.input(|i| i.key_pressed(Key::Escape));
        if ready && review.confirm.is_some() {
            let Some(args) = review.restore_args() else {
                review.confirm = None;
                return;
            };
            let issue = &review.report["issues"][review.visible[review.selected]];
            let mut restore = false;
            egui::CentralPanel::default().show(ctx,|ui|{
                ScrollArea::vertical().show(ui,|ui|{
                    ui.add_space(16.);
                    ui.set_max_width(650.);
                    ui.heading("Restore this missing edit?");
                    ui.label("Kehpt will check both folders again, then copy this file from the backup. If an edit already exists at the destination, the restore will stop.");
                    ui.add_space(12.);
                    theme::card(ui).show(ui,|ui|{
                        section(ui,"From backup");
                        ui.label(PathBuf::from(&review.backup).join(string(&issue["copies"][0],"path")).display().to_string());
                        section(ui,"To library");
                        ui.label(PathBuf::from(&review.root).join(string(issue,"path")).display().to_string());
                        section(ui,"Associated photos");
                        for owner in rows(&issue["photos"]){ui.label(string(owner,"path"));}
                    });
                    ui.add_space(12.);
                    ui.label("Check that you did not move or rename this edit. Close other editors before restoring.");
                    ui.horizontal_wrapped(|ui|{
                        back|=theme::action(ui,"Cancel",true,false);
                        restore=theme::action(ui,"Restore and Verify",true,true);
                    });
                });
            });
            if back {
                review.confirm = None;
            } else if restore {
                review.receive(Value::Null, &[]);
                self.start(ctx, Task::ImportCheck, args, None);
            }
            return;
        }
        let mut clear = false;
        let mut run = false;
        let mut show = None;
        let frame = Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("import_check_actions")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    back |= theme::action(ui, "Back", ready, false);
                    ui.heading("Import check");
                    if review.report.is_object() {
                        ui.label(format!(
                            "{} verified    {} to review",
                            val(&review.report, "verified"),
                            val(&review.report, "failed")
                        ));
                    }
                    run = theme::action(ui, "Check again", ready, false);
                    if theme::action(ui, "Another import…", ready, false) {
                        run = review.choose(&self.root);
                    }
                    if review.report["has_backup"] == true || !review.backup.is_empty() {
                        if theme::action(ui, "Choose backup…", ready, false) {
                            if let Some(dir) = rfd::FileDialog::new()
                                .set_title("Current root of the card backup")
                                .pick_folder()
                            {
                                review.backup = dir.display().to_string();
                                run = true;
                            }
                        }
                        if !review.backup.is_empty()
                            && theme::action(ui, "Library only", ready, false)
                        {
                            review.backup.clear();
                            run = true;
                        }
                    }
                    clear = theme::action(ui, "Clear report", ready, false);
                });
                ui.add(egui::Label::new(format!("Library   {}", self.root)).truncate())
                    .on_hover_text(&self.root);
                if !review.backup.is_empty() {
                    ui.add(egui::Label::new(format!("Backup   {}", review.backup)).truncate())
                        .on_hover_text(&review.backup);
                }
                ui.add(egui::Label::new(format!("Report   {}", review.manifest)).truncate())
                    .on_hover_text(&review.manifest);
            });
        let issues = val(&review.report, "failed") > 0;
        let mut scroll = false;
        if ready && issues {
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
                    .min(review.visible.len().saturating_sub(1));
                scroll = true;
            }
            egui::SidePanel::left("import_problems")
                .exact_width((ctx.screen_rect().width() * 0.35).clamp(218., 380.))
                .resizable(false)
                .frame(frame)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (id, label) in [
                            ("", "All"),
                            ("missing", "Missing"),
                            ("changed", "Changed"),
                            ("unreadable", "Unreadable"),
                        ] {
                            if ui.selectable_label(review.filter == id, label).clicked() {
                                review.filter(id);
                                scroll = true;
                            }
                        }
                    });
                    ui.separator();
                    if review.visible.is_empty() {
                        ui.weak("No files match this filter.");
                    }
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    let pitch = 56. + ui.spacing().item_spacing.y;
                    let mut area = ScrollArea::vertical().id_salt("import_rows");
                    if std::mem::take(&mut review.scroll_to_selection) || scroll {
                        area = area.vertical_scroll_offset(
                            (pitch * review.selected as f32 - ui.available_height() * 0.45).max(0.),
                        );
                    }
                    area.show_rows(ui, 56., review.visible.len(), |ui, range| {
                        for pos in range {
                            let row = &review.report["issues"][review.visible[pos]];
                            let disk = if row["location"] == "library" {
                                "Library"
                            } else {
                                "Backup"
                            };
                            let name = string(row, "path");
                            let text = format!(
                                "{}  ·  {}  ·  {}\n{}",
                                disk,
                                kind(row),
                                state(row),
                                base(name)
                            );
                            let button = egui::SelectableLabel::new(pos == review.selected, text);
                            if ui
                                .add_sized([ui.available_width(), 56.], button)
                                .on_hover_text(name)
                                .clicked()
                            {
                                review.selected = pos;
                            }
                        }
                    });
                });
        }
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            if !ready {
                ui.centered_and_justified(|ui| ui.spinner());
                return;
            }
            ScrollArea::vertical().show(ui, |ui| {
                if let Some(path)=review.report["restored_edit"].as_str() {
                    theme::card(ui).show(ui,|ui|{
                        ui.strong("Edit restored and verified");
                        ui.label(path);
                        ui.weak("Reopen the folder to refresh imported metadata. Your Kehpt versions are unchanged.");
                    });
                    ui.add_space(10.);
                }
                if !self.fault.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                    ui.label("Choose a completed import summary and check the current folders.");
                } else if !review.report.is_object() {
                    ui.label("Check again to read the import report.");
                } else if !issues {
                    ui.heading("All checked files match the import");
                    if review.report["has_backup"] == true && review.backup.is_empty() {
                        ui.label("Choose the backup folder to verify the second copy too.");
                    }
                } else if let Some(&index) = review.visible.get(review.selected) {
                    show = details(ui, review, index);
                }
            });
        });
        if clear {
            self.import_check = Review::default();
            self.fault.clear();
        } else if run {
            self.run_import_check(ctx);
        } else if back || show.is_some() {
            self.import_check.open = false;
            self.fault.clear();
            if let Some(i) = show {
                self.source = Source::All;
                self.filters = Filters::default();
                self.query.clear();
                self.select_module(Module::Library);
                self.filter();
                self.select(i);
            }
        }
    }
}

fn details(ui: &mut Ui, review: &mut Review, index: usize) -> Option<usize> {
    let issue = &review.report["issues"][index];
    let library = issue["location"] == "library";
    let mut show = None;
    ui.heading(format!("{}   ·   {}", state(issue), kind(issue)));
    ui.label(string(issue, "path"));
    ui.add_space(6.);
    if val(&review.report, "library_verified") == 0 {
        ui.colored_label(ui.visuals().warn_fg_color,"No library files matched. Check that the open folder is the import destination, including its date folders.");
    }
    ui.label(match string(issue,"status"){
        "changed"=>"The file differs from the imported copy. This may be a newer edit. Compare both versions before replacing anything.",
        "missing"=>"The file is absent at its recorded path. Check for a move or rename first.",
        _=>"Check permissions and drive connections. Kehpt skips links and unsafe paths.",
    });
    section(
        ui,
        if library {
            "Library photos"
        } else {
            "Backup photos"
        },
    );
    if rows(&issue["photos"]).is_empty() {
        ui.weak("No recorded photo matches this name.");
    }
    for owner in rows(&issue["photos"]) {
        let path = string(owner, "path");
        theme::card(ui).show(ui, |ui| {
            let index = review
                .affected
                .get(path)
                .and_then(|(_, index)| *index)
                .filter(|_| library && owner["status"] == "verified");
            ui.horizontal(|ui| {
                if let Some(i) = index.filter(|_| ui.available_width() > 325.) {
                    review.pictures.thumbnail(ui, &review.root, i, path);
                }
                ui.vertical(|ui| {
                    ui.label(path);
                    ui.strong(state(owner));
                    if let Some(i) = index {
                        if ui.button("Show in Library").clicked() {
                            show = Some(i);
                        }
                    }
                });
            });
        });
    }
    section(
        ui,
        if library {
            "Backup copy"
        } else {
            "Library copy"
        },
    );
    if rows(&issue["copies"]).is_empty() {
        ui.weak(
            if library && review.backup.is_empty() && review.report["has_backup"] == true {
                "Choose backup to check the second copy."
            } else {
                "No corresponding copy was recorded."
            },
        );
    }
    for copy in rows(&issue["copies"]) {
        theme::card(ui).show(ui, |ui| {
            ui.strong(state(copy));
            let path = string(copy, "path");
            ui.label(path);
            if ui.button("Copy file path").clicked() {
                let root = if library {
                    &review.backup
                } else {
                    &review.root
                };
                ui.ctx()
                    .copy_text(PathBuf::from(root).join(path).display().to_string());
            }
        });
    }
    ui.add_space(10.);
    if let Some(token) = issue["restore_token"].as_str() {
        if theme::action(ui, "Restore missing edit…", true, true) {
            review.confirm = Some(token.to_owned());
        }
        ui.weak("Review the backup and destination before restoring.");
    } else {
        ui.weak("Read-only check. Run it again after moving or editing files.");
    }
    show
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Value {
        json!({"verified":8,"failed":3,"has_backup":true,"issues":[
            {"location":"library","path":"roll/A.xmp","status":"missing","kind":"xmp","photos":[
                {"path":"roll/A.NEF","status":"verified"},{"path":"roll/A.JPG","status":"changed"}],
                "copies":[{"path":"card/IMG.xmp","status":"verified"}]},
            {"location":"library","path":"roll/A.JPG","status":"changed","kind":"photo","photos":[{"path":"roll/A.JPG","status":"changed"}]},
            {"location":"backup","path":"other/A.xmp","status":"missing","kind":"xmp","photos":[{"path":"other/A.NEF","status":"verified"}]}
        ]})
    }

    #[test]
    fn badges_use_the_full_library_path_and_clear_with_the_report() {
        let mut review = Review::default();
        review.receive(
            report(),
            &[json!({"path":"roll/A.NEF"}), json!({"path":"roll/A.NEF"})],
        );
        assert_eq!(review.badge("roll/A.NEF"), Some("Edit missing"));
        assert_eq!(review.badge("roll/A.JPG"), Some("Check photo"));
        assert_eq!(review.badge("other/A.NEF"), None);
        assert_eq!(review.affected["roll/A.NEF"].1, Some(0));
        review.filter("missing");
        assert_eq!(review.visible, vec![0, 2]);
        review.receive(json!({"failed":0,"issues":[]}), &[]);
        assert_eq!(review.badge("roll/A.NEF"), None);
        assert!(review.visible.is_empty());
    }

    #[test]
    fn restore_requires_the_confirmed_issue_and_escape_keeps_the_report() {
        let mut room = Room::default();
        let check = &mut room.import_check;
        check.open = true;
        check.root = "/current".into();
        check.backup = "/second".into();
        check.manifest = "/logs/summary.json".into();
        let mut result = report();
        result["issues"][0]["restore_token"] = json!("approved");
        check.receive(result, &[]);
        assert!(check.restore_args().is_none());
        check.confirm = Some("approved".into());
        assert_eq!(
            check.restore_args().unwrap(),
            [
                "verify-import",
                "/logs/summary.json",
                "--library",
                "/current",
                "--backup",
                "/second",
                "--restore-edit",
                "approved"
            ]
        );
        check.selected = 1;
        assert!(check.restore_args().is_none());
        check.selected = 0;
        let ctx = Context::default();
        theme::install(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(520., 500.),
            )),
            events: vec![egui::Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| room.import_check_panel(ctx));
        assert!(room.import_check.open && room.import_check.confirm.is_none());
        assert_eq!(room.import_check.visible.len(), 3);
        assert!(room.job.is_none());
        room.import_check.confirm = Some("approved".into());
        room.import_check.filter("missing");
        assert!(room.import_check.confirm.is_none());
        room.import_check
            .receive(json!({"issues":[],"restored_edit":"roll/A.xmp"}), &[]);
        assert!(room.import_check.affected.is_empty());
    }

    #[test]
    fn compact_review_supports_keyboard_navigation_and_back() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room::default();
        let check = &mut room.import_check;
        check.open = true;
        check.manifest = "/moved/import logs/summary.json".into();
        check.receive(report(), &[]);
        assert_eq!(
            check.args("/current"),
            vec![
                "verify-import",
                "/moved/import logs/summary.json",
                "--review",
                "--library",
                "/current"
            ]
        );
        check.backup = "/backup".into();
        assert!(check
            .args("/current")
            .ends_with(&["--backup".into(), "/backup".into()]));
        for key in [None, Some(Key::ArrowDown), Some(Key::Escape)] {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(740., 500.),
                )),
                ..Default::default()
            };
            if let Some(key) = key {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
            let output = ctx.run(input, |ctx| room.import_check_panel(ctx));
            assert!(!output.shapes.is_empty());
        }
        assert_eq!(room.import_check.selected, 1);
        assert!(!room.import_check.open);
    }
}
