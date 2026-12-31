//! Keep the review separate from editing while a recovery plan is open.
use super::*;

// Match indices refer to this scan only. Never reuse grid indices as keys.
#[derive(Default)]
pub(super) struct Review {
    report: Value,
    thumbnails: pictures::Cache,
}
impl Review {
    pub(super) fn new(report: Value) -> Self {
        Self {
            report,
            ..Default::default()
        }
    }
}

impl Room {
    pub(super) fn scan_edits(&mut self, ctx: &Context) {
        if self.ready() {
            self.reconnect = Some(Review::default());
            self.start(
                ctx,
                Task::Reconnect,
                vec!["reconnect".into(), self.root.clone()],
                None,
            );
        }
    }

    pub(super) fn reconnect_panel(&mut self, ctx: &Context) {
        let ready = self.ready();
        let Some(Review { report, thumbnails }) = self.reconnect.as_mut() else {
            return;
        };
        let matches = report["matches"].as_array().map_or(&[][..], Vec::as_slice);
        let skipped = report["skipped"].as_array().map_or(&[][..], Vec::as_slice);
        let mut back = false;
        let mut recheck = false;
        let mut apply = false;
        let failed = !self.fault.is_empty();
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("reconnect_header")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(10., 5.);
                    back = theme::action(
                        ui,
                        if failed { "Reload folder" } else { "Back" },
                        ready,
                        false,
                    );
                    ui.heading("Reconnect edits");
                    ui.weak(base(&self.root));
                });
            });
        egui::TopBottomPanel::bottom("reconnect_actions")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding = egui::vec2(12., 7.);
                    if !matches.is_empty() {
                        let label = if matches.len() == 1 {
                            "Reconnect 1 photo".into()
                        } else {
                            format!("Reconnect {} photos", matches.len())
                        };
                        apply = theme::action(ui, &label, ready && !failed, true);
                    }
                    recheck = theme::action(ui, "Check again", ready, false);
                    if ready && !failed && !matches.is_empty() {
                        ui.weak("Only matched edits will move.");
                    }
                });
            });
        egui::CentralPanel::default().show(ctx, |ui| {
            if !ready {
                ui.centered_and_justified(|ui| ui.spinner());
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                let width = ui.available_width().min(760.) - 24.;
                ui.add_space(18.);
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width()-width)/2.-8.).max(0.));
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        if failed {
                            ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                            ui.label("Reload the folder to see saved changes, or check again for remaining matches.");
                        } else {
                            review(ui, matches, skipped, string(report,"root"), thumbnails);
                        }
                    });
                });
            });
        });
        if back || (ready && ctx.input(|i| i.key_pressed(Key::Escape))) {
            self.reconnect = None;
            if failed {
                self.open(ctx, self.root.clone());
            }
        } else if recheck {
            self.scan_edits(ctx);
        } else if apply {
            let token = string(report, "plan").to_owned();
            self.reconnect = Some(Review::default());
            self.start(
                ctx,
                Task::Reconnect,
                vec![
                    "reconnect".into(),
                    self.root.clone(),
                    "--write".into(),
                    "--expect".into(),
                    token,
                ],
                None,
            );
        }
    }
}

fn review(
    ui: &mut Ui,
    matches: &[Value],
    skipped: &[Value],
    root: &str,
    thumbnails: &mut pictures::Cache,
) {
    if matches.is_empty() {
        if skipped.is_empty() {
            ui.heading("All edit files are connected");
            ui.label("No changes are needed.");
        } else {
            ui.heading("No unique matches");
            ui.label("If a photo was moved outside this folder, bring it back into the project and check again.");
        }
    } else {
        ui.heading("Review matched originals");
        ui.label("Each photo matches the original. Kehpt will copy any missing edits and archive the previous edit files in the project recovery folder.");
        ui.add_space(12.);
        let width = ui.available_width();
        for (index, pair) in matches.iter().enumerate() {
            theme::card(ui).show(ui, |ui| {
                ui.set_min_width((width - 36.).max(0.));
                ui.horizontal(|ui| {
                    if !root.is_empty() {
                        thumbnails.thumbnail(ui, root, index, string(pair, "to"));
                        ui.add_space(8.);
                    }
                    ui.vertical(|ui| {
                        ui.add_space(5.);
                        ui.label(RichText::new(string(pair, "to")).font(theme::bold(15.)));
                        ui.label(format!("Previously   {}", string(pair, "from")));
                        let n = val(pair, "versions");
                        let count = if n == 1 {
                            "1 version".into()
                        } else {
                            format!("{n} versions")
                        };
                        ui.colored_label(theme::success(ui), format!("Exact match  ·  {count}"));
                        if pair["finish_archive"] == true {
                            ui.label("Already copied and verified. Finish archiving the previous edit file.");
                        }
                    });
                });
            });
            ui.add_space(6.);
        }
    }
    if !skipped.is_empty() {
        ui.add_space(12.);
        ui.heading(format!("Left unchanged  ·  {}", skipped.len()));
        for item in skipped {
            ui.separator();
            ui.label(string(item, "from"));
            ui.label(RichText::new(string(item, "reason")).italics());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_leaves_review_without_applying_matches_or_editing_the_active_photo() {
        for width in [640., 1260.] {
            let ctx = Context::default();
            theme::install(&ctx);
            let mut room = Room {
                root: "Shoot".into(),
                photos: vec![json!({"path":"b.jpg", "star":3})],
                visible: vec![0],
                reconnect: Some(Review::new(json!({
                    "matches":[{"from":"first.jpg","to":"b.jpg","versions":2}],
                    "skipped":[{"from":"other.jpg","reason":"No matching original"}],
                    "plan":"preview"
                }))),
                ..Default::default()
            };
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 480.),
                )),
                ..Default::default()
            };
            for key in [Key::P, Key::Escape] {
                input.events = vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }];
                let output = ctx.run(input.clone(), |ctx| {
                    room.show(ctx, false);
                });
                assert!(!output.shapes.is_empty());
                assert_eq!(room.reconnect.is_none(), key == Key::Escape);
                assert!(room.pending.is_empty() && room.job.is_none());
                assert!(room.photos[0]["flag"].is_null());
            }
        }
    }
}
