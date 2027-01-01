//! Separate a finished photograph from an intermediate for further editing.
use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    #[default]
    Jpeg,
    Tiff16,
    Float,
}

impl Format {
    fn available(self, row: &Value) -> bool {
        row["legacy"] != true && (self == Self::Jpeg || row["settings"]["linear"].is_object())
    }

    fn args(self, root: &str, output: String) -> Vec<String> {
        if self == Self::Jpeg {
            return vec!["export".into(), root.into(), output];
        }
        let mut args = vec![
            "working-tiff".into(),
            root.into(),
            output,
            "--before-finishing".into(),
        ];
        if self == Self::Float {
            args.push("--float".into());
        }
        args
    }

    fn controls(&mut self, ui: &mut Ui, row: Option<&Value>, ready: bool) -> bool {
        section(ui, "Current version");
        ui.add_enabled_ui(ready, |ui| {
            ui.radio_value(self, Self::Jpeg, "Finished JPEG  ·  sRGB");
            ui.radio_value(self, Self::Tiff16, "Working TIFF  ·  16-bit");
            ui.radio_value(self, Self::Float, "Working TIFF  ·  32-bit");
        });
        ui.add_space(4.);
        if *self == Self::Jpeg {
            ui.label("Full size with all edits applied.");
        } else {
            ui.strong("Before finishing edits");
            ui.label("Includes only linear colour, exposure and framing. Use JPEG for masks, repairs, curves and other finishing edits.");
            ui.label(if *self == Self::Float {
                "Linear sRGB keeps highlights above white. Use an editor that supports floating point."
            } else {
                "16-bit sRGB clips highlights above white."
            });
            ui.weak("Save outside the project. Working files stay out of delivery history.");
        }
        if row.is_none_or(|r| r["legacy"] == true) {
            ui.weak("Select an editable version in the library.");
        } else if !row.is_some_and(|r| self.available(r)) {
            ui.label("Turn on Linear colour in Develop → Colour first.");
        }
        let label = if *self == Self::Jpeg {
            "Export JPEG…"
        } else {
            "Save working TIFF…"
        };
        theme::action(
            ui,
            label,
            ready && row.is_some_and(|r| self.available(r)),
            true,
        )
    }
}

impl Room {
    pub(super) fn single_panel(&mut self, ui: &mut Ui, ready: bool) {
        let row = (!self.visible.is_empty()).then(|| &self.photos[self.active]);
        let export = self.delivery.single.controls(ui, row, ready);
        let format = self.delivery.single;
        let edit = theme::action(
            ui,
            "Edit a copy in…",
            ready && row.is_some_and(|r| format.available(r)),
            false,
        );
        self.retouch_panel(ui, ready);
        if !export && !edit {
            return;
        }
        let mut editor = None;
        if edit {
            let picker = rfd::FileDialog::new().set_title("Choose a trusted editor application");
            #[cfg(windows)]
            let picker = picker.add_filter("Application", &["exe"]);
            let Some(path) = picker.pick_file() else {
                return;
            };
            editor = Some(path);
        }
        let picker = rfd::FileDialog::new().set_title(if edit {
            "Save a new copy outside the project"
        } else {
            "Save a new file"
        });
        let source = PathBuf::from(string(&self.photos[self.active], "path"));
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Photo");
        let picker = if format == Format::Jpeg {
            picker
                .set_file_name(format!("{stem}-Edit.jpg"))
                .add_filter("JPEG", &["jpg", "jpeg"])
        } else {
            picker
                .set_file_name(format!("{stem}-Edit.tif"))
                .add_filter("TIFF", &["tif", "tiff"])
        };
        if let Some(path) = picker.save_file() {
            let Some(output) = path.to_str() else {
                self.fault = "Choose a destination with a readable path.".into();
                return;
            };
            let mut args = format.args(&self.root, output.to_owned());
            if let Some(path) = editor {
                let Some(program) = path.to_str() else {
                    self.fault = "Choose an editor with a readable path.".into();
                    return;
                };
                args.extend(["--editor".into(), program.to_owned()]);
            }
            self.start(
                ui.ctx(),
                Task::Export,
                args,
                Some(self.photos[self.active].clone()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_tiff_requires_linear_and_selects_the_requested_precision() {
        let row = json!({"settings":{"linear":{}}});
        assert_eq!(
            Format::default().args("photos", "photo.jpg".into()),
            ["export", "photos", "photo.jpg"]
        );
        for format in [Format::Tiff16, Format::Float] {
            assert!(!format.available(&json!({"settings":{}})));
            assert!(!format.available(&json!({"legacy":true,"settings":{"linear":{}}})));
            assert!(format.available(&row));
            let args = format.args("photos", "new.tif".into());
            assert_eq!(
                args[..4],
                ["working-tiff", "photos", "new.tif", "--before-finishing"]
            );
            assert_eq!(
                args.iter().any(|arg| arg == "--float"),
                format == Format::Float
            );
        }
    }

    #[test]
    fn single_format_choices_fit_compact_and_wide_inspectors() {
        for width in [208., 364.] {
            let ctx = Context::default();
            theme::install(&ctx);
            for format in [Format::Jpeg, Format::Tiff16, Format::Float] {
                let mut room = Room {
                    visible: vec![0],
                    photos: vec![json!({"path":"Portrait".repeat(45),"settings":{},"name":"Film"})],
                    ..Default::default()
                };
                room.delivery.single = format;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 640.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        room.single_panel(ui, true);
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
            }
        }
    }
}
