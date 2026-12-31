//! Select exactly which classic cull decisions to save alongside the originals.
use super::*;

#[derive(Default)]
pub(super) struct Review {
    choices: Vec<Value>,
    skipped: Vec<Value>,
    matched: i64,
    selected: Vec<bool>,
    confirm: bool,
    issues: bool,
    pictures: pictures::Cache,
}

impl Review {
    pub(super) fn new(mut report: Value) -> Self {
        let choices = report["choices"]
            .as_array_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        let skipped = report["skipped"]
            .as_array_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        Self {
            issues: choices.is_empty() && !skipped.is_empty(),
            selected: vec![false; choices.len()],
            choices,
            skipped,
            matched: val(&report, "matched"),
            ..Default::default()
        }
    }

    fn manual(&mut self) {
        for (selected, row) in self.selected.iter_mut().zip(&self.choices) {
            *selected = row["manual"] == true;
        }
    }

    fn selected(&self) -> impl Iterator<Item = &Value> {
        self.choices
            .iter()
            .zip(&self.selected)
            .filter_map(|(v, &yes)| yes.then_some(v))
    }

    fn selection(&self) -> Value {
        Value::Array(
            self.selected()
                .map(|v| json!({"id":v["id"],"plan":v["plan"]}))
                .collect(),
        )
    }

    fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let title = format!("Available  ·  {}", self.choices.len());
            if ui.selectable_label(!self.issues, title).clicked() {
                self.issues = false;
            }
            if !self.skipped.is_empty() {
                let title = format!("Skipped  ·  {}", self.skipped.len());
                if ui.selectable_label(self.issues, title).clicked() {
                    self.issues = true;
                }
            }
            if self.matched > 0 {
                ui.label(format!("Already in folder  ·  {}", self.matched));
            }
            if !self.issues && !self.choices.is_empty() {
                ui.add_space(12.);
                if ui.button("Select manual only").clicked() {
                    self.manual();
                }
                if ui.button("Select all").clicked() {
                    self.selected.fill(true);
                }
                if ui.button("Clear").clicked() {
                    self.selected.fill(false);
                }
            }
        });
    }

    fn list(&mut self, ui: &mut Ui, root: &str) {
        if self.issues {
            egui::ScrollArea::vertical()
                .id_salt("skipped")
                .show(ui, |ui| {
                    for item in &self.skipped {
                        ui.strong(string(item, "path"));
                        ui.label(string(item, "reason"));
                        ui.separator();
                    }
                });
            return;
        }
        if self.choices.is_empty() {
            ui.heading("No new decisions to save");
            ui.label("Existing versions and classic decisions are unchanged.");
            return;
        }
        ui.spacing_mut().item_spacing.y = 6.;
        egui::ScrollArea::vertical().id_salt("available").show_rows(
            ui,
            96.,
            self.choices.len(),
            |ui, range| {
                for i in range {
                    let width = ui.available_width();
                    let row = &self.choices[i];
                    egui::Frame::new()
                        .fill(theme::panel(ui))
                        .corner_radius(8)
                        .inner_margin(9)
                        .show(ui, |ui| {
                            ui.set_min_width((width - 18.).max(0.));
                            ui.set_min_height(78.);
                            ui.horizontal(|ui| {
                                if !root.is_empty() && width > 520. {
                                    self.pictures.thumbnail(ui, root, i, string(row, "path"));
                                    ui.add_space(6.);
                                }
                                decision_row(ui, row, &mut self.selected[i]);
                            });
                        });
                }
            },
        );
    }
}

fn decision_row(ui: &mut Ui, row: &Value, selected: &mut bool) {
    let path = string(row, "path");
    let origin = if row["manual"] == true {
        "Manual"
    } else {
        "Automatic"
    };
    let incoming = summary(&row["decision"]);
    let current = &row["current"];
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    if ui.available_width() >= 730. {
        ui.columns(3, |columns| {
            for col in columns.iter_mut() {
                col.add_space(14.);
            }
            theme::check(&mut columns[0], selected, path).on_hover_text(path);
            columns[0].label(format!("{origin} decision"));
            columns[1].strong("Classic Kehpt");
            columns[1].label(&incoming).on_hover_text(&incoming);
            if current.is_null() {
                columns[2].strong("New edit file");
                columns[2].label("Save beside the original");
            } else {
                columns[2].strong("Keep both");
                let prior = format!("In folder  ·  {}", summary(current));
                columns[2].label(&prior).on_hover_text(&prior);
            }
        });
    } else {
        ui.vertical(|ui| {
            theme::check(ui, selected, path).on_hover_text(path);
            let text = format!("{origin}  ·  {incoming}");
            ui.strong(&text).on_hover_text(&text);
            let effect = if current.is_null() {
                "New edit file".to_owned()
            } else {
                format!("Keep both  ·  In folder  ·  {}", summary(current))
            };
            ui.label(&effect).on_hover_text(&effect);
        });
    }
}

fn summary(row: &Value) -> String {
    let mut summary = conflict::decision_summary(row);
    let label = string(row, "label");
    if !label.is_empty() {
        summary.push_str("  ·  ");
        summary.push_str(label);
    }
    summary
}

impl Room {
    pub(super) fn scan_decisions(&mut self, ctx: &Context) {
        if self.ready() {
            self.decisions = Some(Review::default());
            self.start(
                ctx,
                Task::Decisions,
                vec!["decisions".into(), self.root.clone()],
                None,
            );
        }
    }

    pub(super) fn decisions_panel(&mut self, ctx: &Context) {
        let ready = self.ready();
        let Some(review) = self.decisions.as_mut() else {
            return;
        };
        let mut back = false;
        let mut scan = false;
        let mut selection = None;
        let failed = !self.fault.is_empty();
        if ready && ctx.input(|i| i.key_pressed(Key::Escape)) {
            if review.confirm {
                review.confirm = false;
            } else {
                back = true;
            }
        }
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("classic_pick_header")
            .frame(frame)
            .show(ctx, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(12., 7.);
                ui.horizontal_wrapped(|ui| {
                    back |= theme::action(ui, "Back", ready, false);
                    ui.heading("Review classic picks");
                    scan = theme::action(ui, "Check again", ready && !review.confirm, false);
                });
                ui.label("Save picks, rejects, ratings and colour labels from classic Kehpt in this folder.");
                if ready && !failed {
                    ui.add_enabled_ui(!review.confirm, |ui| review.controls(ui));
                }
            });
        if ready && !failed && !review.choices.is_empty() {
            let count = review.selected().count();
            let copies = review
                .selected()
                .filter(|r| !r["current"].is_null())
                .count();
            egui::TopBottomPanel::bottom("classic_pick_actions")
                .frame(frame)
                .show(ctx, |ui| {
                    ui.spacing_mut().button_padding = egui::vec2(12., 7.);
                    if review.confirm {
                        let new = count - copies;
                        ui.strong(format!("New edit files  ·  {new}     Separate versions  ·  {copies}"));
                        ui.label("Photos, existing versions and the classic database stay unchanged.");
                        ui.horizontal_wrapped(|ui| {
                            if theme::action(ui, "Cancel", true, false) {
                                review.confirm = false;
                            }
                            if theme::action(ui, "Save to folder", true, true) {
                                selection = Some(review.selection());
                            }
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            let label = format!("Save selected ({count})…");
                            if theme::action(ui, &label, count > 0 && !review.issues, true) {
                                review.confirm = true;
                            }
                            ui.label("Keep both applies the classic decision to a copy of the first version.");
                        });
                    }
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            if !ready {
                ui.centered_and_justified(|ui| ui.spinner());
            } else if failed {
                ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                ui.label(
                    "Check again for remaining decisions. Completed saves stay in the folder.",
                );
            } else {
                ui.add_enabled_ui(!review.confirm, |ui| review.list(ui, &self.root));
            }
        });
        if back {
            self.decisions = None;
            if failed {
                self.open(ctx, self.root.clone());
            }
        } else if scan {
            self.scan_decisions(ctx);
        } else if let Some(input) = selection {
            self.decisions = Some(Review::default());
            self.start(
                ctx,
                Task::Decisions,
                vec!["decisions".into(), self.root.clone(), "--write".into()],
                Some(input),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_selection_and_escape_hold_decisions_for_review() {
        for (width, dark) in [(640., false), (1220., true)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            let mut review = Review::new(json!({"choices":[
                {"id":1,"path":"a.jpg","decision":{"flag":1,"star":5,"label":"Green"},"manual":true,"plan":"a"},
                {"id":2,"path":"b.jpg","decision":{"flag":-1},"manual":false,"plan":"b"}
            ]}));
            assert_eq!(review.selection(), json!([]));
            review.selected.fill(true);
            review.manual();
            assert_eq!(review.selection(), json!([{"id":1,"plan":"a"}]));
            review.confirm = true;
            let mut room = Room {
                decisions: Some(review),
                photos: vec![json!({"path":"a.jpg"})],
                visible: vec![0],
                ..Default::default()
            };
            for key in [Key::Escape, Key::P, Key::Escape] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 480.),
                    )),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    room.show(ctx, false);
                });
                assert!(!output.shapes.is_empty());
                if let Some(r) = &room.decisions {
                    assert!(!r.confirm);
                    assert_eq!(r.selection(), json!([{"id":1,"plan":"a"}]));
                }
                assert!(
                    room.job.is_none()
                        && room.pending.is_empty()
                        && room.photos[0]["flag"].is_null()
                );
            }
            assert!(room.decisions.is_none());
        }
    }
}
