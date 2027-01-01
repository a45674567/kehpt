//! Compare review effort at several keep rates without changing any decision.
use super::*;

#[derive(Debug, PartialEq)]
pub(super) enum Action {
    Stay,
    Back,
    Use(u8),
}

fn coverage(ui: &mut Ui, row: &Value, saved: i64, width: f32) {
    let found = val(&row["shortlist"], "kept");
    let extra = val(&row["extra"], "kept");
    ui.horizontal(|ui| {
        if width > 0. {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 9.), egui::Sense::hover());
            let bar = |n: i64| {
                egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(width * n as f32 / saved.max(1) as f32, rect.height()),
                )
            };
            ui.painter().rect_filled(rect, 2., theme::line(ui));
            ui.painter()
                .rect_filled(bar(found + extra), 2., theme::sub(ui));
            ui.painter().rect_filled(bar(found), 2., theme::success(ui));
        }
        ui.label(format!("{found} + {extra}"));
    })
    .response
    .on_hover_text(format!(
        "{found} saved keepers on the shortlist and {extra} more in Second Look"
    ));
}

fn table(ui: &mut Ui, summary: &Value, selected: &mut usize) {
    let rows = summary["targets"].as_array().unwrap();
    let saved = val(&summary["originals"], "kept");
    let width = ui.available_width();
    let bar = if width < 690. {
        0.
    } else {
        (width - 590.).min(280.)
    };
    let gap = ((width - 425. - bar) / 5.).clamp(8., 36.);
    let old = *selected;
    ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
            *selected = selected.saturating_sub(1);
        }
        if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
            *selected = (*selected + 1).min(rows.len() - 1);
        }
    });
    egui::Grid::new("keep_rate_table")
        .num_columns(6)
        .striped(true)
        .spacing(egui::vec2(gap, 6.))
        .min_row_height(25.)
        .show(ui, |ui| {
            for title in [
                "Target",
                "Shortlist",
                "Extra",
                "Keepers found",
                "Missed",
                "Rejects",
            ] {
                ui.strong(title);
            }
            ui.end_row();
            for (i, row) in rows.iter().enumerate() {
                let rate = rate_of(row);
                let button = ui.radio_value(selected, i, format!("{rate}%"));
                if old != *selected && i == *selected {
                    button.request_focus();
                    button.scroll_to_me(None);
                }
                ui.label(val(&row["shortlist"], "total").to_string());
                ui.label(val(&row["extra"], "total").to_string());
                coverage(ui, row, saved, bar);
                ui.label(val(row, "missed").to_string());
                ui.label(count(row, "rejected").to_string());
                ui.end_row();
            }
        });
}

fn count(row: &Value, key: &str) -> i64 {
    val(&row["shortlist"], key) + val(&row["extra"], key)
}

fn difference(row: &Value, current: &Value) -> String {
    let delta = |key| count(row, key) - count(current, key);
    format!(
        "Compared with {}%   ·   Frames {:+}   ·   Keepers {:+}   ·   Rejects {:+}",
        rate_of(current),
        delta("total"),
        delta("kept"),
        delta("rejected")
    )
}

fn rate_of(row: &Value) -> u8 {
    row["target"].as_f64().unwrap_or_default() as u8
}

pub(super) fn show(ctx: &Context, summary: &Value, selected: &mut usize) -> Action {
    let mut action = Action::Stay;
    let saved = val(&summary["originals"], "kept");
    let current = rate_of(summary);
    let frame = egui::Frame::new()
        .inner_margin(14)
        .fill(ctx.style().visuals.panel_fill);
    egui::TopBottomPanel::top("target_title")
        .frame(frame)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Back to saved picks").clicked()
                    || ctx.input(|i| i.key_pressed(Key::Escape))
                {
                    action = Action::Back;
                }
                ui.heading("Compare targets");
                ui.label(format!("Current target  {current}%"));
            });
            ui.label(format!(
                "{} originals  ·  {saved} saved keepers  ·  {} without a decision",
                val(&summary["originals"], "total"),
                val(&summary["originals"], "unlabelled")
            ));
        });
    egui::TopBottomPanel::bottom("target_choice")
        .frame(frame)
        .show(ctx, |ui| {
            let row = &summary["targets"][*selected];
            let rate = rate_of(row);
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "Review {} frames to find {} of {saved} keepers",
                    count(row, "total"),
                    count(row, "kept")
                ));
                if theme::action(
                    ui,
                    &format!("Use {rate}% in Cull"),
                    rate != current && (1..=100).contains(&rate),
                    true,
                ) && action == Action::Stay
                {
                    action = Action::Use(rate);
                }
            });
            if rate != current {
                ui.label(difference(row, summary));
            }
            ui.weak("Only the target changes. Run Suggest picks to update the queues.");
        });
    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        let width = ui.available_width().min(960.);
        egui::ScrollArea::both().show(ui, |ui| {
            ui.set_max_width(width);
            table(ui, summary, selected);
            ui.add_space(10.);
            ui.label("Keepers found shows the shortlist plus extra keepers in Second Look.");
            ui.label("Rejects counts saved rejects across both queues.");
            ui.weak("The ranking ignores saved decisions. Keeping brackets together can change the shortlist size.");
        });
    });
    action
}

#[test]
fn change_in_workload_includes_unlabelled_photos_and_extra_review() {
    let current = json!({"target":25,"shortlist":{"total":20,"kept":10,"rejected":3},"extra":{"total":4,"kept":2,"rejected":2}});
    let next = json!({"target":30,"shortlist":{"total":25,"kept":12,"rejected":3},"extra":{"total":3,"kept":1,"rejected":1}});
    assert_eq!(
        difference(&next, &current),
        "Compared with 25%   ·   Frames +4   ·   Keepers +1   ·   Rejects -1"
    );
}
