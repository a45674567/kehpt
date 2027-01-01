//! Measure a steady change in offset from two photographer-confirmed pairs.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Pair {
    reference: usize,
    target: usize,
    pub(super) scope: Scope,
    when: NaiveDateTime,
    correction: i64,
}

pub(super) enum Plan {
    Begin(Pair),
    Finish(Fit),
}

pub(super) struct Fit {
    start: Pair,
    end: Pair,
    span: i64,
}

impl Fit {
    fn between(room: &Room, a: Pair, b: Pair) -> Result<Self, &'static str> {
        if a.scope != b.scope {
            return Err("Choose the same grouping as the first pair.");
        }
        let same_group = |i: usize, j: usize| {
            let clocks = &room.order.clocks;
            let same_model = clocks.model(i) == clocks.model(j);
            match a.scope {
                Scope::Model => same_model && clocks.model(i).is_some(),
                Scope::Folder => {
                    folder(&room.photos[i]) == folder(&room.photos[j])
                        && (same_model || clocks.model(i).is_none() || clocks.model(j).is_none())
                }
                Scope::Original => false,
            }
        };
        if !same_group(a.reference, b.reference) || !same_group(a.target, b.target) {
            return Err("Use the same two cameras and keep the same one as the reference.");
        }
        if room.photos[a.reference]["path"] == room.photos[b.reference]["path"]
            || room.photos[a.target]["path"] == room.photos[b.target]["path"]
        {
            return Err(
                "Pick two different originals for the second moment. Copies share the same clock.",
            );
        }
        let (start, end) = if a.when <= b.when { (a, b) } else { (b, a) };
        let span = (end.when - start.when)
            .num_nanoseconds()
            .ok_or("These capture dates are too far apart.")?;
        if span < 60_000_000_000 {
            return Err("Choose moments at least one minute apart.");
        }
        let change = end.correction - start.correction;
        if change == 0 {
            return Err(
                "Both moments need the same correction. Choose Fixed offset and Match reference.",
            );
        }
        if change.abs() > span / 100 {
            return Err("The clocks differ by more than 1% of the interval. Check the pairings or look for a clock reset.");
        }
        Ok(Self { start, end, span })
    }

    pub(super) fn offset(&self, when: NaiveDateTime) -> i64 {
        // Hold the nearest known offset beyond either measured point.
        if when <= self.start.when {
            return self.start.correction;
        }
        if when >= self.end.when {
            return self.end.correction;
        }
        // The interior interval fits i64 because the whole interval did.
        let elapsed = (when - self.start.when).num_nanoseconds().unwrap();
        let change = self.end.correction - self.start.correction;
        let numerator = i128::from(elapsed) * i128::from(change);
        let rounded = numerator + numerator.signum() * i128::from(self.span / 2);
        self.start.correction + (rounded / i128::from(self.span)) as i64
    }
}

impl Dialog {
    pub(super) fn plan(&self, room: &Room) -> Result<Plan, &'static str> {
        let reference = self
            .reference
            .ok_or("Pin a dated reference with Shift+C, then select the matching photo.")?;
        if self.scope == Scope::Original {
            return Err("Choose Folder or Camera model to align a sequence of photos.");
        }
        if self.includes_reference() {
            return Err(
                "The pinned reference is in this group. Choose two separate folders or models.",
            );
        }
        if self.scope == Scope::Model && room.order.clocks.model(reference).is_none() {
            return Err("The reference has no camera model. Use separate folders.");
        }
        let pair = Pair {
            reference,
            target: self.target,
            scope: self.scope,
            when: room
                .order
                .time(self.target)
                .and_then(date)
                .ok_or("Choose a photo with a valid capture time.")?,
            correction: self
                .difference(&room.order)
                .ok_or("The two photos must be within 48 hours of each other.")?,
        };
        match room.order.clocks.first {
            None => Ok(Plan::Begin(pair)),
            Some(first) => Fit::between(room, first, pair).map(Plan::Finish),
        }
    }

    pub(super) fn drift_controls(&self, room: &Room, ui: &mut Ui) -> Option<bool> {
        let plan = self.plan(room);
        let title = if room.order.clocks.first.is_some() {
            "Apply drift correction"
        } else {
            "Remember first pair"
        };
        if let Some(first) = room.order.clocks.first {
            let names = [first.reference, first.target].map(|i| string(&room.photos[i], "path"));
            let label = format!("First pair   {}  ·  {}", base(names[0]), base(names[1]));
            ui.add(egui::Label::new(label).truncate())
                .on_hover_text(names.join("\n"));
        }
        match &plan {
            Ok(Plan::Begin(pair)) => {
                ui.strong(format!("First offset   {} s", seconds(pair.correction)));
                ui.label("Match a second moment at least a minute away to measure drift. The order stays unchanged until you apply.");
            }
            Ok(Plan::Finish(fit)) => {
                ui.strong(format!(
                    "Earlier   {} s     ·     Later   {} s",
                    seconds(fit.start.correction),
                    seconds(fit.end.correction)
                ));
                let ppm =
                    (fit.end.correction - fit.start.correction) as f64 * 1e6 / fit.span as f64;
                ui.label(format!(
                    "Correction changes by {ppm:+.1} parts per million over {:.1} minutes.",
                    fit.span as f64 / 60e9
                ));
                ui.label("Times between the matches shift gradually. Photos outside that interval use the nearest offset.");
            }
            Err(reason) => {
                ui.colored_label(ui.visuals().error_fg_color, *reason);
            }
        }
        ui.add_space(6.);
        let mut action = None;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), 34.),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                if theme::action(ui, title, plan.is_ok(), true) {
                    action = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    action = Some(false);
                }
            },
        );
        action
    }
}

impl Order {
    pub(in crate::darkroom) fn matching_drift(&self) -> bool {
        self.clocks.first.is_some()
    }
}

impl Room {
    pub(in crate::darkroom) fn drift_bar(&mut self, ui: &mut Ui) {
        let Some(first) = self.order.clocks.first else {
            return;
        };
        let reference = self.reference.filter(|&i| {
            i != first.reference && i != self.active && self.order.timeline(i).is_some()
        });
        let ready = reference.is_some()
            && self.active != first.target
            && !self.visible.is_empty()
            && self.order.time(self.active).is_some()
            && self.ready()
            && self.sort_available();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Clock drift  ·  2 of 2");
            ui.label(if reference.is_none() {
                "Pin another moment with Shift+C."
            } else {
                "Select its match on the other camera."
            });
            if theme::action(ui, "Review pair…", ready, true) {
                self.order.clocks.dialog = Some(Dialog::new(self, self.active, reference));
            }
            if ui.button("Discard first pair").clicked() {
                self.order.clocks.first = None;
                self.message = "First pair discarded".into();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shoot() -> Room {
        let mut room = Room {
            photos: [
                "A/open.jpg",
                "B/open.jpg",
                "B/middle.jpg",
                "B/close.jpg",
                "A/close.jpg",
                "B/before.jpg",
                "B/after.jpg",
                "B/unknown.jpg",
                "B/middle.jpg",
                "C/other.jpg",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, path)| json!({"id":i.to_string(),"path":path}))
            .collect(),
            cell: 210.,
            ..Default::default()
        };
        room.receive_times(json!({"times":[
            "2026-02-28 23:59:59","2026-03-01 00:00:01","2026-03-01 00:10:01",
            "2026-03-01 00:20:01","2026-03-01 00:19:58.880","2026-02-28 23:00:00",
            "2026-03-01 03:00:00",null,"2026-03-01 00:10:01","2026-03-01 01:00:00"
        ]}));
        room.order.clocks.models = Some(
            ["Z", "R", "R", "R", "Z", "R", "R", "R", "R", "T"]
                .into_iter()
                .map(|model| Some(model.into()))
                .collect(),
        );
        room
    }
    fn remember(room: &mut Room, reference: usize, target: usize, scope: Scope) {
        let mut dialog = Dialog::new(room, target, Some(reference));
        dialog.drift = true;
        dialog.scope = scope;
        dialog.collect(room);
        let original = room.visible.clone();
        room.apply_shift(&dialog);
        assert!(room.order.matching_drift());
        assert_eq!(room.visible, original);
    }

    #[test]
    fn two_moments_in_either_order_align_every_version_and_hold_endpoints() {
        for (a, b, c, d, scope) in [(0, 1, 4, 3, Scope::Folder), (4, 3, 0, 1, Scope::Model)] {
            let mut r = shoot();
            let originals = r.photos.clone();
            r.select(2);
            r.delivery.plan = json!({"plan":"ready"});
            remember(&mut r, a, b, scope);
            assert!(r.delivery.plan.is_object());
            let dialog = Dialog::new(&r, d, Some(c));
            assert!(dialog.drift && dialog.scope == scope);
            r.apply_shift(&dialog);
            assert!(!r.order.matching_drift());
            assert!(r.delivery.plan.is_null());
            assert_eq!(r.order.aligned(1), r.order.time(0));
            assert_eq!(r.order.aligned(3), r.order.time(4));
            assert_eq!(r.order.aligned(2), Some("2026-03-01 00:09:58.940"));
            assert_eq!(r.order.aligned(8), r.order.aligned(2));
            assert_eq!(r.order.aligned(5), Some("2026-02-28 22:59:58"));
            assert_eq!(r.order.aligned(6), Some("2026-03-01 02:59:57.880"));
            for i in [0, 4, 7, 9] {
                assert!(r.order.aligned(i).is_none());
            }
            assert_eq!(r.active, 2);
            assert_eq!(r.visible, [5, 0, 1, 2, 8, 3, 4, 9, 6, 7]);
            r.set_order(Sort::Capture, true);
            assert_eq!(r.visible, [6, 9, 3, 4, 2, 8, 0, 1, 5, 7]);
            assert_eq!(r.photos, originals);
            assert!(r.pending.is_empty());
        }
    }

    #[test]
    fn nanosecond_rounding_is_symmetric_and_products_do_not_overflow() {
        let r = shoot();
        let when = date("2000-01-01 00:00:00").unwrap();
        let start = Pair {
            target: 1,
            reference: 0,
            scope: Scope::Folder,
            when,
            correction: 0,
        };
        for change in [1, -1, LIMIT, -LIMIT] {
            let end = Pair {
                target: 3,
                reference: 4,
                when: when + TimeDelta::days(20000),
                correction: change,
                ..start
            };
            let fit = Fit::between(&r, start, end).unwrap();
            assert_eq!(
                fit.offset(when + TimeDelta::days(10000)),
                (change + change.signum()) / 2
            );
        }
    }

    #[test]
    fn unrelated_or_ambiguous_pairs_never_modify_a_previous_alignment() {
        let mut r = shoot();
        let mut fixed = Dialog::new(&r, 1, None);
        fixed.offset = "0.125".into();
        r.apply_shift(&fixed);
        let before = r.order.clocks.adjusted.clone();
        remember(&mut r, 0, 1, Scope::Folder);
        for (target, reference) in [
            (1, Some(4)),
            (3, Some(0)),
            (9, Some(4)),
            (3, Some(2)),
            (3, None),
            (2, Some(4)),
        ] {
            let dialog = Dialog::new(&r, target, reference);
            assert!(dialog.plan(&r).is_err());
            r.apply_shift(&dialog);
            assert!(r.order.matching_drift());
            assert_eq!(r.order.clocks.adjusted, before);
        }
        r.order.invalidate(0);
        assert!(!r.order.matching_drift());
    }

    #[test]
    fn rejects_short_spans_clock_jumps_and_identical_offsets() {
        let r = shoot();
        let when = date("2026-01-01 01:00:00").unwrap();
        let start = Pair {
            target: 1,
            reference: 0,
            scope: Scope::Folder,
            when,
            correction: 0,
        };
        for (span, correction) in [
            (0, 1),
            (59, 1),
            (60, 0),
            (100, 1_000_000_001),
            (60, -61_000_000_000),
        ] {
            let end = Pair {
                target: 3,
                reference: 4,
                when: when + TimeDelta::seconds(span),
                correction,
                ..start
            };
            assert!(Fit::between(&r, start, end).is_err());
        }
    }

    #[test]
    fn cancelling_a_second_pair_keeps_the_first_and_never_changes_the_grid() {
        for dark in [false, true] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, dark);
            for width in [370., 1280.] {
                let mut r = shoot();
                let original = r.visible.clone();
                remember(&mut r, 0, 1, Scope::Folder);
                r.order.clocks.dialog = Some(Dialog::new(&r, 3, Some(4)));
                for escape in [false, false, true] {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 520.),
                        )),
                        events: if escape {
                            vec![egui::Event::Key {
                                key: Key::Escape,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: egui::Modifiers::NONE,
                            }]
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::TopBottomPanel::top("drift").show(ctx, |ui| {
                            let width = ui.available_width();
                            r.drift_bar(ui);
                            assert!(ui.min_size().x <= width + 1.);
                        });
                        r.clock_panel(ctx);
                    });
                }
                assert!(!r.order.aligning() && r.order.matching_drift());
                assert_eq!(r.visible, original);
                assert!(r.order.clocks.adjusted.is_empty());
            }
        }
    }
}
