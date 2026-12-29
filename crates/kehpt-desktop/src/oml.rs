use super::*;

#[derive(Default)]
pub(super) struct Handover {
    album_mode: bool,
    film_mode: bool,
    album: String,
    resume: bool,
    reuse: bool,
    pending: Option<Vec<String>>,
    review: Option<(Vec<String>, serde_json::Value)>,
    input: String,
    brief: String,
    output: String,
    relink: String,
    selection: String,
    parent: String,
}

fn pick(ui: &mut Ui, label: &str, value: &mut String, ext: &str) {
    if action(ui, label, true, false) {
        if let Some(path) = rfd::FileDialog::new().add_filter(label, &[ext]).pick_file() {
            *value = path.display().to_string();
        }
    }
    if !value.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                Path::new(value)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            )
            .on_hover_text(&*value);
            if ui.button("Clear").clicked() {
                value.clear();
            }
        });
    }
}

impl Handover {
    fn args(&self, operation: &str) -> Vec<String> {
        if self.film_mode {
            return vec![
                "film".into(),
                "package".into(),
                self.input.clone(),
                self.output.clone(),
            ];
        }
        if self.album_mode {
            return vec![
                "library".into(),
                "export-oml".into(),
                self.album.clone(),
                self.output.clone(),
            ];
        }
        let mut args = vec!["oml".into(), operation.into(), self.input.clone()];
        if matches!(operation, "export" | "restore") {
            args.push(self.output.clone());
        }
        if operation == "restore" && self.resume {
            args.push("--resume".into());
            if self.reuse {
                args.push("--reuse-verified".into());
            }
        }
        for (flag, val) in [
            ("--select", &self.selection),
            ("--brief", &self.brief),
            ("--parent", &self.parent),
            ("--relink", &self.relink),
        ] {
            if !val.is_empty() && !(operation == "plan" && flag == "--relink") {
                args.push(flag.into());
                args.push(val.clone());
            }
        }
        args
    }

    fn preview(&mut self, mut args: Vec<String>) -> Vec<String> {
        self.review = None;
        self.pending = Some(args.clone());
        args.push("--dry-run".into());
        args
    }

    pub(super) fn completed(&mut self, data: serde_json::Value) {
        if let Some(args) = self.pending.take() {
            if data["planToken"].is_string() {
                self.review = Some((args, data));
            }
        }
    }

    fn confirm(&mut self, mut args: Vec<String>) -> Option<Vec<String>> {
        let (checked, data) = self.review.take()?;
        if checked != args {
            return None;
        }
        args.push("--expect".into());
        args.push(data["planToken"].as_str()?.into());
        Some(args)
    }

    pub(super) fn controls(&mut self, ui: &mut Ui, albums: &[strip::Album]) -> Option<Vec<String>> {
        note(ui, "Send a selection or check a received list offline.");
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Export Album…", true, false) {
                *self = Self {
                    album_mode: true,
                    ..Default::default()
                };
            }
            for (label, ext, film_mode) in [
                ("Open Media List…", "ml", false),
                ("Export Photo Film…", "json", true),
                ("Choose Export Job…", "json", false),
            ] {
                if action(ui, label, true, false) {
                    if let Some(p) = rfd::FileDialog::new().add_filter(label, &[ext]).pick_file() {
                        *self = Self {
                            input: p.display().to_string(),
                            film_mode,
                            ..Default::default()
                        };
                    }
                }
            }
        });
        let export =
            self.film_mode || self.album_mode || self.input.to_lowercase().ends_with(".json");
        if self.album_mode {
            if albums.is_empty() {
                field(ui, "Album name", &mut self.album, "Existing album", false);
            } else {
                egui::ComboBox::from_label("Album")
                    .width((ui.available_width() - 85.).clamp(100., 380.))
                    .selected_text(if self.album.is_empty() {
                        "Choose an album"
                    } else {
                        &self.album
                    })
                    .show_ui(ui, |ui| {
                        for album in albums {
                            if ui
                                .selectable_label(
                                    self.album == album.name,
                                    format!("{} · {} files", album.name, album.files),
                                )
                                .clicked()
                            {
                                self.album.clone_from(&album.name);
                            }
                        }
                    });
            }
            note(ui,"Only selected album members are included. Use a job brief to declare required companions.");
        } else {
            if self.input.is_empty() {
                return None;
            }
            ui.label(&self.input);
            if self.film_mode {
                note(ui,"Choose film.json from a Kehpt photo film. The recipient gets the timeline, developed pictures and checksums. Recordings and camera originals stay here.");
            } else if export {
                note(ui,"Use only your own local JSON. A gather exports an inventory. A job brief can also declare companions.");
                pick(ui, "Choose Parent Revision…", &mut self.parent, "ml");
            } else {
                field(
                    ui,
                    "Selected path",
                    &mut self.selection,
                    "Leave blank for all files",
                    false,
                );
                pick(ui, "Check Against Job Brief…", &mut self.brief, "json");
                ui.collapsing("Find moved media", |ui| {
                    folder(ui, "Search by checksum", &mut self.relink);
                    note(
                        ui,
                        "Verification can read every matching-size file in this folder.",
                    );
                });
                let command = ui
                    .horizontal_wrapped(|ui| {
                        if action(ui, "Inspect", true, false) {
                            return Some("plan");
                        }
                        if action(ui, "Verify Files", true, false) {
                            return Some("verify");
                        }
                        None
                    })
                    .inner;
                if let Some(op) = command {
                    self.review = None;
                    return Some(self.args(op));
                }
                theme::check(ui, &mut self.resume, "Resume a previous restore");
                if self.resume {
                    theme::check(
                        ui,
                        &mut self.reuse,
                        "Use verified destination files when originals are offline",
                    );
                }
            }
        }
        if self.resume {
            folder(ui, "Previous restore folder", &mut self.output);
        } else {
            field(
                ui,
                "New output folder",
                &mut self.output,
                "Full path to a new folder",
                false,
            );
            if action(ui, "Choose New Folder Name…", true, false) {
                if let Some(p) = rfd::FileDialog::new().set_file_name("Handover").save_file() {
                    self.output = p.display().to_string();
                }
            }
        }
        let args = self.args(if export { "export" } else { "restore" });
        if self
            .review
            .as_ref()
            .is_some_and(|(checked, _)| *checked != args)
        {
            self.review = None;
        }
        let ready =
            !self.output.trim().is_empty() && (!self.album_mode || !self.album.trim().is_empty());
        if action(
            ui,
            if export {
                "Preview Export"
            } else {
                "Preview Restore"
            },
            ready,
            false,
        ) {
            return Some(self.preview(args));
        }
        let (_, data) = self.review.as_ref()?;
        ui.separator();
        ui.label(format!(
            "{} files · {} bytes",
            data["files"],
            data["totalBytes"].as_str()?
        ));
        if let Some(n) = data["toCopy"].as_u64() {
            ui.label(format!(
                "{n} to copy · {} already present",
                data["reused"].as_array()?.len()
            ));
        }
        if let Some(n) = data["changes"]["firstExport"].as_u64() {
            ui.label(format!(
                "{n} new · {} replacements · {} unchanged",
                data["changes"]["replacement"], data["changes"]["sameFile"]
            ));
        }
        if export {
            note(
                ui,
                "Recipients can see filenames, original relative paths and embedded metadata.",
            );
        }
        egui::ScrollArea::vertical()
            .id_salt("handover-preview")
            .max_height(160.)
            .show(ui, |ui| {
                for (key, prefix) in [
                    ("paths", ""),
                    ("mapped", "Original name · "),
                    ("reused", "Keep · "),
                ] {
                    for path in data[key]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str())
                    {
                        ui.add(egui::Label::new(format!("{prefix}{path}")).wrap());
                    }
                }
            });
        if primary(
            ui,
            if export {
                "Confirm Export"
            } else {
                "Confirm Restore"
            },
            ready,
        ) {
            return self.confirm(args);
        }
        None
    }
}
pub(super) fn summary(v: &serde_json::Value) -> Option<String> {
    let mut text = format!(
        "{} · {} files · {} bytes",
        v["oml"].as_str()?,
        v["files"],
        v["totalBytes"].as_str()?
    );
    if let Some(n) = v["verified"].as_u64() {
        text.push_str(&format!("\n{n} verified"));
    }
    if let Some(reused) = v["reused"].as_array() {
        text.push_str(&format!(" · {} reused", reused.len()));
    }
    if v["declaredCoverageComplete"] == false {
        text.push_str("\nUnresolved dependencies");
    }
    text.push_str(&format!(
        "\nChecklist {} · Playback untested",
        v["checklist"].as_str().unwrap_or("unassessed")
    ));
    for (key, label) in [
        ("issues", "Check"),
        ("missing", "Missing"),
        ("changed", "Changed"),
        ("unavailable", "Unavailable"),
        ("mapped", "Remapped"),
        ("paths", "File"),
    ] {
        if let Some(items) = v[key].as_array() {
            for s in items.iter().take(6) {
                text.push_str(&format!("\n{label} · {}", s.as_str().unwrap_or_default()));
            }
            if items.len() > 6 {
                text.push_str(&format!("\n… and {} more", items.len() - 6));
            }
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album() -> Handover {
        Handover {
            album_mode: true,
            album: "Wedding".into(),
            output: "Delivery".into(),
            ..Default::default()
        }
    }

    fn report() -> serde_json::Value {
        serde_json::json!({"oml":"Album checked","planToken":"abc","files":2,"totalBytes":"95","paths":["data/one.jpg","data/two.jpg"],"changes":{"firstExport":1,"sameFile":1,"replacement":0}})
    }

    #[test]
    fn film_handover_uses_the_reviewed_project() {
        let mut h = Handover {
            film_mode: true,
            input: "cut/film.json".into(),
            output: "Share".into(),
            ..Default::default()
        };
        let args = h.args("export");
        assert_eq!(
            h.preview(args.clone()),
            ["film", "package", "cut/film.json", "Share", "--dry-run"]
        );
        h.completed(report());
        assert_eq!(
            h.confirm(args).unwrap(),
            [
                "film",
                "package",
                "cut/film.json",
                "Share",
                "--expect",
                "abc"
            ]
        );
    }

    #[test]
    fn approval_is_scoped_and_single_use() {
        let mut h = album();
        let args = h.args("export");
        assert!(h.confirm(args.clone()).is_none());
        assert_eq!(
            h.preview(args.clone()),
            ["library", "export-oml", "Wedding", "Delivery", "--dry-run"]
        );
        h.completed(report());
        h.output = "Other".into();
        assert!(h.confirm(h.args("export")).is_none());
        h.preview(args.clone());
        h.completed(report());
        assert_eq!(
            h.confirm(args.clone()).unwrap(),
            [
                "library",
                "export-oml",
                "Wedding",
                "Delivery",
                "--expect",
                "abc"
            ]
        );
        assert!(h.confirm(args).is_none());
    }

    #[test]
    fn offline_reuse_is_explicit_and_restore_only() {
        let mut h = Handover {
            input: "Project.ml".into(),
            output: "Received".into(),
            selection: "data/cut".into(),
            resume: true,
            reuse: true,
            ..Default::default()
        };
        assert_eq!(
            h.args("restore"),
            [
                "oml",
                "restore",
                "Project.ml",
                "Received",
                "--resume",
                "--reuse-verified",
                "--select",
                "data/cut"
            ]
        );
        assert_eq!(
            h.args("verify"),
            ["oml", "verify", "Project.ml", "--select", "data/cut"]
        );
        h.resume = false;
        assert!(!h.args("restore").iter().any(|s| s == "--reuse-verified"));
    }

    #[test]
    fn preview_and_keyboard_focus_in_compact_and_wide_windows() {
        for (width, dark) in [(360., false), (360., true), (1180., false), (1180., true)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut style = if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            style.override_text_color = Some(if dark {
                egui::Color32::WHITE
            } else {
                egui::Color32::BLACK
            });
            ctx.set_visuals(style);
            let mut h = album();
            h.preview(h.args("export"));
            h.completed(report());
            for tab in [false, true] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 840.),
                    )),
                    ..Default::default()
                };
                if tab {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(h
                            .controls(
                                ui,
                                &[strip::Album {
                                    name: "Wedding".into(),
                                    files: 2
                                }]
                            )
                            .is_none());
                    });
                });
                let labels = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert!(labels.contains(&"Confirm Export"));
                assert!(labels.contains(&"data/two.jpg"));
                if tab {
                    assert!(ctx.memory(|m| m.focused().is_some()));
                }
            }
        }
    }
}
