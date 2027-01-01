//! The inspector never opens a stored path. JPEG matching uses only a file
//! chosen in the current session and shows all byte-identical deliveries.
use super::*;

#[derive(Default)]
pub(super) struct History {
    list: Value,
    detail: Value,
    selected: usize,
}

fn kind(row: &Value) -> &'static str {
    match string(row, "kind") {
        "single" => "Single JPEG",
        "proof" => "Proof gallery",
        "returns" => "Client favourites",
        _ => "JPEG batch",
    }
}

fn header(ui: &mut Ui, row: &Value) {
    let title = string(row, "output");
    ui.add(egui::Label::new(RichText::new(title).strong()).truncate())
        .on_hover_text(title);
    let time = string(row, "time")
        .get(..16)
        .unwrap_or_default()
        .replace('T', " ");
    ui.weak(format!("{time} UTC"));
}

fn details(ui: &mut Ui, item: &Value) {
    let edit = match string(item, "edit") {
        "proofed" => "Proofed edit",
        "unchanged" => "Matches the proof",
        _ => "Current edit at export",
    };
    ui.separator();
    ui.strong(string(item, "file"));
    ui.label(edit);
    if let Some(proof) = item["proof"].as_str() {
        ui.label(format!("From {proof}"));
    }
    section(ui, "Original at export");
    ui.add(egui::Label::new(string(item, "path")).wrap());
    ui.label(format!("Version  ·  {}", string(item, "name")));
    ui.collapsing("File and edit identifiers", |ui| {
        for (field, label) in [
            ("version", "Version ID"),
            ("revision", "Version revision"),
            ("recipe", "Adjustments"),
            ("source", "Original SHA-256"),
            ("sha256", "JPEG SHA-256"),
        ] {
            if let Some(value) = item[field].as_str().filter(|v| !v.is_empty()) {
                ui.weak(label);
                ui.add(
                    egui::Label::new(RichText::new(value).monospace())
                        .wrap()
                        .selectable(true),
                );
            }
        }
    });
}

impl History {
    pub(super) fn open(&self) -> bool {
        !self.list.is_null()
    }

    fn files(&mut self, ui: &mut Ui) {
        let row = &self.detail;
        header(ui, row);
        let size = row["edge"]
            .as_u64()
            .map_or_else(|| "Full size".into(), |n| format!("{n} px"));
        ui.label(format!("{}  ·  {size}", kind(row)));
        let entries = row["entries"].as_array().map_or(&[][..], Vec::as_slice);
        if self.list["sha256"].is_string() {
            ui.weak("Matching JPEGs only");
        }
        egui::ScrollArea::vertical()
            .id_salt(("delivered_files", string(row, "time")))
            .max_height(192.)
            .show_rows(ui, 25., entries.len(), |ui, range| {
                for i in range {
                    let file = string(&entries[i], "file");
                    let button = egui::Button::new(file)
                        .selected(i == self.selected)
                        .truncate();
                    if ui
                        .add_sized([ui.available_width(), 25.], button)
                        .on_hover_text(file)
                        .clicked()
                    {
                        self.selected = i;
                    }
                }
            });
        if let Some(item) = entries.get(self.selected) {
            details(ui, item);
        }
    }

    fn browse(&mut self, ui: &mut Ui, ready: bool) -> Option<String> {
        let matching = self.list["sha256"].is_string();
        if val(&self.list, "unreadable") > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Some history records could not be verified.",
            );
        }
        let rows = self.list["deliveries"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        if rows.is_empty() {
            ui.label(if matching {
                "No exact match in this project. Resizing or re-saving a JPEG changes its contents."
            } else {
                "New exports appear here. Keep the project's private history folder with your originals."
            });
            return None;
        }
        ui.weak(if matching {
            "All exact matches. Different versions can produce identical JPEGs."
        } else {
            "Choose a delivery or find a JPEG by its contents, even after a rename."
        });
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt(("deliveries", matching))
            .max_height(480.)
            .show_rows(ui, 110., rows.len(), |ui, range| {
                for i in range {
                    let row = &rows[i];
                    ui.allocate_ui(egui::vec2(ui.available_width(), 110.), |ui| {
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.separator();
                        header(ui, row);
                        let count = row["entries"]
                            .as_array()
                            .map_or(val(row, "count") as usize, Vec::len);
                        let unit = if count == 1 { "JPEG" } else { "JPEGs" };
                        ui.label(format!("{}  ·  {count} {unit}", kind(row)));
                        if theme::action(ui, "View files", ready, false) {
                            if matching {
                                self.detail = row.clone();
                                self.selected = 0;
                            } else {
                                open = Some(string(row, "id").to_owned());
                            }
                        }
                    });
                }
            });
        open
    }
}

impl Room {
    pub(in crate::darkroom) fn receive_history(&mut self, mut result: Value) {
        let history = &mut self.delivery.history;
        if result["delivery"].is_object() {
            history.detail = result["delivery"].take();
            history.selected = 0;
        } else {
            *history = History {
                list: result,
                ..Default::default()
            };
        }
    }
    pub(super) fn fetch_history(&mut self, ctx: &Context, query: Option<(&str, String)>) {
        let mut args = vec!["deliveries".into(), self.root.clone()];
        if let Some((key, value)) = query {
            args.extend([key.into(), value]);
        }
        self.start(ctx, Task::Deliveries, args, None);
    }
    pub(super) fn history_panel(&mut self, ui: &mut Ui, ready: bool) {
        section(ui, "Delivery history");
        if !self.delivery.history.detail.is_null() {
            if theme::action(ui, "Back to list", ready, false) {
                self.delivery.history.detail = Value::Null;
                return;
            }
            self.delivery.history.files(ui);
            return;
        }
        if theme::action(ui, "Back to Deliver", ready, false) {
            self.delivery.history = History::default();
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if theme::action(ui, "Find JPEG…", ready, false) {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JPEG", &["jpg", "jpeg"])
                    .pick_file()
                {
                    self.fetch_history(ui.ctx(), Some(("--jpeg", path.display().to_string())));
                }
            }
            if self.delivery.history.list["sha256"].is_string()
                && theme::action(ui, "Show all", ready, false)
            {
                self.fetch_history(ui.ctx(), None);
            }
        });
        if let Some(id) = self.delivery.history.browse(ui, ready) {
            self.fetch_history(ui.ctx(), Some(("--id", id)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_the_draft_and_limits_drawing_to_visible_rows() {
        let mut room = Room::default();
        room.delivery.mode = Mode::Proof;
        room.delivery.title = "My draft".into();
        room.delivery.plan = json!({"plan":"checked"});
        let long = "Long folder/".repeat(24);
        let digest = "b".repeat(64);
        let record = json!({"time":"2026-01-14T07:45:31Z","output":"A".repeat(140),"kind":"returns",
            "count":1000,"id":digest,"edge":1600});
        let item = json!({"path":format!("{long}image.jpg"),"name":"B".repeat(120),
            "edit":"proofed","proof":"photo-000007.jpg","file":"photo-000003.jpg",
            "sha256":digest,"recipe":digest,"source":digest,"version":"master"});
        for (width, light) in [(208., true), (364., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            for state in 0..4 {
                match state {
                    0 => room.receive_history(json!({"deliveries":[],"unreadable":1})),
                    1 => room.receive_history(json!({"deliveries":vec![record.clone();1000]})),
                    2 => {
                        let mut detail = record.clone();
                        detail["entries"] = Value::Array(vec![item.clone(); 1000]);
                        room.receive_history(json!({"delivery":detail}));
                    }
                    _ => room.receive_history(json!({"sha256":digest,"deliveries":[]})),
                }
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 720.),
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        room.delivery_panel(ui);
                        assert!(
                            ui.min_rect().width() <= available + 1.,
                            "state {state} at {width}"
                        );
                    });
                });
                assert!(!output.shapes.is_empty() && output.shapes.len() < 250);
                assert_eq!(room.delivery.plan["plan"], "checked");
                assert_eq!(room.delivery.title, "My draft");
            }
        }
    }
}
