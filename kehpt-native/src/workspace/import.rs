//! Card selection, import planning, copy and verification.
use super::*;
use selection::Scope;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pairs {
    #[default]
    Separate,
    Together,
    RawOnly,
}

impl Pairs {
    fn flag(self) -> Option<&'static str> {
        match self {
            Self::Separate => None,
            Self::Together => Some("--pair-raw-jpeg"),
            Self::RawOnly => Some("--skip-paired-jpegs"),
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        label(ui, "RAW + JPEG");
        ui.horizontal_wrapped(|ui| {
            for (mode, title) in [
                (Self::Separate, "Separate files"),
                (Self::Together, "Keep together"),
                (Self::RawOnly, "Skip paired JPEGs"),
            ] {
                if choice(ui, title, *self == mode) {
                    *self = mode;
                }
            }
        });
        note(ui, match self {
            Self::Separate => "Name each file separately. A RAW and JPEG can receive different sequence numbers.",
            Self::Together => "Include both files to keep a pair. The RAW sets their date folder, name and sequence number.",
            Self::RawOnly => "Leave the JPEG on the card when its matching RAW is included. This also skips the JPEG in the backup.",
        });
    }
}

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

    pub(super) fn import_scope(&mut self, ui: &mut Ui) {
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

    pub(super) fn import_actions(&mut self, ui: &mut Ui) {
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
            if let Some(flag) = self.import_pairs.flag() {
                args.push(flag);
            }
            if self.import_greycard {
                args.push("--greycard");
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

    pub(super) fn import(&mut self, ui: &mut Ui) {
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
                note(
                    ui,
                    format!("Example   {}", Self::IMPORT_NAMES[self.import_names].2),
                );
            }
            ui.separator();
            theme::check(ui, &mut self.import_xmp, "Include XMP edits and ratings");
            theme::check(ui, &mut self.import_greycard, "Preserve Greycard edits");
            if self.import_greycard {
                note(ui, "Keep original and alternate edits beside each photo or in its hidden Greycard folder. Kehpt copies the files without applying the edits.");
            }
            ui.separator();
            self.import_pairs.controls(ui);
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_is_optional_and_fits_the_compact_import_panel() {
        assert_eq!(Pairs::default().flag(), None);
        let ctx = egui::Context::default();
        theme::install(&ctx);
        for (mut mode, expected) in [
            (Pairs::Separate, None),
            (Pairs::Together, Some("--pair-raw-jpeg")),
            (Pairs::RawOnly, Some("--skip-paired-jpegs")),
        ] {
            for width in [260., 480.] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 510.),
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        mode.controls(ui);
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
                assert!(!output.shapes.is_empty());
                assert_eq!(mode.flag(), expected);
            }
        }
    }
}
