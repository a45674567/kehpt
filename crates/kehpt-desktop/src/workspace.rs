use super::*;
use canvas::count;
use egui::{vec2, Align, Frame, Layout, Rect, ScrollArea, UiBuilder};
use selection::Scope;
use theme::{basename, bold, card};

impl Workspace {
    const IMPORT_NAMES: [(&str, &str, &str); 4] = [
        ("Original", "", "DSC_0421.NEF"),
        ("Date + original", "{date}_{name}", "20260418_DSC_0421.NEF"),
        ("Date + sequence", "{date}_{seq}", "20260418_0001.NEF"),
        (
            "Date + time + sequence",
            "{date}_{time}_{seq}",
            "20260418_143012_0001.NEF",
        ),
    ];

    fn cull(&mut self, ui: &mut Ui) {
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                label(ui, "Genre");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("genre")
                        .width(156.)
                        .height(340.)
                        .selected_text(format!(
                            "{}{}",
                            self.genre[..1].to_ascii_uppercase(),
                            &self.genre[1..]
                        ))
                        .show_ui(ui, |ui| {
                            for genre in [
                                "General",
                                "Wedding",
                                "Portrait",
                                "Event",
                                "Sport",
                                "Landscape",
                                "Documentary",
                            ] {
                                ui.selectable_value(
                                    &mut self.genre,
                                    genre.to_ascii_lowercase(),
                                    genre,
                                );
                            }
                        });
                });
            });
            note(
                ui,
                match self.genre.as_str() {
                    "wedding" => "Gives extra weight to open eyes and sharpness.",
                    "portrait" => "Prioritises sharp faces and open eyes.",
                    "event" => "Balances exposure and sharpness with open eyes and expression.",
                    "sport" => "Prioritises sharpness to catch fast action.",
                    "landscape" => "Ranks detail and exposure without scoring faces.",
                    "documentary" => "Gives more weight to expression and open eyes.",
                    _ => "Balances sharpness, exposure, open eyes and expression.",
                },
            );
        });
        card(ui).show(ui, |ui| {
            label(ui, "Photos to Keep");
            ui.horizontal(|ui| {
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, bold(19.));
                ui.add(
                    egui::DragValue::new(&mut self.percent)
                        .range(1..=100)
                        .suffix("%"),
                );
                if let Some(mut total) = self.strip.files {
                    if self.pair_raw_jpeg {
                        total = total.saturating_sub(self.strip.pairs);
                    }
                    let target = (total * self.percent as usize / 100).max(1).min(total);
                    note(
                        ui,
                        format!(
                            "≈ {} of {}",
                            count(target),
                            canvas::quantity(total, "frame")
                        ),
                    );
                } else {
                    note(ui, "Choose a shoot to estimate the shortlist.");
                }
            });
            ui.spacing_mut().slider_width = ui.available_width();
            ui.spacing_mut().slider_rail_height = 6.;
            ui.add(
                egui::Slider::new(&mut self.percent, 1..=100)
                    .show_value(false)
                    .handle_shape(egui::style::HandleShape::Circle),
            );
            ui.horizontal(|ui| {
                note(ui, "1%");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| note(ui, "100%"));
            });
        });
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::theme::check(ui, &mut self.pair_raw_jpeg, "Pair RAW + JPEG")
            .on_hover_text(
            "Review the RAW once and copy both originals together. Keep this on when re-culling.",
        );
            ui.separator();
            ui.collapsing("Burst Options", |ui| {
                crate::theme::check(
                    ui,
                    &mut self.protect_variations,
                    "Separate creative variations",
                )
                .on_hover_text(
                    "Give strong changes in colour, brightness or framing their own candidate.",
                );
                crate::theme::check(
                    ui,
                    &mut self.protect_brackets,
                    "Keep exposure brackets together",
                )
                .on_hover_text("Keep full sets even above your target, respecting manual rejects.");
            });
        });
        note(ui, "Your manual ratings and flags always take priority.");
        if primary(ui, "Cull Shoot", self.strip.files.is_some_and(|n| n > 0)) {
            let shoot = self.shoot.clone();
            let percent = self.percent.to_string();
            let genre = self.genre.clone();
            let mut args = vec![
                "cull",
                &shoot,
                "--target",
                &percent,
                "--genre",
                &genre,
                "--no-export",
            ];
            if self.pair_raw_jpeg {
                args.push("--pair-raw-jpeg");
            }
            if self.protect_brackets {
                args.push("--protect-brackets");
            }
            if self.protect_variations {
                args.push("--protect-variations");
            }
            self.launch(&args, false);
        }
    }

    fn review(&mut self, ui: &mut Ui) {
        let shoot = self.shoot.clone();
        if self.studio.open {
            if let Some(args) = self.studio.controls(ui, &shoot, &mut self.search.tools) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
            return;
        }
        if action(ui, "Open Studio", true, false) {
            self.studio.open = true;
        }
        ui.add_space(6.);
        let has = !shoot.is_empty() && self.strip.kept.is_some();
        card(ui).show(ui,|ui|{
            ui.set_width(ui.available_width());
            if let Some(n)=self.strip.kept{
                ui.label(RichText::new(canvas::quantity(n,"keeper")).font(bold(18.)));
                note(ui,"Review decisions in the contact sheet. Open a frame to compare or develop it.");
            }else{
                label(ui,"Start with a shortlist");
                note(ui,"Choose a shoot and run Cull to group similar frames. Then review the picks here.");
                if ui.button("Go to Cull").clicked(){self.page=0;}
            }
            if has{
                let editor=self.editor.clone();let copies=self.editor_copies.clone();
                let ready=editor.is_empty()||self.open_original||!copies.is_empty();
                if primary(ui,"Open Contact Sheet",ready){
                    let mut args=vec!["review",&shoot];
                    if !editor.is_empty(){args.extend(["--editor",&editor]);if !self.open_original{args.extend(["--editor-copies",&copies]);}}
                    self.launch(&args,true);
                }
            }
        });
        ui.collapsing("Automatic masks",|ui|{
            note(ui,"Optional · In Develop, open Local masks to select a subject or refine hair and soft edges. These experimental models work at 512 pixels. Check the result before delivery.");
            self.search.tools.choose_onnx(ui);
            note(ui,"Choose a trusted ONNX Runtime library for this session. Downloads below come from Hugging Face. Check the model terms before commercial use.");
            ui.horizontal_wrapped(|ui|{
                for (label,flag) in [("BiRefNet Lite · 192 MB","--subject"),("ViTMatte · 104 MB","--matting")]{
                    if ui.button(format!("Download {label}")).clicked(){self.launch(&["setup",flag],false);}
                }
            });
        });
        ui.collapsing("External editor", |ui| self.editor_controls(ui));
        ui.add_space(5.);
        label(ui, "Save decisions");
        note(
            ui,
            "Write ratings alongside your photos. Existing third-party sidecars are protected.",
        );
        if action(ui, "Write XMP & CSV", has, false) {
            self.launch(&["export", &shoot], false);
        }
        ui.separator();
        label(ui, "Project preferences");
        note(
            ui,
            "Teach future culls which frames you prefer in this shoot.",
        );
        ui.colored_label(
            ui.visuals().error_fg_color,
            "Training replaces this project’s previous preference model.",
        );
        if self.train_confirm {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    self.train_confirm = false;
                }
                if action(ui, "Replace and Train", has, false) {
                    self.train_confirm = false;
                    self.launch(&["taste", "train", &shoot, "--project"], false);
                }
            });
        } else if action(ui, "Train Preferences…", has, false) {
            self.train_confirm = true;
        }
    }

    fn import_scope(&mut self, ui: &mut Ui) {
        let loaded = !self.strip.loading()
            && self.strip.error.is_none()
            && !self.strip.sheet.tiles.is_empty()
            && self.strip.source_matches(&self.card);
        let picks = &mut self.strip.picks;
        picks.source(&self.card);
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                for (name, scope) in [
                    ("All Photos", Scope::All),
                    ("Selected Photos", Scope::Selected),
                    ("Resume", Scope::Resume),
                ] {
                    if choice(ui, name, picks.scope == scope) && picks.scope != scope {
                        picks.scope = scope;
                        picks.clear();
                        picks.saved.clear();
                        picks.notice = None;
                        self.strip.sheet.anchor = None;
                    }
                }
            });
            if picks.scope == Scope::All {
                return;
            }
            if picks.scope == Scope::Resume {
                note(ui, "Use a selection from your own import logs. Keep the original card and destinations. Saved names and edits will be checked again.");
                if ui.button("Choose Saved Selection…").clicked() {
                    let mut dialog = rfd::FileDialog::new()
                        .set_title("Open a selection from kehpt_import_logs")
                        .add_filter("Saved selection", &["json"]);
                    if !self.library.is_empty() {
                        dialog = dialog.set_directory(Path::new(&self.library).join("kehpt_import_logs"));
                    }
                    if let Some(file) = dialog.pick_file() {
                        picks.saved = file.display().to_string();
                        picks.clear();
                    }
                }
                if !picks.saved.is_empty() {
                    ui.add(egui::Label::new(&picks.saved).truncate()).on_hover_text(&picks.saved);
                }
                return;
            }
            let tiles = &self.strip.sheet.tiles;
            let here = tiles.iter().filter(|(path, _)| picks.contains(path)).count();
            ui.horizontal_wrapped(|ui| {
                label(ui, &format!("{} selected", count(picks.len())));
                if here < picks.len() {
                    note(ui, format!("{} on other pages", count(picks.len() - here)));
                }
                if action(ui, "Select Page", loaded && here < tiles.len(), false) {
                    picks.notice = None;
                    for (path, _) in tiles {
                        picks.set(path, true);
                    }
                    self.strip.sheet.anchor = None;
                }
                if action(ui, "Clear All", !picks.is_empty(), false) {
                    picks.clear();
                    picks.notice = None;
                    self.strip.sheet.anchor = None;
                }
            });
            if !picks.is_empty() {
                ui.collapsing("Review Selected Files", |ui| {
                    let mut remove = None;
                    let height = ui.spacing().interact_size.y;
                    ScrollArea::vertical().max_height(168.).show_rows(
                        ui, height, picks.len(), |ui, range| {
                            for path in picks.rows(range) {
                                ui.horizontal(|ui| {
                                    if ui.button("Remove").on_hover_text(format!("Remove {path} from the selection")).clicked() {
                                        remove = Some(path.clone());
                                    }
                                    ui.add(egui::Label::new(path).truncate()).on_hover_text(path);
                                });
                            }
                        },
                    );
                    if let Some(path) = remove {
                        picks.set(&path, false);
                        self.strip.sheet.anchor = None;
                    }
                });
            }
            if let Some(message) = picks.notice {
                ui.colored_label(ui.visuals().warn_fg_color, message);
            } else if picks.is_empty() {
                note(ui, "Tick photos to include them. Shift-click a checkbox to select a range on this page.");
            }
        });
    }

    fn import_actions(&mut self, ui: &mut Ui) {
        let scope = self.strip.picks.scope;
        let backup = if self.use_backup {
            self.backup.clone()
        } else {
            String::new()
        };
        let (card, library) = (self.card.clone(), self.library.clone());
        let saved = self.strip.picks.saved.clone();
        let mut args = vec!["import", card.as_str(), library.as_str()];
        if scope == Scope::Resume {
            args.extend(["--resume", &saved]);
        } else {
            args.extend(["--folder-format", assistant::FORMATS[self.import_format].1]);
            if self.import_names != 0 {
                args.extend(["--rename", Self::IMPORT_NAMES[self.import_names].1]);
            }
            if self.skip_paired_jpegs {
                args.push("--skip-paired-jpegs");
            }
            if !self.import_xmp {
                args.push("--no-xmp");
            }
        }
        if !backup.is_empty() {
            args.extend(["--backup", &backup]);
        }
        let paths = !card.trim().is_empty()
            && !library.trim().is_empty()
            && (!self.use_backup || !backup.trim().is_empty());
        let ready = paths
            && match scope {
                Scope::All => true,
                Scope::Selected => !self.strip.picks.is_empty(),
                Scope::Resume => !saved.is_empty(),
            };
        let checked = scope == Scope::All || self.strip.picks.reviewed(&args);
        let status = if !paths {
            if self.use_backup {
                "Choose the source and both destinations to continue."
            } else {
                "Choose a source and destination to continue."
            }
        } else if !ready && scope == Scope::Resume {
            "Choose the selection file saved by the first import."
        } else if !ready {
            "Select at least one photo to check the import."
        } else if !checked {
            "Check Import to review your selection before copying."
        } else {
            match scope {
                Scope::All => "All photos on the card will be checked against the originals.",
                Scope::Resume => "Saved selection checked. Original filenames will be used.",
                Scope::Selected => "Selection checked. Changes will stop the copy.",
            }
        };
        note(ui, status);
        ui.horizontal_wrapped(|ui| {
            let check = action(ui, "Check Import", ready, !checked);
            let label = if scope == Scope::Resume {
                "Resume and Verify"
            } else {
                "Copy and Verify"
            };
            let copy = action(ui, label, ready && checked, checked);
            if check || copy {
                match self.strip.picks.begin(&args, check) {
                    Ok(request) => {
                        args.push(if check { "--dry-run" } else { "--yes" });
                        self.start(&args, false, request);
                    }
                    Err(e) => {
                        self.error = true;
                        self.message = e;
                    }
                }
            }
        });
    }

    fn import(&mut self, ui: &mut Ui) {
        folder(ui, "Source folder", &mut self.card);
        self.import_scope(ui);
        folder(ui, "Save photos to", &mut self.library);
        let scope = self.strip.picks.scope;
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if scope == Scope::Resume {
                theme::check(ui, &mut self.use_backup, "Include the original second copy");
                return;
            }
            ui.horizontal(|ui| {
                label(ui, "Folder Layout");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("date")
                        .width(160.)
                        .selected_text(assistant::FORMATS[self.import_format].0)
                        .show_ui(ui, |ui| {
                            for (i, (name, _)) in assistant::FORMATS.iter().enumerate() {
                                ui.selectable_value(&mut self.import_format, i, *name);
                            }
                        });
                });
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                label(ui, "File Names");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("import-names")
                        .width(160.)
                        .selected_text(Self::IMPORT_NAMES[self.import_names].0)
                        .show_ui(ui, |ui| {
                            for (i, (name, _, _)) in Self::IMPORT_NAMES.iter().enumerate() {
                                ui.selectable_value(&mut self.import_names, i, *name);
                            }
                        });
                });
            });
            if self.import_names != 0 {
                note(ui, format!("Example   {}", Self::IMPORT_NAMES[self.import_names].2));
            }
            ui.separator();
            theme::check(ui, &mut self.import_xmp, "Include XMP edits and ratings");
            theme::check(ui, &mut self.skip_paired_jpegs, "Skip JPEGs paired with RAW files");
            if self.skip_paired_jpegs {
                note(ui, "A JPEG stays on the card when its matching RAW is also included. Selecting the JPEG alone keeps it.");
            }
            ui.separator();
            theme::check(ui, &mut self.use_backup, "Make a second copy");
        });
        if self.use_backup {
            folder(ui, "Second copy", &mut self.backup);
        }
        ui.add_space(3.);
        let backup = if self.use_backup {
            self.backup.clone()
        } else {
            String::new()
        };
        if !self.imported.is_empty() {
            ui.horizontal_wrapped(|ui| {
                label(ui, "Last import");
                for path in self.imported.clone() {
                    if ui
                        .button(format!("Cull {}", basename(&path)))
                        .on_hover_text(&path)
                        .clicked()
                    {
                        self.select_shoot(path);
                        self.page = 0;
                    }
                }
            });
        }
        ui.add_space(5.);
        ui.separator();
        ui.collapsing("Card Assistant",|ui|{
            let mut enabled=self.assistant.enabled();
            if crate::theme::check(ui, &mut enabled,if cfg!(target_os="macos"){"Offer imports when a card connects"}else{"Remember successful imports on this computer"}).changed(){self.assistant.set_enabled(enabled);}
            note(ui,"Kehpt learns the destination, backup and date layout from completed imports on this computer. You decide when to copy.");
            ui.horizontal_wrapped(|ui|{
                if ui.button("Check for cards").clicked(){self.assistant.check();}
                if self.assistant.has_history()&&ui.button("Forget import history").clicked(){self.assistant.forget();}
            });
            if let Some(msg)=self.assistant.notice(){note(ui,msg);}
        });
        ui.collapsing("Recheck a previous import",|ui|{
            note(ui,"Choose the current destination or second copy above. Open the saved import summary to check every recorded file.");
            ui.horizontal_wrapped(|ui|{
                for (name,flag,dir) in [("Verify destination…","--library",self.library.clone()),("Verify backup…","--backup",backup)]{
                    if action(ui,name,!dir.is_empty(),false){
                        if let Some(file)=rfd::FileDialog::new().set_title("Select an import summary").add_filter("Kehpt import summary",&["json"]).pick_file(){
                            self.launch(&["verify-import",&file.display().to_string(),flag,&dir],false);
                        }
                    }
                }
            });
        });
    }

    fn reconnect(&mut self, ui: &mut Ui) {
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
                "Use the catalogue name of a drive that had a deep scan before it moved.",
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
        folder(ui, "New location", &mut self.new_location);
        note(
            ui,
            "Check the files in their new location before saving the updated links.",
        );
        let (drive, path) = (self.drive.clone(), self.new_location.clone());
        let valid = !path.is_empty() && (!self.recover_drive || !drive.trim().is_empty());
        ui.horizontal_wrapped(|ui| {
            for (name, check) in [("Check New Location", true), ("Reconnect", false)] {
                if action(ui, name, valid, !check) {
                    let mut args = if self.recover_drive {
                        vec!["library", "relink", &drive, &path]
                    } else {
                        vec!["relink", &path]
                    };
                    if check {
                        args.push("--dry-run");
                    }
                    self.launch(&args, false);
                }
            }
        });
    }

    fn library(&mut self, ui: &mut Ui) {
        ui.collapsing("Open Media List", |ui| {
            if let Some(args) = self.handover.controls(ui, &self.strip.albums) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
        });
        ui.separator();
        folder(ui, "Scan location", &mut self.volume);
        field(
            ui,
            "Catalogue name",
            &mut self.drive,
            "e.g. Studio archive",
            false,
        );
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::theme::check(ui, &mut self.deep, "Deep scan");
            note(
                ui,
                "Reads every file to verify its contents. Large drives can take hours.",
            );
            ui.separator();
            theme::check(ui, &mut self.places, "Include locations on the offline map");
            note(
                ui,
                "Scanning with this off clears saved locations for this source.",
            );
        });
        if primary(
            ui,
            "Scan Media",
            !self.volume.is_empty() && !self.drive.trim().is_empty(),
        ) {
            let volume = self.volume.clone();
            let drive = self.drive.clone();
            let mut args = vec![
                "library",
                "scan",
                &volume,
                "--name",
                &drive,
                "--depth",
                if self.deep { "deep" } else { "light" },
            ];
            if self.places {
                args.push("--places");
            }
            self.launch(&args, false);
        }
        ui.separator();
        ui.collapsing("Browse settings", |ui| self.library_grade.controls(ui));
        ui.collapsing("Cloud storage",|ui|{
            note(ui,"Connect an account with rclone config, then enter the remote name without a colon.");
            ui.horizontal_wrapped(|ui|{ui.label("Remote");ui.text_edit_singleline(&mut self.remote);});
            note(ui,"Read-only access. Browsing and playback use your connection and data allowance.");
            if action(ui,"Browse Cloud Storage",!self.remote.trim().is_empty(),false){
                let name=self.remote.trim().to_owned();self.launch(&["library","cloud",&name],true);
            }
        });
        ui.collapsing("Search, video & faces", |ui| {
            if let Some(args) = self.search.controls(ui, &self.drive) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
            if action(
                ui,
                "Index Video Frames",
                !self.drive.trim().is_empty(),
                false,
            ) {
                self.launch(&["library", "index-videos", &self.drive.clone()], false);
            }
            note(ui, "For deep-scanned drives. Requires FFmpeg and FFprobe.");
            if action(
                ui,
                "Find Faces in Previews",
                !self.drive.trim().is_empty(),
                false,
            ) {
                self.launch(&["library", "faces", "--drive", &self.drive.clone()], false);
            }
            note(ui, "Review and name groups in People.");
        });
    }

    fn catalogue(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Your Catalogue").font(bold(18.)));
        if let Some(error) = &self.strip.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if self.strip.loading() {
            ui.spinner();
        } else if self.strip.drives.is_empty() {
            note(
                ui,
                "No sources yet. Scan a folder or drive to start your library.",
            );
        }
        if self.strip.drives.is_empty()
            && ui.ctx().screen_rect().width() >= 940.
            && ui.available_height().is_finite()
            && ui.available_height() > 330.
        {
            canvas::empty_catalogue(ui, ui.available_height().min(525.) - 18.);
        }
        if !self.strip.drives.is_empty() {
            if action(ui, "Browse Library", true, false) {
                let grade = self.library_grade.args();
                let mut args = vec!["library", "browse"];
                args.extend(grade.iter().map(String::as_str));
                self.launch(&args, true);
            }
            if self.strip.available() {
                ui.horizontal_wrapped(|ui| {
                    let w = (ui.available_width() - 22.) / 3.;
                    for (name, tex) in &self.strip.frames {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(vec2(w, w * 0.74))
                                .corner_radius(7),
                        )
                        .on_hover_text(name);
                    }
                });
            }
            for d in &self.strip.drives {
                ui.separator();
                let n = count(d.files);
                if ui
                    .button(RichText::new(&d.name).font(bold(15.)))
                    .on_hover_text("Use these settings to rescan")
                    .clicked()
                {
                    self.drive = d.name.clone();
                    self.volume = d.root.clone();
                    self.deep = d.deep;
                }
                note(
                    ui,
                    format!(
                        "{n} files   ·   {} scan",
                        if d.deep { "Deep" } else { "Quick" }
                    ),
                );
                ui.add(egui::Label::new(RichText::new(&d.root).color(theme::sub(ui))).truncate())
                    .on_hover_text(&d.root);
            }
        }
    }
    fn steps(&self, ui: &mut Ui) {
        ui.label(RichText::new("Moving Your Files").font(bold(18.)));
        for (i, (title, text)) in [
            (
                "Verify",
                if self.recover_drive {
                    "Start with a deep scan of the original drive."
                } else {
                    "Verify the originals before moving your shoot."
                },
            ),
            (
                "Move",
                "Move the entire folder, including hidden files. Keep names and subfolders intact.",
            ),
            (
                "Check",
                "Select the new location and check that every file matches.",
            ),
            (
                "Reconnect",
                "Kehpt backs up your catalogue before updating the links.",
            ),
        ]
        .iter()
        .enumerate()
        {
            ui.add_space(10.);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 14., theme::raised(ui));
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    i + 1,
                    bold(14.),
                    theme::accent(ui),
                );
                label(ui, title);
            });
            note(ui, *text);
        }
    }

    pub(super) fn select_shoot(&mut self, path: String) {
        if path != self.shoot {
            self.studio = Default::default();
            self.camera_icc.clear();
            self.fav.clear();
            self.prices.clear();
            self.dest.clear();
            self.rename_plan = None;
            self.shoot = path;
            self.train_confirm = false;
            self.track_repairs = false;
            self.share_keywords = false;
            self.face_search = false;
            self.new_location.clear();
            self.editor_copies.clear();
            self.open_original = false;
        }
    }
    fn switcher(&mut self, ctx: &egui::Context) {
        if !self.switching {
            return;
        }
        let frame = Frame::popup(&ctx.style()).inner_margin(20);
        let dialog = egui::Modal::new(egui::Id::new("open-shoot"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 64.).clamp(250., 440.));
                ui.heading("Open Shoot");
                note(ui, "Use the same folder in Cull, Review and Deliver.");
                folder(ui, "Shoot folder", &mut self.next_shoot);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.switching = false;
                        return;
                    }
                    let ready = !self.next_shoot.trim().is_empty();
                    if primary(ui, "Open", ready)
                        || (ready
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && !ui.ctx().wants_keyboard_input())
                    {
                        self.select_shoot(self.next_shoot.trim().to_owned());
                        if self.page > 2 {
                            self.page = 0;
                        }
                        self.switching = false;
                    }
                });
            });
        if dialog.should_close() {
            self.switching = false;
        }
    }

    fn activity(&mut self, ctx: &egui::Context) {
        if let Some(status) = &self.progress {
            status.show(ctx);
            return;
        }
        if self.message.is_empty() && self.job.is_none() && self.session.is_none() {
            return;
        }
        egui::TopBottomPanel::bottom("activity")
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.job.is_some() {
                        ui.spinner();
                        label(ui, "Working…");
                    } else if let Some(s) = &self.session {
                        if let Some(url) = &s.url {
                            ui.hyperlink_to("Return to open session", url);
                        } else {
                            ui.spinner();
                        }
                        if ui.button("End session").clicked() {
                            self.session = None;
                            self.strip.invalidate();
                            self.message.clear();
                        }
                    } else {
                        ui.colored_label(
                            if self.error {
                                ui.visuals().error_fg_color
                            } else if self.needs_review {
                                ui.visuals().warn_fg_color
                            } else if self.stopped {
                                theme::paper(ui)
                            } else {
                                theme::success(ui)
                            },
                            if self.error {
                                "Couldn’t finish"
                            } else if self.needs_review {
                                "Needs review"
                            } else if self.stopped {
                                "Stopped"
                            } else {
                                "Complete"
                            },
                        );
                        if ui.button("Dismiss").clicked() {
                            self.message.clear();
                        }
                    }
                });
                if !self.message.is_empty() {
                    ScrollArea::vertical().max_height(88.).show(ui, |ui| {
                        ui.label(&self.message);
                    });
                }
            });
    }

    fn offer(&mut self, ctx: &egui::Context) {
        if let Some(o) = self.assistant.offer().cloned() {
            egui::TopBottomPanel::top("card")
                .frame(
                    Frame::new()
                        .fill(ctx.style().visuals.window_fill)
                        .inner_margin(12),
                )
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        label(ui, &format!("Card connected   ·   {}", o.card));
                        if o.remembered {
                            note(
                                ui,
                                format!(
                                    "Suggested destination   {}   /   {}",
                                    o.library,
                                    assistant::FORMATS[o.format].0
                                ),
                            );
                        }
                        if ui.button("Review import").clicked() {
                            self.page = 3;
                            self.card = o.card;
                            self.library = o.library;
                            self.backup = o.backup;
                            self.use_backup = !self.backup.is_empty();
                            self.import_format = o.format;
                            self.assistant.dismiss();
                        } else if ui.button("Dismiss").clicked() {
                            self.assistant.dismiss();
                        }
                    });
                });
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) {
        let busy = self.job.is_some() || self.session.is_some();
        self.strip.picks.locked = busy;
        if !self.smoke {
            self.assistant.update(ctx);
        }
        let old_page = self.page;
        if self.navigation.show(
            ctx,
            &mut self.page,
            &self.shoot,
            !busy && !self.switching,
            self.studio.open,
        ) {
            self.next_shoot = self.shoot.clone();
            self.switching = true;
        }
        if old_page != self.page {
            if old_page == 1 {
                self.studio.pause();
            }
            self.train_confirm = false;
        }
        self.activity(ctx);
        self.switcher(ctx);
        let video = self.page == 2 && self.format == 3;
        let film = self.page == 2 && self.format == 4;
        let preview = film && self.film.has_preview();
        if !busy && !self.switching {
            self.offer(ctx);
            if let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
            {
                if self.page == 1 && self.studio.open && path.is_file() {
                    self.studio.choose(ctx.input(|i| {
                        i.raw
                            .dropped_files
                            .iter()
                            .filter_map(|f| f.path.as_ref())
                            .map(|p| p.display().to_string())
                            .collect()
                    }));
                } else if video {
                    if path.is_file() {
                        self.select_clip(&path);
                    }
                } else if path.is_dir() {
                    let dir = path.display().to_string();
                    match self.page {
                        3 => self.card = dir,
                        4 => self.volume = dir,
                        5 => self.new_location = dir,
                        _ => self.select_shoot(dir),
                    }
                }
            }
        }
        match self.page {
            2 if video => self.strip.update(ctx, &self.video_file, strip::Mode::Video),
            3 => self.strip.update(ctx, &self.card, strip::Mode::Source),
            4 => self.strip.update(ctx, "", strip::Mode::Library),
            5 => self.strip.invalidate(),
            _ => self.strip.update(ctx, &self.shoot, strip::Mode::Shoot),
        }
        let margin = if ctx.available_rect().width() < 1040. {
            16
        } else {
            28
        };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(margin),
            )
            .show(ctx, |ui| {
                let browse_card = self.page == 3 && !self.strip.sheet.tiles.is_empty();
                if (busy && !browse_card) || self.switching {
                    ui.disable();
                }
                let area = ui.max_rect();
                let width = area.width().min(1430.);
                let gap = 24.;
                let empty = match self.page {
                    0..=2 if !video && !preview && !(self.page == 1 && self.studio.open) => {
                        self.shoot.is_empty()
                    }
                    3 => self.card.is_empty(),
                    _ => false,
                };
                let narrow = empty || width < 790. || area.height() < 390.;
                let form = if narrow {
                    width.min(580.)
                } else {
                    (width * 0.44).clamp(420., 500.)
                };
                let mut right = Rect::from_center_size(area.center(), vec2(form, area.height()));
                if !narrow {
                    right = right.translate(vec2((width - form) / 2., 0.));
                    let left = Rect::from_min_max(
                        area.center_top() - vec2(width / 2., 0.),
                        right.left_bottom() - vec2(gap, 0.),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
                        if preview {
                            self.film.stage(ui, false);
                        } else if self.page == 1 && self.studio.open {
                            self.studio.stage(ui);
                        } else if self.page < 4 {
                            let path = if video {
                                &self.video_file
                            } else if self.page == 3 {
                                &self.card
                            } else {
                                &self.shoot
                            };
                            if canvas::stage(ui, self.page, path, &mut self.strip, video, busy)
                                && !busy
                            {
                                if video {
                                    self.choose_clip()
                                } else if self.page == 3 {
                                    browse("Source folder", &mut self.card);
                                } else {
                                    let mut folder = self.shoot.clone();
                                    browse("Open shoot", &mut folder);
                                    self.select_shoot(folder);
                                }
                            }
                        } else {
                            card(ui).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height((left.height() - 40.).max(60.));
                                ScrollArea::vertical()
                                    .id_salt("context")
                                    .max_height(left.height() - 40.)
                                    .show(ui, |ui| {
                                        if self.page == 4 {
                                            self.catalogue(ui);
                                        } else {
                                            self.steps(ui);
                                        }
                                    });
                            });
                        }
                    });
                }
                ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
                    let form_height = if self.page == 3 {
                        (ui.available_height() - 100.).max(80.)
                    } else {
                        ui.available_height()
                    };
                    ScrollArea::vertical()
                        .max_height(form_height)
                        .id_salt(("settings", self.page))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.page == 1 && self.studio.open {
                                if narrow {
                                    self.studio.stage(ui);
                                }
                            } else {
                                let (title, description) = [
                                    (
                                        "Cull Photos",
                                        "Choose how many photos to keep from each shoot.",
                                    ),
                                    (
                                        "Review Photos",
                                        "Compare similar frames, rate photos and edit your picks.",
                                    ),
                                    if film {
                                        ("Deliver a Film", "Build a timeline, preview frames and export a movie.")
                                    } else if video {
                                        ("Deliver Video", "Prepare a review copy of a video clip.")
                                    } else {
                                        ("Deliver Photos", "Select a format and destination for your finished work.")
                                    },
                                    (
                                        "Import Photos",
                                        "Copy photos into dated folders and verify each copy.",
                                    ),
                                    (
                                        "Add a Source",
                                        "Index a folder or drive to browse its photos offline.",
                                    ),
                                    (
                                        "Reconnect Files",
                                        "Update the links to a folder or drive you moved.",
                                    ),
                                ][self.page];
                                ui.heading(title);
                                note(ui, description);
                                ui.add_space(6.);
                            }
                            if narrow {
                                if self.page == 5 {
                                    ui.collapsing("Four steps to reconnect", |ui| self.steps(ui));
                                }
                                if self.page < 3
                                    && !video
                                    && !film
                                    && self.shoot.is_empty()
                                    && !(self.page == 1 && self.studio.open)
                                {
                                    card(ui).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            label(ui, "No Shoot Open");
                                            if ui.button("Open Shoot…").clicked() {
                                                self.next_shoot.clear();
                                                self.switching = true;
                                            }
                                        });
                                        note(ui, "Open a folder or drop it here to get started.");
                                    });
                                }
                                if preview {
                                    self.film.stage(ui, true);
                                } else if self.page == 3 {
                                    canvas::compact_sheet(ui, &mut self.strip);
                                } else if self.page < 3
                                    && self.strip.available()
                                    && !(self.page == 1 && self.studio.open)
                                {
                                    canvas::compact(ui, &mut self.strip);
                                }
                            }
                            if busy {
                                ui.disable();
                            }
                            match self.page {
                                0 => self.cull(ui),
                                1 => self.review(ui),
                                2 => self.deliver(ui, narrow),
                                3 => self.import(ui),
                                4 => {
                                    self.library(ui);
                                    if narrow {
                                        self.catalogue(ui);
                                    }
                                }
                                _ => self.reconnect(ui),
                            }
                            ui.add_space(22.);
                        });
                    if self.page == 3 {
                        ui.separator();
                        ui.add_enabled_ui(!busy, |ui| self.import_actions(ui));
                    }
                });
            });
    }
}
