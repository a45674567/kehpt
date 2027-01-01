//! Saved corrections are opt-in. The engine verifies every original before
//! returning indices for the current open project. Existing edits never enter the request.
use super::*;

#[derive(Default)]
pub(super) struct State {
    revision: String,
    count: usize,
    panel: Option<Panel>,
}

enum Panel {
    Manage,
    Replace,
    Remove,
    Restore(HashMap<usize, (i64, String)>),
}

impl State {
    pub(super) fn open(&self) -> bool {
        self.panel.is_some()
    }

    fn status(result: &Value) -> Self {
        let revision = string(result, "revision");
        let Some(count) = result["count"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
        else {
            return Self::default();
        };
        if !(count == 0 && revision == "absent"
            || count > 0 && revision.len() == 64 && revision.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Self::default();
        }
        Self {
            revision: revision.into(),
            count,
            panel: None,
        }
    }
}

impl Room {
    pub(in crate::darkroom::ordering) fn read_alignment_status(&mut self, result: Value) {
        let status = State::status(&result);
        if status.count > 0 {
            self.message = "Saved alignment available in Capture time".into();
        }
        self.order.clocks.saved = status;
    }

    pub(super) fn alignment_menu(&mut self, ui: &mut Ui) {
        let saved = &self.order.clocks.saved;
        if saved.revision.is_empty() {
            ui.add_enabled(false,egui::Button::new("Alignment unavailable"))
                .on_disabled_hover_text("The project alignment could not be read safely. Check the project folder and read times again.");
            return;
        }
        if saved.count == 0 && self.order.clocks.adjusted.is_empty() {
            return;
        }
        let title = if saved.count == 0 {
            "Save alignment…"
        } else {
            "Saved alignment…"
        };
        let idle = self.ready() && !self.order.matching_drift();
        if ui
            .add_enabled(idle, egui::Button::new(title))
            .on_disabled_hover_text("Finish the current job or clock measurement first.")
            .clicked()
        {
            self.order.clocks.saved.panel = Some(Panel::Manage);
            ui.close_menu();
        }
    }

    fn clock_request(&self, save: bool) -> Value {
        let rows = self
            .photos
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let offset = if save {
                    self.order.clocks.adjusted.get(&i)?.0
                } else {
                    0
                };
                Some(json!([
                    v["path"],
                    v["id"],
                    v["stamp"],
                    self.order.time(i),
                    offset
                ]))
            })
            .collect();
        Value::Array(rows)
    }

    fn start_alignment(&mut self, ctx: &Context, task: Task) {
        if !self.ready() {
            return;
        }
        let mut args = vec![
            "clock-alignment".into(),
            self.root.clone(),
            "--expect".into(),
            self.order.clocks.saved.revision.clone(),
        ];
        let input = match task {
            Task::SaveAlignment => {
                args.push("--save".into());
                Some(self.clock_request(true))
            }
            Task::RemoveAlignment => {
                args.push("--remove".into());
                None
            }
            _ => Some(self.clock_request(false)),
        };
        self.start(ctx, task, args, input);
    }

    pub(in crate::darkroom) fn alignment_written(&mut self, result: Value) {
        self.read_alignment_status(result);
        let saved = &self.order.clocks.saved;
        self.message = if saved.revision.is_empty() {
            "Read capture times again to check the saved alignment".into()
        } else if saved.count == 0 {
            "Saved alignment removed".into()
        } else {
            format!(
                "Saved corrections for {}",
                crate::canvas::quantity(saved.count, "version")
            )
        };
    }

    fn verified_offsets(&self, mut result: Value) -> Option<HashMap<usize, (i64, String)>> {
        let total = result["total"].as_u64()?;
        if total != self.order.clocks.saved.count as u64 {
            return None;
        }
        let rows = serde_json::from_value::<Vec<(usize, i64)>>(result["matches"].take()).ok()?;
        if rows.len() as u64 > total {
            return None;
        }
        let mut offsets = HashMap::new();
        for (i, n) in rows {
            if n == 0 || !(-LIMIT..=LIMIT).contains(&n) || offsets.contains_key(&i) {
                return None;
            }
            offsets.insert(i, (n, shift(self.order.time(i)?, n)?));
        }
        Some(offsets)
    }

    pub(in crate::darkroom) fn review_alignment(&mut self, result: Value) {
        if let Some(verified) = self.verified_offsets(result) {
            self.order.clocks.saved.panel = Some(Panel::Restore(verified));
        } else {
            self.fault = "Couldn’t verify this alignment. Read capture times again.".into();
        }
    }

    fn restore_verified(&mut self, offsets: HashMap<usize, (i64, String)>) {
        if offsets.is_empty() {
            return;
        }
        let count = crate::canvas::quantity(offsets.len(), "version");
        self.order.clocks.adjusted.extend(offsets);
        self.set_order(Sort::Capture, self.order.reverse);
        self.message = format!("Restored corrections for {count}");
    }

    pub(super) fn alignment_panel(&mut self, ctx: &Context) {
        let Some(panel) = self.order.clocks.saved.panel.take() else {
            return;
        };
        let count = self.order.clocks.saved.count;
        let current = self.order.clocks.adjusted.len();
        let modal = egui::Modal::new(egui::Id::new("saved-clock-alignment"))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(18))
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 60.).clamp(246., 426.));
                ui.heading("Project alignment");
                ui.label(format!("{count} saved   ·   {current} in this session"));
                ui.separator();
                panel.controls(ui, count, current)
            });
        if modal.should_close() {
            return;
        }
        match modal.inner {
            Action::Cancel => (),
            Action::Start(task) => self.start_alignment(ctx, task),
            Action::Restore => {
                if let Panel::Restore(offsets) = panel {
                    self.restore_verified(offsets);
                }
            }
            Action::Confirm(next) => self.order.clocks.saved.panel = Some(next),
            Action::Wait => self.order.clocks.saved.panel = Some(panel),
        }
    }
}

enum Action {
    Wait,
    Cancel,
    Confirm(Panel),
    Start(Task),
    Restore,
}

impl Panel {
    fn controls(&self, ui: &mut Ui, count: usize, current: usize) -> Action {
        match self {
            Self::Manage => {
                ui.label("Kehpt verifies the originals before saving or restoring. Reading large RAW files can take a while.");
                ui.label("Only capture order changes. Original dates and photo edits stay intact.");
                if count > 0 && theme::action(ui, "Check saved alignment", true, true) {
                    return Action::Start(Task::CheckAlignment);
                }
                ui.horizontal_wrapped(|ui| {
                    if current > 0 && theme::action(ui, "Save to project", true, count == 0) {
                        return if count > 0 {
                            Action::Confirm(Self::Replace)
                        } else {
                            Action::Start(Task::SaveAlignment)
                        };
                    }
                    if count > 0 && ui.button("Remove saved…").clicked() {
                        return Action::Confirm(Self::Remove);
                    }
                    if ui.button("Close").clicked() {
                        return Action::Cancel;
                    }
                    Action::Wait
                })
                .inner
            }
            Self::Replace | Self::Remove => {
                let (warning, button, task) = if matches!(self, Self::Remove) {
                    ("Remove all saved clock corrections from this folder? Your current session will stay as it is.", "Remove saved alignment", Task::RemoveAlignment)
                } else {
                    ("Replace all saved corrections with this session’s offsets? This also replaces corrections for unavailable versions.", "Replace saved alignment", Task::SaveAlignment)
                };
                ui.label(warning);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Cancel").clicked() {
                        return Action::Cancel;
                    }
                    if ui
                        .button(egui::RichText::new(button).color(ui.visuals().error_fg_color))
                        .clicked()
                    {
                        return Action::Start(task);
                    }
                    Action::Wait
                })
                .inner
            }
            Self::Restore(changes) => {
                let matched = changes.len();
                ui.strong(format!(
                    "{} verified   ·   {} skipped",
                    matched,
                    count - matched
                ));
                if matched == 0 {
                    ui.label(
                        "No matching versions. Check the original files, paths and capture times.",
                    );
                } else {
                    ui.label("Only verified versions receive saved offsets. Other session corrections stay unchanged.");
                    if matched < count {
                        ui.label("Skipped versions are missing, renamed or changed.");
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Cancel").clicked() {
                        return Action::Cancel;
                    }
                    if theme::action(ui, "Restore verified", matched > 0, true) {
                        return Action::Restore;
                    }
                    Action::Wait
                })
                .inner
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Room {
        let mut room = Room {
            photos: vec![
                json!({"path":"A/a.nef","id":"master","stamp":[5,1],"settings":{"contrast":2}}),
                json!({"path":"B/b.nef","id":"master","stamp":[7,2],"star":4}),
                json!({"path":"B/b.nef","id":"copy","stamp":[7,2]}),
                json!({"path":"B/undated.nef","id":"master","stamp":[2,5]}),
            ],
            cell: 235.,
            ..Default::default()
        };
        room.receive_times(json!({
            "times":["2026-03-01 00:00:00","2026-03-01 00:00:01","2026-03-01 00:00:01",null],
            "alignment":{"count":2,"revision":"1".repeat(64)}
        }));
        room.select(1);
        room
    }

    #[test]
    fn restore_requires_confirmation_keeps_unrelated_changes_and_preserves_edits() {
        let mut r = project();
        let photos = r.photos.clone();
        r.set_order(Sort::Capture, true);
        r.order
            .clocks
            .adjusted
            .insert(0, (1, "2026-03-01 00:00:00.000000001".into()));
        let data = r.clock_request(true);
        assert_eq!(
            data,
            json!([["A/a.nef", "master", [5, 1], "2026-03-01 00:00:00", 1]])
        );
        let data = r.clock_request(false);
        assert_eq!(data.as_array().unwrap().len(), 4);
        assert_eq!(
            data[2],
            json!(["B/b.nef", "copy", [7, 2], "2026-03-01 00:00:01", 0])
        );
        assert_eq!(data[3][3], Value::Null);
        r.delivery.plan = json!({"plan":"prepared"});
        r.review_alignment(json!({"matches":[[1,-2_000_000_000i64]],"total":2}));
        assert_eq!(r.visible, [1, 2, 0, 3]);
        assert!(!r.delivery.plan.is_null());
        assert!(r.order.aligned(1).is_none());
        let Some(Panel::Restore(offsets)) = r.order.clocks.saved.panel.take() else {
            panic!()
        };
        r.restore_verified(offsets);
        assert_eq!(r.visible, [2, 0, 1, 3]);
        assert_eq!(r.active, 1);
        assert_eq!(r.order.aligned(1), Some("2026-02-28 23:59:59"));
        assert_eq!(r.order.aligned(0), Some("2026-03-01 00:00:00.000000001"));
        assert!(r.order.aligned(2).is_none());
        assert!(r.delivery.plan.is_null());
        r.alignment_written(json!({"revision":"absent","count":0}));
        assert_eq!(r.order.clocks.saved.count, 0);
        assert_eq!(r.order.clocks.adjusted.len(), 2);
        assert_eq!(r.photos, photos);
        assert!(r.pending.is_empty());
    }

    #[test]
    fn bad_or_unavailable_records_cannot_modify_session_offsets() {
        let mut r = project();
        for matches in [
            json!([[5, 1]]),
            json!([[3, 1]]),
            json!([[0, 0]]),
            json!([[0, LIMIT + 1]]),
            json!([[0, 1], [0, 2]]),
            json!([[0, 1], [1, 2], [2, 3]]),
        ] {
            r.review_alignment(json!({"matches":matches,"total":2}));
            assert!(!r.order.aligning() && !r.fault.is_empty());
        }
        assert!(r
            .verified_offsets(json!({"matches":[[1,1]],"total":1}))
            .is_none());
        assert!(r
            .verified_offsets(json!({"matches":[],"total":2}))
            .unwrap()
            .is_empty());
        for status in [
            Value::Null,
            json!({"revision":"absent","count":2}),
            json!({"count":0,"revision":"f".repeat(64)}),
        ] {
            r.read_alignment_status(status);
            assert!(r.order.clocks.saved.revision.is_empty());
        }
        assert!(r.order.clocks.adjusted.is_empty());
    }

    #[test]
    fn keyboard_cancellation_never_starts_a_job_or_edits_a_photo() {
        for (width, dark) in [(350., true), (720., false), (1280., true)] {
            let ctx = Context::default();
            theme::install(&ctx);
            theme::appearance(&ctx, dark);
            ctx.style_mut(|s| {
                s.visuals.override_text_color = Some(if dark {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::BLACK
                })
            });
            let mut r = project();
            let original = r.photos.clone();
            for panel in [
                Panel::Manage,
                Panel::Replace,
                Panel::Remove,
                Panel::Restore(HashMap::new()),
            ] {
                r.order.clocks.saved.panel = Some(panel);
                for key in [None, None, Some(Key::Num5), Some(Key::Escape)] {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 540.),
                        )),
                        events: key
                            .into_iter()
                            .map(|key| egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: egui::Modifiers::NONE,
                            })
                            .collect(),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        r.show(ctx, false);
                    });
                    assert_eq!(r.order.aligning(), key != Some(Key::Escape));
                }
                assert!(r.pending.is_empty() && r.job.is_none());
                assert_eq!(r.photos, original);
            }
        }
    }
}
