mod locate_catalog;
mod refresh;
use super::*;
impl Migration {
    pub(super) fn begin(&mut self, path: PathBuf) {
        *self = Self {
            open: true,
            path: path.display().to_string(),
            ..Default::default()
        };
    }
    pub(super) fn existing(project: &Value, destination: &str, resume: bool) -> Self {
        Self {
            open: true,
            resume,
            refresh: !resume,
            reference: project["storage"] == "referenced",
            path: string(project, "catalog").to_owned(),
            destination: destination.to_owned(),
            no_installed: project["noInstalled"] == true,
            // Paths come from a portable project. Do not scan a saved path
            // until the photographer explicitly selects it on this computer.
            preset_folders: project["customPresetFolders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|path| std::path::Path::new(path).is_absolute() && !path.contains('\0'))
                .map(|path| (path.to_owned(), false))
                .collect(),
            ..Default::default()
        }
    }

    pub(super) fn interrupted(&mut self, saved: bool) {
        self.plan["plan"] = Value::Null;
        if saved {
            self.refresh = false;
            self.resume = true;
        }
    }

    fn args(&self, write: bool) -> Vec<String> {
        let mut args = vec![
            "migrate".into(),
            self.path.clone(),
            self.destination.clone(),
        ];
        for (id, folder) in &self.map {
            args.extend(["--root".into(), format!("{id}={folder}")])
        }
        for (folder, selected) in &self.preset_folders {
            if *selected {
                args.extend(["--presets".into(), folder.clone()])
            }
        }
        if self.no_installed {
            args.push("--no-installed".into())
        }
        if self.reference {
            args.push("--reference".into());
        }
        if self.resume {
            args.push("--resume".into())
        }
        if self.refresh {
            args.push("--refresh".into())
        }
        if write {
            args.extend([
                "--write".into(),
                "--expect".into(),
                string(&self.plan, "plan").into(),
            ]);
        }
        args
    }
}
impl Room {
    pub(super) fn copy_incomplete(&self) -> bool {
        self.info["project"]["complete"] == false && self.info["project"]["catalog"].is_string()
    }
    pub(super) fn resume_button(&mut self, ui: &mut Ui) {
        if theme::action(ui, "Resume migration…", self.ready(), true) {
            self.migration = Migration::existing(&self.info["project"], &self.root, true);
        }
    }
    pub(super) fn choose_folder(&mut self, ctx: &Context) {
        if let Some(p) = rfd::FileDialog::new()
            .set_title("Open photo folder")
            .pick_folder()
        {
            self.open(ctx, p.display().to_string());
        }
    }
    pub(super) fn choose_catalog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Lightroom Classic", &["lrcat"])
            .pick_file()
        {
            self.migration.begin(path);
        }
    }
    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let width = ui.available_width().min(660.);
            ui.add_space((ui.available_height() * 0.19).clamp(12., 160.));
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - width) / 2. - 8.).max(0.));
                ui.vertical(|ui| {
                    ui.set_width(width - 20.);
                    ui.spacing_mut().item_spacing.y = 8.;
                    ui.label(RichText::new("Open photographs").font(theme::bold(23.)));
                    ui.label(
                        RichText::new("Drop a photo folder or Lightroom Classic catalog here.")
                            .color(theme::sub(ui)),
                    );
                    ui.add_space(16.);
                    ui.add_enabled_ui(self.ready(), |ui| {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
                            for (icon, title, tip) in [
                                (icons::Icon::Folder, "Open folder", "Open an existing shoot"),
                                (
                                    icons::Icon::Versions,
                                    "From Lightroom",
                                    "Copy a Lightroom Classic catalog and presets",
                                ),
                                (
                                    icons::Icon::Filmstrip,
                                    "Import from card",
                                    "Copy and verify photographs from a card",
                                ),
                            ] {
                                let (rect, r) = ui
                                    .allocate_exact_size(egui::vec2(w, 92.), egui::Sense::click());
                                r.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        ui.is_enabled(),
                                        title,
                                    )
                                });
                                let v = ui.style().interact(&r);
                                ui.painter().rect(
                                    rect,
                                    6.,
                                    v.weak_bg_fill,
                                    v.bg_stroke,
                                    egui::StrokeKind::Inside,
                                );
                                icons::paint(
                                    ui.painter(),
                                    egui::Rect::from_center_size(
                                        rect.center() - egui::vec2(0., 12.),
                                        egui::vec2(27., 27.),
                                    ),
                                    icon,
                                    theme::paper(ui),
                                );
                                ui.painter().text(
                                    rect.center() + egui::vec2(0., 15.),
                                    egui::Align2::CENTER_CENTER,
                                    title,
                                    theme::bold(13.),
                                    theme::paper(ui),
                                );
                                if r.on_hover_text(tip).clicked() {
                                    match icon {
                                        icons::Icon::Folder => self.choose_folder(&ctx),
                                        icons::Icon::Versions => self.choose_catalog(),
                                        _ => self.tools_page = Some(3),
                                    }
                                }
                            }
                        });
                        if ui.button("Restore Archive…").clicked() {
                            self.choose_archive(&ctx, true);
                        }
                        let catalogs = self.discovered["catalogs"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        for (title, paths, catalog) in [
                            ("Recent projects", self.recent.clone(), false),
                            (
                                "Lightroom catalogs",
                                catalogs
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .map(str::to_owned)
                                    .collect(),
                                true,
                            ),
                        ] {
                            if paths.is_empty() {
                                continue;
                            }
                            ui.add_space(17.);
                            section(ui, title);
                            for path in paths {
                                let (r, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 48.),
                                    egui::Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        ui.is_enabled(),
                                        &path,
                                    )
                                });
                                if response.hovered() || response.has_focus() {
                                    ui.painter().rect_filled(
                                        r,
                                        4.,
                                        ui.visuals().widgets.active.bg_fill,
                                    );
                                }
                                let p = ui.painter().with_clip_rect(r.shrink(4.));
                                icons::paint(
                                    &p,
                                    egui::Rect::from_center_size(
                                        r.left_center() + egui::vec2(17., 0.),
                                        egui::vec2(22., 22.),
                                    ),
                                    icons::Icon::Folder,
                                    theme::sub(ui),
                                );
                                for (y, label, font, color) in [
                                    (6., base(&path), theme::bold(13.), theme::paper(ui)),
                                    (
                                        25.,
                                        path.as_str(),
                                        egui::FontId::proportional(12.),
                                        theme::sub(ui),
                                    ),
                                ] {
                                    p.text(
                                        r.min + egui::vec2(40., y),
                                        egui::Align2::LEFT_TOP,
                                        label,
                                        font,
                                        color,
                                    );
                                }
                                if response.on_hover_text(&path).clicked() {
                                    if catalog {
                                        self.migration.begin(path.into());
                                    } else {
                                        self.open(&ctx, path);
                                    }
                                }
                            }
                        }
                    });
                });
            });
        });
    }
    pub(super) fn migration(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let ready = self.ready();
        let mut action = None;
        egui::ScrollArea::vertical().show(ui,|ui|{
            let width=ui.available_width().min(820.);
            ui.add_space(14.);
            ui.horizontal(|ui|{
                ui.add_space(((ui.available_width()-width)/2.-8.).max(0.));
                ui.vertical(|ui|{
                    ui.set_width(width-18.);
                    ui.spacing_mut().item_spacing.y=4.;
                    ui.spacing_mut().button_padding=egui::vec2(10.,5.);
                    if self.migration.catalog_review.is_object() {
                        ui.add_enabled_ui(ready, |ui| {
                            action = self.migration.confirm_catalog(ui);
                        });
                        return;
                    }
                    ui.horizontal(|ui|{
                        if ui.add_enabled(ready,egui::Button::new("Back")).clicked(){self.migration=Default::default();}
                        ui.heading(if self.migration.refresh {
                            "Refresh from Lightroom"
                        } else if self.migration.resume {
                            "Resume Lightroom migration"
                        } else {
                            "Continue from Lightroom Classic"
                        });
                    });
                    ui.add_space(8.);
                    ui.label("Close Lightroom first. Your original catalog and photos stay where they are.");
                    ui.add_space(6.);
                    ui.separator();
                    ui.add_enabled_ui(ready,|ui|{
                        let can_locate = self.migration.can_locate(&self.root, &self.info["project"]);
                        action=self.migration.configure(ui, can_locate).or_else(||self.migration.report(ui, &mut self.preset_review, &mut self.missing_review));
                    });
                });
            });
        });
        if let Some((job, args)) = action {
            self.start(&ctx, job, args, None)
        }
    }
}
impl Migration {
    fn configure(&mut self, ui: &mut Ui, can_locate: bool) -> Option<(Task, Vec<String>)> {
        let before = self.args(false);
        section(ui, "Catalog");
        ui.label(&self.path);
        if can_locate {
            if let Some(action) = self.locate_catalog(ui) {
                return Some(action);
            }
        }
        if !self.refresh {
            section(ui, "Original photos");
            ui.radio_value(
                &mut self.reference,
                false,
                "Copy and verify in the new project",
            );
            ui.radio_value(
                &mut self.reference,
                true,
                "Keep originals on their current drives",
            );
            if self.reference {
                ui.label("Kehpt stores edits in the project. Connect the source drives to view or export photos.");
                ui.strong("Back up the originals separately.");
            } else {
                ui.weak("The project includes a verified copy of each available original and its companion files.");
            }
            ui.add_space(6.);
            if ui
                .checkbox(&mut self.resume, "Resume an interrupted migration")
                .changed()
                && !self.resume
            {
                self.destination.clear()
            }
            section(ui, "Destination");
            ui.horizontal(|ui| {
                if ui
                    .button(if self.resume {
                        "Choose existing project…"
                    } else {
                        "Choose new folder name…"
                    })
                    .clicked()
                {
                    let dialog = rfd::FileDialog::new();
                    let result = if self.resume {
                        dialog.pick_folder()
                    } else {
                        dialog.set_file_name("Kehpt Library").save_file()
                    };
                    if let Some(dir) = result {
                        self.destination = dir.display().to_string();
                    }
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.destination)
                        .hint_text(if self.resume {
                            "Folder containing the interrupted migration"
                        } else {
                            "Full path to a new project"
                        })
                        .desired_width(f32::INFINITY),
                );
            });
        } else {
            ui.label(format!("Update  ·  {}", self.destination));
        }
        if self.resume {
            ui.label("Choose Check migration to review remaining changes. Use the same storage choice and presets. If a drive moved, choose Locate beside its old path.");
        }
        section(ui, "Presets");
        let mut installed = !self.no_installed;
        ui.checkbox(
            &mut installed,
            "Include installed Lightroom and Camera Raw presets",
        );
        self.no_installed = !installed;
        if !self.preset_folders.is_empty() {
            ui.label(
                "Choose which extra folders to check. If a drive moved, add its new location.",
            );
            for (folder, selected) in &mut self.preset_folders {
                ui.checkbox(selected, folder.as_str());
            }
        }
        if ui.button("Add preset folder…").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                self.preset_folders.insert(dir.display().to_string(), true);
            }
        }
        if let Some(roots) = self.plan["roots"].as_object() {
            section(ui, "Photo locations");
            for (id, path) in roots {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Locate…").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.map.insert(id.clone(), dir.display().to_string());
                        }
                    }
                    ui.label(format!(
                        "Root {id}   {}",
                        self.map
                            .get(id)
                            .map(String::as_str)
                            .or(path.as_str())
                            .unwrap_or_default()
                    ));
                });
            }
        }
        if self.args(false) != before {
            self.plan["plan"] = Value::Null;
        }
        ui.add_space(10.);
        ui.weak("Checking reads each original. Large projects and external drives can take time.");
        if theme::action(
            ui,
            "Check migration",
            !self.destination.is_empty(),
            !self.plan["plan"].is_string(),
        ) {
            return Some((Task::Plan, self.args(false)));
        }
        None
    }
    fn can_copy(&self) -> bool {
        self.plan["plan"].is_string()
            && (self.plan["storage"] == "referenced") == self.reference
            && val(&self.plan, "files") > 0
            && self.plan["resumeIssues"]
                .as_array()
                .is_some_and(Vec::is_empty)
    }
    fn report(
        &self,
        ui: &mut Ui,
        review: &mut Option<preset_review::Review>,
        missing: &mut Option<missing::Review>,
    ) -> Option<(Task, Vec<String>)> {
        let p = &self.plan;
        if p["plan"].is_string() {
            ui.separator();
            let size = refresh::size(val(p, "bytes"));
            if self.reference {
                let linked = refresh::size(val(p, "referencedBytes"));
                ui.heading(format!(
                    "{} linked originals   ·   {} virtual copies",
                    p["files"], p["virtualCopies"]
                ));
                ui.label(format!("{linked} stays on the source drives. The catalog, presets and index need {size}, plus space for edits and previews."));
                ui.strong("Check the photo locations above before authorising access.");
            } else {
                ui.heading(format!(
                    "{} originals   ·   {} virtual copies   ·   {size}",
                    p["files"], p["virtualCopies"]
                ));
            }
            ui.label(format!("{} collections    {} stacks    {} rated    {} presets and profiles    {} companion files",p["collections"],p["stacks"],p["rated"],p["presets"],p["companions"]));
            preset_review::button(ui, &p["presetReview"], review);
            if self.resume || self.refresh {
                let status = if self.reference {
                    "photos already linked"
                } else {
                    "originals already verified in this project"
                };
                ui.label(format!(
                    "{} of {} {status}",
                    val(p, "alreadyVerified"),
                    val(p, "files")
                ));
            }
            if (self.refresh || self.resume) && p["changes"].is_object() {
                refresh::show(ui, &p["changes"]);
            }
            if let Some(issues) = p["resumeIssues"].as_array().filter(|list| !list.is_empty()) {
                ui.add_space(8.);
                ui.strong("Resolve these changes before continuing");
                for issue in issues.iter().filter_map(Value::as_str) {
                    ui.label(issue);
                }
            }
            if let Some(paths) = p["missing"].as_array().filter(|v| !v.is_empty()) {
                if ui
                    .button(format!("Review missing originals…   ·   {}", paths.len()))
                    .clicked()
                {
                    *missing = Some(missing::Review::new(p, false));
                }
            }
            for (key, title) in [
                ("unsupported", "Unsupported files"),
                ("review", "Edits to review"),
                ("presetFolders", "Preset folders"),
            ] {
                if let Some(list) = p[key].as_array().filter(|v| !v.is_empty()) {
                    ui.collapsing(format!("{title}   ·   {}", list.len()), |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(key)
                            .max_height(145.)
                            .show_rows(ui, 20., list.len(), |ui, range| {
                                for i in range {
                                    let item = &list[i];
                                    let message = if key == "review" {
                                        review_line(item)
                                    } else {
                                        item.as_str().unwrap_or_default().to_owned()
                                    };
                                    ui.add(egui::Label::new(&message).truncate())
                                        .on_hover_text(&message);
                                }
                            });
                    });
                }
            }
            ui.weak("Lightroom rendering can differ. Missing files will be listed for reconnection. A private catalog copy is kept with this project.");
            ui.add_space(8.);
            if !self.can_copy() {
                return None;
            }
            if theme::action(
                ui,
                if self.refresh && self.reference {
                    "Approve locations and refresh"
                } else if self.refresh {
                    "Refresh project"
                } else if self.reference && self.resume {
                    "Resume linking originals"
                } else if self.reference {
                    "Link originals and create project"
                } else if self.resume {
                    "Resume verified copy"
                } else {
                    "Copy and verify"
                },
                true,
                true,
            ) {
                return Some((Task::Copy, self.args(true)));
            }
        }
        None
    }
}

fn review_line(item: &Value) -> String {
    let mut line = ["photo", "version", "status"]
        .map(|k| string(item, k))
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let skipped = library::skipped_settings(item);
    if !skipped.is_empty() {
        line.push_str(" · Skipped ");
        line.push_str(&skipped);
    }
    line
}

#[test]
fn import_preview_distinguishes_versions_and_hides_empty_diagnostics() {
    assert_eq!(
        review_line(
            &json!({"photo":"a.jpg","version":"Original","status":"Approximated","skipped":[]})
        ),
        "a.jpg · Original · Approximated"
    );
    assert_eq!(
        review_line(
            &json!({"photo":"a.jpg","version":"Film","status":"Partially converted","skipped":["Texture","Clarity"]})
        ),
        "a.jpg · Film · Partially converted · Skipped Texture, Clarity"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_from_the_offline_notice_keeps_preset_preferences_and_requires_review() {
        let migration = Migration::existing(
            &json!({"catalog":"old.lrcat","noInstalled":true}),
            "Trip",
            false,
        );
        assert!(migration.open && !migration.can_copy());
        assert_eq!(
            migration.args(false),
            [
                "migrate",
                "old.lrcat",
                "Trip",
                "--no-installed",
                "--refresh"
            ]
        );
    }

    #[test]
    fn custom_sources_need_explicit_selection_each_time() {
        let base = std::env::current_dir().unwrap();
        let a = base.join("Custom Presets").display().to_string();
        let b = base.join("Profiles").display().to_string();
        let project =
            json!({"catalog":"old.lrcat","customPresetFolders":[a,b,a,"relative","--write",5]});
        for resume in [true, false] {
            let mut migration = Migration::existing(&project, "Trip", resume);
            assert_eq!(migration.preset_folders.len(), 2);
            assert!(!migration.args(false).contains(&"--presets".to_owned()));
            migration.preset_folders.insert(a.clone(), true);
            migration.preset_folders.insert(b.clone(), true);
            let args = migration.args(false);
            assert_eq!(&args[3..7], &["--presets", &a, "--presets", &b]);
            migration.preset_folders.insert(a.clone(), false);
            assert!(!migration.args(true).contains(&a));
            assert!(migration.args(true).contains(&b));
        }
    }

    #[test]
    fn interruption_preserves_choices_and_only_resumes_a_published_copy() {
        for refresh in [false, true] {
            let mut migration = Migration {
                open: true,
                refresh,
                path: "Shoot.lrcat".into(),
                destination: "Project".into(),
                ..Default::default()
            };
            migration.map.insert("10".into(), "Drive".into());
            migration.preset_folders.insert("Looks".into(), true);
            let args = migration.args(false);
            migration.plan = json!({"plan":"old","files":2,"resumeIssues":[]});
            migration.interrupted(false);
            assert!(!migration.can_copy());
            assert_eq!(migration.args(false), args);
            migration.plan["plan"] = json!("checked");
            migration.interrupted(true);
            assert!(migration.resume && !migration.refresh && !migration.can_copy());
            assert_eq!(
                migration.args(false),
                [
                    "migrate",
                    "Shoot.lrcat",
                    "Project",
                    "--root",
                    "10=Drive",
                    "--presets",
                    "Looks",
                    "--resume"
                ]
            );
        }
    }

    #[test]
    fn references_require_matching_review_and_survive_refresh_or_pause() {
        let mut migration = Migration::default();
        migration.begin("Test.lrcat".into());
        assert!(!migration.args(false).iter().any(|arg| arg == "--reference"));
        migration.plan = json!({"plan":"p","storage":"copy","files":1,"resumeIssues":[]});
        assert!(migration.can_copy());
        migration.reference = true;
        assert!(!migration.can_copy());
        migration.plan["storage"] = json!("referenced");
        assert!(migration.can_copy());
        migration.interrupted(true);
        assert!(!migration.can_copy());
        for resume in [false, true] {
            let existing = Migration::existing(
                &json!({"catalog":"Test.lrcat", "storage":"referenced"}),
                "Trip",
                resume,
            );
            for write in [false, true] {
                let args = existing.args(write);
                assert!(args.iter().any(|a| a == "--reference"));
                assert!(args
                    .iter()
                    .any(|a| a == if resume { "--resume" } else { "--refresh" }));
            }
        }
    }

    #[test]
    fn resume_requires_a_new_unblocked_preview_for_the_same_project() {
        let mut migration = Migration::existing(
            &json!({"catalog":"old.lrcat","noInstalled":true}),
            "Trip",
            true,
        );
        assert!(!migration.can_copy());
        migration.plan = json!({"plan":"proof","files":2,"resumeIssues":["missing photo"]});
        assert!(!migration.can_copy());
        migration.plan["resumeIssues"] = json!([]);
        assert!(migration.can_copy());
        assert_eq!(
            migration.args(true),
            [
                "migrate",
                "old.lrcat",
                "Trip",
                "--no-installed",
                "--resume",
                "--write",
                "--expect",
                "proof"
            ]
        );
        migration.plan["files"] = json!(0);
        assert!(!migration.can_copy());
    }
}
