use super::*;
impl Migration {
    pub(super) fn begin(&mut self, path: PathBuf) {
        *self = Self {
            open: true,
            path: path.display().to_string(),
            ..Default::default()
        };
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
        if !self.folder.is_empty() {
            args.extend(["--presets".into(), self.folder.clone()])
        }
        if self.no_installed {
            args.push("--no-installed".into())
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
                    ui.horizontal(|ui|{
                        if ui.add_enabled(ready,egui::Button::new("Back")).clicked(){self.migration=Default::default();}
                        ui.heading(if self.migration.refresh{"Refresh from Lightroom"}else{"Continue from Lightroom Classic"});
                    });
                    ui.add_space(8.);
                    ui.label("Close Lightroom first. Your original catalog and photos stay where they are.");
                    ui.add_space(6.);
                    ui.separator();
                    ui.add_enabled_ui(ready,|ui|{
                        action=self.migration.configure(ui).or_else(||self.migration.report(ui));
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
    fn configure(&mut self, ui: &mut Ui) -> Option<(Task, Vec<String>)> {
        let before = self.args(false);
        section(ui, "Catalog");
        ui.label(&self.path);
        if !self.refresh {
            if ui
                .checkbox(&mut self.resume, "Resume an interrupted migration")
                .changed()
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
                        .hint_text("Full path to a new project")
                        .desired_width(f32::INFINITY),
                );
            });
        } else {
            ui.label(format!("Update  ·  {}", self.destination));
        }
        section(ui, "Presets");
        let mut installed = !self.no_installed;
        ui.checkbox(
            &mut installed,
            "Include installed Lightroom and Camera Raw presets",
        );
        self.no_installed = !installed;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Add preset folder…").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.folder = dir.display().to_string();
                }
            }
            if !self.folder.is_empty() {
                ui.label(&self.folder);
                if ui.button("Clear").clicked() {
                    self.folder.clear();
                }
            }
        });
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
    fn report(&self, ui: &mut Ui) -> Option<(Task, Vec<String>)> {
        let p = &self.plan;
        if p["plan"].is_string() {
            ui.separator();
            let bytes = val(p, "bytes") as f64;
            let size = if bytes < 1e6 {
                format!("{:.1} KB", bytes / 1e3)
            } else if bytes < 1e9 {
                format!("{:.1} MB", bytes / 1e6)
            } else {
                format!("{:.2} GB", bytes / 1e9)
            };
            ui.heading(format!(
                "{} originals   ·   {} virtual copies   ·   {size}",
                p["files"], p["virtualCopies"]
            ));
            ui.label(format!("{} collections    {} stacks    {} rated    {} presets and profiles    {} companion files",p["collections"],p["stacks"],p["rated"],p["presets"],p["companions"]));
            for (key, title) in [
                ("missing", "Missing originals"),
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
                                        format!(
                                            "{} · {} · {}",
                                            string(item, "photo"),
                                            string(item, "status"),
                                            item["skipped"]
                                        )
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
            if theme::action(
                ui,
                if self.refresh {
                    "Refresh project"
                } else if self.resume {
                    "Resume verified copy"
                } else {
                    "Copy and verify"
                },
                val(p, "files") > 0,
                true,
            ) {
                return Some((Task::Copy, self.args(true)));
            }
        }
        None
    }
}
