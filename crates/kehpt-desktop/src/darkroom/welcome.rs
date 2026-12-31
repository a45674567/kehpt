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
        egui::ScrollArea::vertical().show(ui,|ui|{
            let width=ui.available_width().min(740.);
            ui.add_space((ui.available_height()*0.14).clamp(12.,140.));
            ui.horizontal(|ui|{
                ui.add_space(((ui.available_width()-width)/2.-8.).max(0.));
                ui.vertical(|ui|{
                    ui.set_width(width-20.);
                    ui.label(RichText::new("Open your photographs").font(theme::bold(29.)));
                    ui.add_space(4.);
                    ui.label(RichText::new("Continue a Lightroom Classic catalog or start with a folder on this computer.").size(14.).weak());
                    ui.add_space(23.);
                    ui.add_enabled_ui(self.ready(),|ui|{
                        if ui.add_sized([width-26.,48.],egui::Button::new(RichText::new("Continue from Lightroom Classic…").strong().color(Color32::WHITE)).fill(theme::accent_bg(ui))).clicked(){self.choose_catalog()}
                        ui.horizontal(|ui|{
                            let w=(ui.available_width()-ui.spacing().item_spacing.x)/2.;
                            if ui.add_sized([w,39.],egui::Button::new("Open Folder…")).clicked(){self.choose_folder(&ctx)}
                            if ui.add_sized([w,39.],egui::Button::new("Import from Card…")).clicked(){self.tools_page=Some(3)}
                        });
                        let catalogs=self.discovered["catalogs"].as_array().cloned().unwrap_or_default();
                        if !catalogs.is_empty(){
                            section(ui,"Lightroom catalogs");
                            for c in catalogs.iter().filter_map(Value::as_str){
                                if ui.selectable_label(false,c).clicked(){self.migration.begin(c.into())}
                            }
                        }
                        section(ui,"Recent projects");
                        if self.recent.is_empty(){
                            ui.weak("Drop a photo folder or a .lrcat file here.");
                        }
                        for p in self.recent.clone(){
                            ui.separator();
                            ui.horizontal_wrapped(|ui|{
                                if ui.link(base(&p)).clicked(){self.open(&ctx,p.clone())}
                                ui.weak(p);
                            });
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
