use super::*;

#[derive(Default)]
pub(super) struct Handover {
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
    pub(super) fn controls(&mut self, ui: &mut Ui) -> Option<Vec<String>> {
        note(ui,"Inspect a list offline, or package the files in a local job brief or completed album gather.");
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Open Media List…", true, false) {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Open Media List", &["ml"])
                    .pick_file()
                {
                    *self = Self {
                        input: p.display().to_string(),
                        ..Default::default()
                    };
                }
            }
            if action(ui, "Choose Export Job…", true, false) {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Local job or receipt", &["json"])
                    .pick_file()
                {
                    *self = Self {
                        input: p.display().to_string(),
                        ..Default::default()
                    };
                }
            }
        });
        if self.input.is_empty() {
            return None;
        }
        ui.label(&self.input);
        let export = self.input.to_lowercase().ends_with(".json");
        if export {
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
        }
        let mut operation = None;
        ui.horizontal_wrapped(|ui| {
            if action(
                ui,
                if export { "Check Export" } else { "Inspect" },
                true,
                false,
            ) {
                operation = Some(if export { "export" } else { "plan" });
            }
            if !export && action(ui, "Verify Files", true, false) {
                operation = Some("verify");
            }
        });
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
        let publish = primary(
            ui,
            if export {
                "Export Open Media List"
            } else {
                "Restore Selection"
            },
            !self.output.trim().is_empty(),
        );
        let op = if publish {
            if export {
                "export"
            } else {
                "restore"
            }
        } else {
            operation?
        };
        let mut args = vec!["oml".into(), op.into(), self.input.clone()];
        if export || publish {
            args.push(if self.output.is_empty() {
                "Handover".into()
            } else {
                self.output.clone()
            });
            if !publish {
                args.push("--dry-run".into());
            }
        }
        for (flag, val) in [
            ("--select", &self.selection),
            ("--brief", &self.brief),
            ("--parent", &self.parent),
            ("--relink", &self.relink),
        ] {
            if !val.is_empty() && !(op == "plan" && flag == "--relink") {
                args.push(flag.into());
                args.push(val.clone());
            }
        }
        Some(args)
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
