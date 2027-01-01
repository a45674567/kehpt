//! Session clock corrections affect only capture order. Project dates stay intact.
mod drift;
mod saved;
use super::*;
use chrono::{NaiveDateTime, TimeDelta};
use drift::{Pair, Plan};
use std::collections::HashMap;

const LIMIT: i64 = 48 * 3600 * 1_000_000_000;
fn date(raw: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f").ok()
}

fn shift(raw: &str, nanos: i64) -> Option<String> {
    Some(
        date(raw)?
            .checked_add_signed(TimeDelta::nanoseconds(nanos))?
            .format("%Y-%m-%d %H:%M:%S%.f")
            .to_string(),
    )
}

// Parse fixed-point seconds without rounding two different captures together.
fn parse(input: &str) -> Option<i64> {
    let s = input.trim();
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || part.len() > 9
        || !part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let seconds = whole.parse::<i64>().ok()?;
    if seconds > LIMIT / 1_000_000_000 {
        return None;
    }
    let fraction = if part.is_empty() {
        0
    } else {
        part.parse::<i64>().ok()? * 10_i64.pow(9 - part.len() as u32)
    };
    let value = seconds * 1_000_000_000 + fraction;
    (value <= LIMIT).then_some(if s.starts_with('-') { -value } else { value })
}

fn seconds(n: i64) -> String {
    let sign = if n < 0 {
        "-"
    } else if n > 0 {
        "+"
    } else {
        ""
    };
    let magnitude = n.unsigned_abs();
    let n = format!(
        "{sign}{}.{:09}",
        magnitude / 1_000_000_000,
        magnitude % 1_000_000_000
    );
    n.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn folder(v: &Value) -> &str {
    string(v, "path")
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent)
}

#[derive(Default)]
pub(super) struct Clocks {
    models: Option<Vec<Option<String>>>,
    adjusted: HashMap<usize, (i64, String)>,
    dialog: Option<Dialog>,
    first: Option<Pair>,
    saved: saved::State,
}
impl Clocks {
    pub(super) fn invalidate(&mut self, i: usize) {
        self.first = None;
        self.adjusted.remove(&i);
        self.models = None;
    }
    pub(super) fn refresh(&mut self, times: &[Option<String>]) {
        self.models = None;
        self.first = None;
        self.adjusted.retain(|&i, (n, adjusted)| {
            if let Some(time) = times
                .get(i)
                .and_then(Option::as_deref)
                .and_then(|t| shift(t, *n))
            {
                *adjusted = time;
                true
            } else {
                false
            }
        });
    }
    pub(super) fn append(&mut self, i: usize, source: Option<usize>) {
        if let Some(model) = &mut self.models {
            if let Some(j) = source {
                model.push(model[j].clone());
            } else {
                self.models = None;
                self.first = None;
            }
        }
        if let Some(change) = source.and_then(|j| self.adjusted.get(&j)).cloned() {
            self.adjusted.insert(i, change);
        }
    }
    fn model(&self, i: usize) -> Option<&str> {
        self.models.as_ref()?.get(i)?.as_deref()
    }
}

impl Order {
    pub(in crate::darkroom) fn aligning(&self) -> bool {
        self.clocks.dialog.is_some() || self.clocks.saved.open()
    }

    pub(in crate::darkroom) fn aligned(&self, i: usize) -> Option<&str> {
        self.clocks.adjusted.get(&i).map(|(_, s)| s.as_str())
    }
    pub(super) fn timeline(&self, i: usize) -> Option<&str> {
        self.aligned(i).or_else(|| self.time(i))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Folder,
    Model,
    Original,
}

struct Dialog {
    target: usize,
    reference: Option<usize>,
    scope: Scope,
    members: Vec<usize>,
    existing: usize,
    missing: usize,
    offset: String,
    drift: bool,
}

impl Dialog {
    fn new(room: &Room, target: usize, reference: Option<usize>) -> Self {
        let clocks = &room.order.clocks;
        let reference = reference.filter(|&i| i != target && room.order.timeline(i).is_some());
        let scope = match reference {
            Some(i) if folder(&room.photos[i]) == folder(&room.photos[target]) => {
                if clocks.model(target).is_some() && clocks.model(target) != clocks.model(i) {
                    Scope::Model
                } else {
                    Scope::Original
                }
            }
            _ => Scope::Folder,
        };
        let mut dialog = Self {
            target,
            reference,
            scope: clocks.first.map_or(scope, |pair| pair.scope),
            drift: clocks.first.is_some(),
            members: vec![],
            missing: 0,
            existing: 0,
            offset: seconds(clocks.adjusted.get(&target).map_or(0, |p| p.0)),
        };
        dialog.collect(room);
        dialog
    }

    fn collect(&mut self, room: &Room) {
        let target = &room.photos[self.target];
        let clocks = &room.order.clocks;
        let model = clocks.model(self.target);
        self.existing = 0;
        self.missing = 0;
        self.members.clear();
        for (i, v) in room.photos.iter().enumerate() {
            let included = match self.scope {
                Scope::Folder => folder(v) == folder(target),
                Scope::Model => model.is_some() && model == clocks.model(i),
                Scope::Original => v["path"] == target["path"],
            };
            if included {
                if room.order.time(i).is_some() {
                    self.members.push(i);
                    self.existing += usize::from(clocks.adjusted.contains_key(&i));
                } else {
                    self.missing += 1;
                }
            }
        }
    }

    fn includes_reference(&self) -> bool {
        self.reference
            .is_some_and(|i| self.members.binary_search(&i).is_ok())
    }

    fn difference(&self, order: &Order) -> Option<i64> {
        let i = self.reference?;
        if self.includes_reference() {
            return None;
        }
        let delta = date(order.timeline(i)?)? - date(order.time(self.target)?)?;
        delta
            .num_nanoseconds()
            .filter(|n| (-LIMIT..=LIMIT).contains(n))
    }

    fn picture(&self, room: &mut Room, ui: &mut Ui, i: usize, reference: bool) {
        let row = &room.photos[i];
        let path = string(row, "path");
        ui.strong(if reference {
            "Pinned reference"
        } else {
            "Selected photo"
        });
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(
                ui.available_width(),
                (ui.ctx().screen_rect().height() * 0.22).clamp(84., 178.),
            ),
            egui::Sense::hover(),
        );
        room.pictures.stack_cover(ui, &room.root, i, row, rect);
        ui.add(egui::Label::new(base(path)).truncate())
            .on_hover_text(path);
        let time = if reference {
            room.order.timeline(i)
        } else {
            room.order.time(i)
        };
        ui.label(RichText::new(time.unwrap_or_default()).size(12.));
    }

    fn controls(&mut self, room: &mut Room, ui: &mut Ui) -> Option<bool> {
        ui.heading("Align camera clocks");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.drift, false, "Fixed offset");
            ui.selectable_value(&mut self.drift, true, "Clock drift");
            ui.weak("Session only until saved");
        });
        ui.add_space(6.);
        if let Some(i) = self.reference {
            ui.columns(2, |cols| {
                self.picture(room, &mut cols[0], i, true);
                self.picture(room, &mut cols[1], self.target, false);
            });
        } else {
            self.picture(room, ui, self.target, false);
            ui.weak("To match a shared moment, pin a reference with Shift+C, then select the other camera’s frame.");
        }
        ui.add_space(6.);
        let before = self.scope;
        let model = room.order.clocks.model(self.target);
        ui.horizontal_wrapped(|ui| {
            ui.strong("Apply to");
            ui.selectable_value(&mut self.scope, Scope::Folder, "Folder");
            ui.add_enabled_ui(model.is_some(), |ui| {
                ui.selectable_value(&mut self.scope, Scope::Model, "Camera model")
            })
            .response
            .on_disabled_hover_text("The selected file has no readable camera model.");
            ui.selectable_value(&mut self.scope, Scope::Original, "One original");
        });
        if before != self.scope {
            self.collect(room);
        }
        let target = &room.photos[self.target];
        let name = match self.scope {
            Scope::Folder => match folder(target) {
                "" => "Project root",
                p => p,
            },
            Scope::Model => model.unwrap_or_default(),
            Scope::Original => string(target, "path"),
        };
        ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate())
            .on_hover_text(name);
        ui.label(match self.scope {
            Scope::Folder => "All dated versions directly in this folder, including hidden photos.",
            Scope::Model => {
                "All dated versions from this model, including other bodies of the same model."
            }
            Scope::Original => "All dated versions of this file.",
        });
        let mut summary = crate::canvas::quantity(self.members.len(), "version");
        if self.existing > 0 {
            summary.push_str(&format!(
                "   ·   {} to replace",
                crate::canvas::quantity(self.existing, "offset")
            ));
        }
        if self.missing > 0 {
            summary.push_str(&format!("   ·   {} undated skipped", self.missing));
        }
        ui.label(RichText::new(summary).strong());
        ui.separator();
        if self.drift {
            return self.drift_controls(room, ui);
        }
        ui.horizontal_wrapped(|ui| {
            let label = ui.strong("Offset in seconds");
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.offset)
                    .desired_width(126.)
                    .char_limit(18),
            );
            field.labelled_by(label.id);
            if ui.button("Zero").clicked() {
                self.offset = "0".into();
            }
            if self.reference.is_some() {
                let diff = self.difference(&room.order);
                let button = egui::Button::new("Match reference");
                let match_time = ui
                    .add_enabled(diff.is_some(), button)
                    .on_disabled_hover_text("Select separate groups with times within 48 hours.");
                if let Some(n) = diff.filter(|_| match_time.clicked()) {
                    self.offset = seconds(n);
                }
            }
        });
        let value = parse(&self.offset);
        let preview = value.and_then(|n| shift(room.order.time(self.target)?, n));
        if self.includes_reference() {
            let note="This group includes the reference. Choose a smaller group or cancel and press Shift+U to unpin.";
            ui.colored_label(ui.visuals().error_fg_color, note);
        } else if let Some(new) = &preview {
            ui.label(format!("Aligned time   {new}"));
        } else {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "Enter seconds between −172800 and +172800, for example −1.25.",
            );
        }
        let mut result = None;
        ui.add_space(6.);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 34.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if theme::action(
                    ui,
                    "Apply offset",
                    !self.includes_reference()
                        && preview.is_some()
                        && (value != Some(0) || self.existing > 0),
                    true,
                ) {
                    result = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    result = Some(false);
                }
            },
        );
        result
    }
}

impl Room {
    pub(super) fn clock_choices(&mut self, ui: &mut Ui) {
        let enabled =
            self.ready() && !self.visible.is_empty() && self.order.time(self.active).is_some();
        let button = egui::Button::new("Align camera clocks…");
        let tip = "Read camera models and preview a time shift. Pin a matching photo with Shift+C first to measure the offset.";
        let action = ui
            .add_enabled(enabled, button)
            .on_hover_text(tip)
            .on_disabled_hover_text(
                "Select a photo with a capture time and wait for pending work to finish.",
            );
        if action.clicked() {
            if self.order.clocks.models.is_some() {
                self.order.clocks.dialog = Some(Dialog::new(self, self.active, self.reference));
            } else {
                self.scan_times(ui.ctx(), true);
            }
            ui.close_menu();
        }
        self.alignment_menu(ui);
        if !self.order.clocks.adjusted.is_empty()
            && ui
                .button("Reset all offsets")
                .on_hover_text("Clear session offsets. A saved alignment stays in the project.")
                .clicked()
        {
            self.order.clocks.adjusted.clear();
            self.order.clocks.first = None;
            self.set_order(Sort::Capture, self.order.reverse);
            self.message = "Restored recorded capture times".into();
            ui.close_menu();
        }
    }

    pub(in crate::darkroom) fn receive_models(
        &mut self,
        mut result: Value,
        target: usize,
        reference: Option<usize>,
    ) {
        let models = serde_json::from_value::<Vec<Option<String>>>(result["cameras"].take());
        let Ok(models) = models else {
            self.fault = "Couldn’t read camera models.".into();
            return;
        };
        if models.len() != self.photos.len() || self.order.time(target).is_none() {
            self.fault = "The project changed. Read capture times again.".into();
            return;
        }
        self.order.clocks.models = Some(models);
        self.order.clocks.dialog = Some(Dialog::new(self, target, reference));
    }

    fn apply_shift(&mut self, dialog: &Dialog) {
        if dialog.includes_reference() {
            return;
        }
        if dialog.drift {
            match dialog.plan(self) {
                Ok(Plan::Begin(first)) => {
                    self.order.clocks.first = Some(first);
                    self.message = "First pair saved for this session".into();
                }
                Ok(Plan::Finish(fit)) => {
                    self.apply_correction(
                        dialog,
                        |raw| Some(fit.offset(date(raw)?)),
                        "Clock drift corrected",
                    );
                }
                Err(reason) => self.fault = reason.into(),
            }
            return;
        }
        let Some(n) = parse(&dialog.offset) else {
            return;
        };
        let summary = if n == 0 {
            "Recorded times restored".into()
        } else {
            format!("{} s applied", seconds(n))
        };
        self.apply_correction(dialog, |_| Some(n), &summary);
    }

    // Calculate the entire set before committing any view changes.
    fn apply_correction(
        &mut self,
        dialog: &Dialog,
        offset: impl Fn(&str) -> Option<i64>,
        summary: &str,
    ) {
        let changes: Option<Vec<_>> = dialog
            .members
            .iter()
            .map(|&i| {
                let raw = self.order.time(i)?;
                let n = offset(raw)?;
                Some((i, n, shift(raw, n)?))
            })
            .collect();
        let Some(changes) = changes else {
            self.fault = "A capture date is out of range. No offsets changed.".into();
            return;
        };
        for (i, n, time) in changes {
            if n == 0 {
                self.order.clocks.adjusted.remove(&i);
            } else {
                self.order.clocks.adjusted.insert(i, (n, time));
            }
        }
        self.order.clocks.first = None;
        self.set_order(Sort::Capture, self.order.reverse);
        let count = crate::canvas::quantity(dialog.members.len(), "version");
        self.message = format!("{summary}  ·  {count}");
    }

    pub(in crate::darkroom) fn clock_panel(&mut self, ctx: &Context) {
        if self.order.clocks.saved.open() {
            self.alignment_panel(ctx);
            return;
        }
        let Some(mut dialog) = self.order.clocks.dialog.take() else {
            return;
        };
        let id = egui::Id::new("clock-alignment");
        let response = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(ctx.screen_rect().height()))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(18))
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 58.).clamp(260., 540.));
                let height = (ctx.screen_rect().height() - 64.).max(140.);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| dialog.controls(self, ui))
                    .inner
            });
        if response.inner == Some(true) {
            self.apply_shift(&dialog);
        } else if response.inner.is_none() && !response.should_close() {
            self.order.clocks.dialog = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shoot() -> Room {
        let mut r = Room {
            photos: vec![
                json!({"path":"A/ref.nef","id":"master"}),
                json!({"path":"B/time.nef","id":"master"}),
                json!({"path":"B/time.nef","id":"virtual"}),
                json!({"path":"B/next.nef","id":"master"}),
                json!({"path":"B/offline.nef","id":"master"}),
                json!({"path":"B/Nested/other.nef","id":"master"}),
                json!({"path":"A/same.nef","id":"master"}),
            ],
            cell: 235.,
            ..Default::default()
        };
        r.receive_times(json!({"times":[
            "2026-02-28 23:59:59.999999999","2026-03-01 00:00:01.125",
            "2026-03-01 00:00:01.125","2026-03-01 00:00:02.125",null,
            "2026-03-01 00:00:00","2026-03-01 00:00:00.200"
        ]}));
        r.select(1);
        r.receive_models(
            json!({"cameras":["Z","Z","Z","R",null,"Z","R"]}),
            1,
            Some(0),
        );
        r
    }
    #[test]
    fn decimal_offsets_are_precise_bounded_and_reversible() {
        for x in [0, -1, 10, -10_000_000, 123456789, -LIMIT, LIMIT] {
            assert_eq!(parse(&seconds(x)), Some(x));
        }
        for value in [
            "NaN",
            "inf",
            "-",
            "+-6",
            "1e1",
            "1.0.0",
            "172800.1",
            "-172801",
            "0.0000000001",
            "9223372036854775807",
        ] {
            assert_eq!(parse(value), None, "{value}");
        }
    }

    #[test]
    fn shared_moment_crosses_midnight_and_changes_only_dated_versions_in_exact_folder() {
        let mut r = shoot();
        let photos = r.photos.clone();
        let mut d = r.order.clocks.dialog.take().unwrap();
        assert!(d.scope == Scope::Folder);
        assert_eq!(d.members, [1, 2, 3]);
        assert_eq!(d.missing, 1);
        d.offset = seconds(d.difference(&r.order).unwrap());
        assert_eq!(d.offset, "-1.125000001");
        r.query = "time.nef".into();
        r.filter();
        r.delivery.plan = json!({"plan":"ready"});
        r.apply_shift(&d);
        assert!(r.delivery.plan.is_null());
        assert_eq!(r.visible, [1, 2]);
        assert_eq!(r.active, 1);
        assert_eq!(r.order.aligned(2), r.order.time(0));
        assert_eq!(r.order.aligned(3), Some("2026-03-01 00:00:00.999999999"));
        assert!(r.order.aligned(5).is_none());
        r.query.clear();
        r.filter();
        assert_eq!(r.visible, [0, 1, 2, 5, 6, 3, 4]);
        r.apply_shift(&d);
        assert_eq!(r.visible, [0, 1, 2, 5, 6, 3, 4]);
        r.set_order(Sort::Capture, true);
        assert_eq!(r.visible, [3, 6, 5, 0, 1, 2, 4]);
        d.offset = "0".into();
        r.apply_shift(&d);
        assert!(r.order.clocks.adjusted.is_empty());
        assert_eq!(r.photos, photos);
        assert!(r.pending.is_empty());
    }

    #[test]
    fn model_and_original_boundaries_protect_a_pinned_reference_and_new_copies() {
        let mut r = shoot();
        let mut d = Dialog::new(&r, 6, Some(0));
        assert!(d.scope == Scope::Model);
        assert_eq!(d.members, [3, 6]);
        d.offset = "-0.125".into();
        r.apply_shift(&d);
        let mut next = Dialog::new(&r, 1, Some(6));
        assert_eq!(next.difference(&r.order), Some(-1_050_000_000));
        next.scope = Scope::Original;
        next.collect(&r);
        assert_eq!(next.members, [1, 2]);
        next.offset = "1.25".into();
        r.apply_shift(&next);
        r.photos.push(r.photos[1].clone());
        r.filter();
        assert_eq!(r.order.aligned(7), Some("2026-03-01 00:00:02.375"));
        assert_eq!(r.order.clocks.model(7), Some("Z"));
        next.scope = Scope::Model;
        next.collect(&r);
        assert_eq!(next.existing, 3);
        next.reference = Some(0);
        assert!(next.difference(&r.order).is_none());
        r.apply_shift(&next);
        assert!(r.order.aligned(0).is_none());
        r.order.invalidate(1);
        assert!(r.order.aligned(1).is_none() && r.order.clocks.models.is_none());
        assert!(r.order.aligned(2).is_some());
    }

    #[test]
    fn escape_and_number_keys_in_preview_leave_review_and_dates_intact() {
        for dark in [true, false] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, dark);
            for width in [370., 760., 1300.] {
                let mut room = shoot();
                let original = room.photos.clone();
                let order = room.visible.clone();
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
                        room.show(ctx, false);
                    });
                    assert_eq!(room.order.clocks.dialog.is_none(), key == Some(Key::Escape));
                }
                assert_eq!(room.visible, order);
                assert_eq!(room.photos, original);
                assert!(room.pending.is_empty() && room.order.clocks.adjusted.is_empty());
            }
        }
    }
}
