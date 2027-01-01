//! Review one plan at a time. A failed write always requires a new scan.
use super::*;
use crate::canvas::{count, quantity};

fn size(bytes: i64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB", "PB"] {
        if value < 1000. {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1000.;
    }
    format!("{bytes} B")
}

#[derive(Default)]
pub(super) struct Review {
    source: String,
    destination: String,
    restore: bool,
    report: Value,
    transfer: Vec<usize>,
    edits: Vec<usize>,
    earlier: Vec<usize>,
    tab: usize,
}

impl Review {
    pub(super) fn receive(&mut self, report: Value) {
        self.transfer.clear();
        self.edits.clear();
        self.earlier.clear();
        self.tab = 0;
        for (i, row) in report["rows"].as_array().into_iter().flatten().enumerate() {
            if row["copy"] == true {
                self.transfer.push(i);
            }
            if row["kind"] == "edit" && row["state"] == "Changed" {
                self.edits.push(i);
            }
            if row["state"] == "Earlier only" {
                self.earlier.push(i);
            }
        }
        self.report = report;
    }

    fn can_write(&self) -> bool {
        self.report["written"] == false
            && self.report["restore"] == self.restore
            && !string(&self.report, "plan").is_empty()
            && (self.report["new_snapshot"] == true || !self.transfer.is_empty())
    }

    fn args(&self, write: bool) -> Vec<String> {
        let mut args = vec![
            "archive".into(),
            self.source.clone(),
            self.destination.clone(),
        ];
        if self.restore {
            args.push("--restore".into());
        }
        if write {
            args.extend([
                "--write".into(),
                "--expect".into(),
                string(&self.report, "plan").into(),
            ]);
        }
        args
    }

    fn summary(&self, ui: &mut Ui) {
        let result = &self.report;
        let done = result["written"] == true;
        let archive = string(result, "archive");
        let folder = string(result, "folder");
        let (src, dst) = if self.restore {
            (self.source.as_str(), folder)
        } else {
            (folder, archive)
        };
        ui.add(egui::Label::new(format!("From   {src}")).truncate())
            .on_hover_text(src);
        ui.add(egui::Label::new(format!("To        {dst}")).truncate())
            .on_hover_text(dst);
        ui.horizontal_wrapped(|ui| {
            let bytes = size(val(result, "transfer_bytes"));
            let label = if done { "copied" } else { "to copy" };
            ui.strong(format!("{bytes} {label}"));
            ui.separator();
            ui.label(format!(
                "{} already verified",
                quantity(val(result, "existing_originals") as usize, "original")
            ));
            if !self.restore {
                ui.separator();
                ui.label(quantity(self.edits.len(), "changed edit"));
            }
        });
        if done {
            let snapshot = string(result, "snapshot");
            ui.horizontal_wrapped(|ui| {
                ui.strong(if self.restore {
                    "Restored and verified"
                } else {
                    "Snapshot verified"
                });
                if ui.button("Copy snapshot path").clicked() {
                    ui.ctx().copy_text(snapshot.to_owned());
                }
            });
            ui.add(egui::Label::new(snapshot).truncate())
                .on_hover_text(snapshot);
        } else if !self.can_write() {
            ui.strong("All included files match. No transfer needed.");
        } else if self.restore {
            ui.label("Existing matches stay in place. Different files block the restore.");
        } else {
            if let Some(date) = result["previous_date"].as_str() {
                let timestamp = date.get(..19).unwrap_or(date).replace('T', " ");
                ui.label(format!("Previous snapshot  ·  {timestamp} UTC"));
            }
            ui.label("Includes all visible files, project records and Greycard edits. Earlier snapshots stay intact.");
        }
        if !self.restore && val(result, "excluded") > 0 {
            ui.weak(format!(
                "Excluded {} hidden or temporary items. Back up classic databases separately.",
                val(result, "excluded")
            ));
        }
    }

    fn list(&mut self, ui: &mut Ui) {
        let all = self.report["rows"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        ui.horizontal_wrapped(|ui| {
            for (i, label, n) in [
                (0, "All files", all.len()),
                (
                    1,
                    if self.report["written"] == true {
                        "Copied"
                    } else {
                        "To copy"
                    },
                    self.transfer.len(),
                ),
                (2, "Changed edits", self.edits.len()),
                (3, "Earlier only", self.earlier.len()),
            ] {
                if n > 0 {
                    ui.selectable_value(&mut self.tab, i, format!("{label}  ·  {}", count(n)));
                }
            }
        });
        let indices = match self.tab {
            1 => Some(&self.transfer),
            2 => Some(&self.edits),
            3 => Some(&self.earlier),
            _ => None,
        };
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt(("archive", self.tab))
            .show_rows(ui, 24., indices.map_or(all.len(), Vec::len), |ui, range| {
                for n in range {
                    let row = &all[indices.map_or(n, |v| v[n])];
                    let path = string(row, "path");
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [104., 24.],
                            egui::Label::new(string(row, "state")).truncate(),
                        );
                        if ui.available_width() > 260. {
                            let bytes = if row["bytes"].is_number() {
                                size(val(row, "bytes"))
                            } else {
                                "—".into()
                            };
                            ui.add_sized([85., 24.], egui::Label::new(bytes));
                        }
                        ui.add(egui::Label::new(path).truncate())
                            .on_hover_text(path);
                    });
                }
            });
    }
}

impl Room {
    pub(super) fn choose_archive(&mut self, ctx: &Context, restore: bool) {
        if !self.ready() {
            return;
        }
        let source = if restore {
            let Some(file) = rfd::FileDialog::new()
                .set_title("Choose a trusted snapshot in the archive’s snapshots folder")
                .add_filter("Kehpt snapshot", &["json"])
                .pick_file()
            else {
                return;
            };
            file
        } else {
            PathBuf::from(&self.root)
        };
        let title = if restore {
            "Choose an empty folder or resume a previous restore"
        } else {
            "Choose an archive location outside the project"
        };
        let Some(folder) = rfd::FileDialog::new().set_title(title).pick_folder() else {
            return;
        };
        let (Some(source), Some(destination)) = (source.to_str(), folder.to_str()) else {
            self.fault = "Choose paths with valid Unicode names.".into();
            return;
        };
        let review = Review {
            restore,
            source: source.to_owned(),
            destination: destination.to_owned(),
            ..Default::default()
        };
        self.start(ctx, Task::Archive, review.args(false), None);
        self.archive = Some(review);
    }

    pub(super) fn archive_panel(&mut self, ctx: &Context) {
        let idle = self.ready();
        let Some(mut review) = self.archive.take() else {
            return;
        };
        let failed = !self.fault.is_empty();
        let mut back = idle && ctx.input(|i| i.key_pressed(Key::Escape));
        let mut run = None;
        let mut open = false;
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("archive_header")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    back |= theme::action(ui, "Back", idle, false);
                    ui.heading(if review.restore {
                        "Restore archive"
                    } else {
                        "Archive project"
                    });
                });
                if idle && !failed {
                    review.summary(ui);
                }
            });
        if idle {
            egui::TopBottomPanel::bottom("archive_actions")
                .frame(frame)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Check again").clicked() {
                            run = Some(false);
                        }
                        if failed {
                            return;
                        }
                        if review.restore && !review.can_write() {
                            open = theme::action(ui, "Open restored folder", true, true);
                        }
                        let label = if review.restore {
                            "Restore files"
                        } else if review.report["new_snapshot"] == true {
                            "Save snapshot"
                        } else {
                            "Copy missing files"
                        };
                        if review.can_write() && theme::action(ui, label, true, true) {
                            run = Some(true);
                        }
                    });
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            if !idle {
                ui.centered_and_justified(|ui| ui.spinner());
            } else if failed {
                ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                ui.label("Check again to reuse verified copies. Choose Back to change folders.");
            } else {
                review.list(ui);
            }
        });
        if back {
            self.fault.clear();
        } else if open {
            self.open(ctx, review.destination);
        } else {
            if let Some(write) = run {
                self.start(ctx, Task::Archive, review.args(write), None);
            }
            self.archive = Some(review);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Value {
        json!({"restore":false,"written":false,"plan":"reviewed","new_snapshot":true,
        "folder":"Example","archive":"Backup","transfer_bytes":1234,"existing_originals":1,
        "rows":[
            {"path":"1.jpg","kind":"original","state":"Unchanged","copy":false,"bytes":1000},
            {"path":"1.jpg.kehpt.json","kind":"edit","state":"Changed","copy":true,"bytes":1234},
            {"path":"2.jpg","kind":"original","state":"Earlier only","copy":false}
        ]})
    }

    #[test]
    fn only_reviewed_changes_can_be_written_and_tabs_reset_after_rescan() {
        let mut review = Review {
            source: "Example".into(),
            destination: "Backup".into(),
            ..Default::default()
        };
        assert!(!review.can_write());
        review.receive(report());
        assert!(review.can_write());
        assert_eq!(review.args(false), ["archive", "Example", "Backup"]);
        assert_eq!(
            review.args(true),
            ["archive", "Example", "Backup", "--write", "--expect", "reviewed"]
        );
        assert_eq!(review.transfer, [1]);
        assert_eq!(review.edits, [1]);
        assert_eq!(review.earlier, [2]);
        review.tab = 2;
        let mut newer = report();
        newer["new_snapshot"] = json!(false);
        newer["rows"] = json!([]);
        review.receive(newer);
        assert_eq!(review.tab, 0);
        assert!(!review.can_write());
        assert!(review.edits.is_empty() && review.earlier.is_empty());
        let mut written = report();
        written["written"] = json!(true);
        review.receive(written);
        assert!(!review.can_write());
        review.restore = true;
        review.receive(report());
        assert!(!review.can_write());
        assert_eq!(
            review.args(false),
            ["archive", "Example", "Backup", "--restore"]
        );
    }

    #[test]
    fn archive_review_fits_compact_and_wide_panels_without_starting_a_copy() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut review = Review::default();
        let mut value = report();
        value["archive"] = json!("a/very-long-location/".repeat(20));
        value["rows"][0]["path"] = json!("a-long-name-".repeat(100));
        review.receive(value);
        for width in [410., 820., 1480.] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 610.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    review.summary(ui);
                    review.list(ui);
                    assert!(ui.min_rect().width() <= available + 1.);
                });
            });
        }
        assert_eq!(review.report["written"], false);
    }
}
