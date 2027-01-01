//! Read-only preset compatibility view shared by migration and Develop.
use super::*;
use egui::ScrollArea;

fn issue(status: &str) -> bool {
    !matches!(status, "available" | "profile" | "duplicate")
}

fn summary(report: &Value) -> String {
    let counts = &report["counts"];
    let unavailable = ["unsupported", "invalid", "oversized", "unreadable"]
        .iter()
        .map(|s| val(counts, s))
        .sum::<i64>();
    format!(
        "{} usable  ·  {} partial  ·  {unavailable} unavailable",
        val(counts, "available"),
        val(counts, "partial")
    )
}

fn status(row: &Value) -> (&'static str, &'static str) {
    match string(row, "status") {
        "available" => (
            "Usable",
            "Kehpt can apply these controls. Compare the result with a Lightroom export.",
        ),
        "partial" => (
            "Partial",
            "Kehpt applies the mapped controls only. Check the photo before syncing.",
        ),
        "profile" => (
            "Profile",
            "The file is kept separately. It does not become a Develop preset.",
        ),
        "duplicate" => (
            "Duplicate",
            "Another preset has identical contents. Develop lists one copy.",
        ),
        "oversized" => ("Too large", "This file exceeds the 512 KiB preset limit."),
        "unreadable" => (
            "Unreadable",
            "Check file access and save a UTF-8 copy from the original application.",
        ),
        "unsupported" => (
            "Unsupported",
            "No supported adjustments remain. Preserve the original for use in Lightroom.",
        ),
        _ => (
            "Invalid",
            "Kehpt could not interpret this file safely. Try exporting a fresh Develop preset.",
        ),
    }
}

fn list(row: &Value, key: &str) -> String {
    row[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn button(ui: &mut Ui, report: &Value, review: &mut Option<Review>) {
    if items(report).is_empty() && val(report, "failedFolders") == 0 {
        return;
    }
    if ui
        .button("Review presets…")
        .on_hover_text(summary(report))
        .clicked()
    {
        *review = Some(Review::new(report));
    }
    let counts = &report["counts"];
    let issues = counts
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| issue(key))
        .filter_map(|(_, n)| n.as_u64())
        .sum::<u64>();
    if issues > 0 {
        ui.weak(format!("{issues} to check"));
    }
}

pub(super) struct Review {
    search: Vec<String>,
    query: String,
    only_issues: bool,
    visible: Vec<usize>,
    selected: Option<usize>,
    reset_scroll: bool,
    copied: bool,
}

fn items(report: &Value) -> &[Value] {
    report["items"].as_array().map_or(&[], Vec::as_slice)
}

impl Review {
    fn new(report: &Value) -> Self {
        let rows = items(report);
        let search = rows
            .iter()
            .map(|r| {
                let mut s = ["group", "name", "filename", "status"]
                    .map(|k| string(r, k))
                    .join("\n");
                for text in [
                    status(r).0.to_owned(),
                    list(r, "mapped"),
                    list(r, "skipped"),
                ] {
                    s.push('\n');
                    s.push_str(&text);
                }
                s.to_lowercase()
            })
            .collect();
        Self {
            search,
            query: String::new(),
            only_issues: false,
            visible: (0..rows.len()).collect(),
            selected: (!rows.is_empty()).then_some(0),
            reset_scroll: true,
            copied: false,
        }
    }
    fn filter(&mut self, rows: &[Value]) {
        let query = self.query.to_lowercase();
        let terms = library_index::terms(&query);
        self.visible = self
            .search
            .iter()
            .zip(rows)
            .enumerate()
            .filter_map(|(i, (s, row))| {
                ((!self.only_issues || issue(string(row, "status")))
                    && terms.iter().all(|term| s.contains(term)))
                .then_some(i)
            })
            .collect();
        self.selected = self.visible.first().copied();
        self.reset_scroll = true;
    }
    fn files(&mut self, ui: &mut Ui, rows: &[Value]) {
        let mut area = ScrollArea::vertical()
            .id_salt("preset-files")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_scroll) {
            area = area.vertical_scroll_offset(0.);
        }
        ui.spacing_mut().item_spacing.y = 3.;
        area.show_rows(ui, 34., self.visible.len(), |ui, range| {
            for pos in range {
                let i = self.visible[pos];
                let row = &rows[i];
                let title = format!("{}  ·  {}", status(row).0, string(row, "name"));
                let button = egui::Button::new(title)
                    .selected(self.selected == Some(i))
                    .truncate();
                if ui
                    .add_sized([ui.available_width(), 34.], button)
                    .on_hover_text(string(row, "filename"))
                    .clicked()
                {
                    self.selected = Some(i);
                }
            }
        });
    }
    fn details(&self, ui: &mut Ui, rows: &[Value]) {
        let Some(row) = self.selected.and_then(|i| rows.get(i)) else {
            ui.weak("No matches. Try another setting or clear the filter.");
            return;
        };
        ScrollArea::vertical()
            .id_salt(("preset-details", self.selected))
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.heading(string(row, "name"));
                ui.weak(format!(
                    "{}  /  {}",
                    string(row, "group"),
                    string(row, "filename")
                ));
                let (label, reason) = status(row);
                ui.strong(label);
                ui.label(reason);
                for (key, title) in [
                    ("skipped", "Skipped in Lightroom conversion"),
                    ("mapped", "Kehpt controls"),
                ] {
                    let values = list(row, key);
                    if !values.is_empty() {
                        section(ui, title);
                        ui.label(values);
                    }
                }
            });
    }
}

impl Room {
    pub(super) fn preset_review_panel(&mut self, ctx: &Context) {
        let Some(mut review) = self.preset_review.take() else {
            return;
        };
        let report = if self.migration.open {
            &self.migration.plan["presetReview"]
        } else {
            &self.info["presetReview"]
        };
        let rows = items(report);
        let mut back = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::TopBottomPanel::top("preset-summary")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(12),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    back |= ui.button("Back").clicked();
                    ui.heading("Lightroom presets");
                    ui.label(summary(report));
                });
                if val(report, "failedFolders") > 0 {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Some preset folders could not be read. Check file permissions.",
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut review.query)
                            .desired_width((ui.available_width() - 290.).clamp(170., 480.))
                            .hint_text("Name, group, file or setting"),
                    );
                    let issues = theme::check(ui, &mut review.only_issues, "Only issues");
                    if search.changed() || issues.changed() {
                        review.filter(rows);
                    }
                    ui.weak(format!("{} of {} files", review.visible.len(), rows.len()));
                });
            });
        egui::TopBottomPanel::bottom("preset-copy").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copy full report").clicked() {
                    ctx.copy_text(report.to_string());
                    review.copied = true;
                }
                if review.copied {
                    ui.strong("Copied");
                }
                ui.weak("Includes preset names, groups and filenames. Review before sharing.");
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.columns(2, |cols| {
                review.files(&mut cols[0], rows);
                review.details(&mut cols[1], rows);
            });
        });
        if !back {
            self.preset_review = Some(review);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_review_searches_skipped_and_mapped_controls_without_changing_a_plan() {
        let report = json!({"counts":{"partial":1,"unsupported":1,"profile":1,"duplicate":1,"available":1},"items":[
            {"name":"Dawn","group":"Film","filename":"01.xmp","status":"available","mapped":["texture"]},
            {"name":"Dawn","group":"Film","filename":"02.xmp","status":"partial","mapped":["texture"],"skipped":["CameraProfile"]},
            {"name":"Late shift","status":"unsupported","skipped":["LocalCorrections"]},
            {"name":"Other","status":"duplicate"},{"name":"Lens","status":"profile"}
        ]});
        let mut review = Review::new(&report);
        for (term, issues, expected) in [
            ("film texture", false, vec![0, 1]),
            ("FILM camera", true, vec![1]),
            ("\"Late shift\" local", false, vec![2]),
            ("02.xmp", false, vec![1]),
            ("", true, vec![1, 2]),
            ("absent", false, vec![]),
        ] {
            review.query = term.into();
            review.only_issues = issues;
            review.filter(items(&report));
            assert_eq!(review.visible, expected);
            assert_eq!(review.selected, expected.first().copied());
        }
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room {
            migration: Migration {
                open: true,
                plan: json!({"presetReview":report,"plan":"unchanged"}),
                ..Default::default()
            },
            ..Default::default()
        };
        let prior = room.migration.plan.clone();
        room.preset_review = Some(Review::new(&report));
        for key in [Key::Num5, Key::Escape] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640., 480.),
                    )),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    room.show(ctx, false);
                },
            );
        }
        assert!(room.preset_review.is_none() && room.pending.is_empty() && room.job.is_none());
        assert_eq!(room.migration.plan, prior);
    }
}
