//! Sort only view indices. Save queues, histories and preview caches use project indices.
use super::*;
use std::cmp::Ordering;
mod clocks;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Project,
    Name,
    Capture,
    Rating,
}

impl Sort {
    fn title(self) -> &'static str {
        match self {
            Self::Project => "Project order",
            Self::Name => "Filename",
            Self::Capture => "Capture time",
            Self::Rating => "Rating",
        }
    }
}

#[derive(Default)]
pub(super) struct Order {
    sort: Sort,
    reverse: bool,
    times: Option<Vec<Option<String>>>,
    clocks: clocks::Clocks,
    // Avoid natural string comparisons on every search keystroke.
    ranks: Vec<usize>,
}

// Compare arbitrarily long camera sequence numbers without parsing integers.
fn natural(mut a: &[u8], mut b: &[u8]) -> Ordering {
    fn number(s: &[u8]) -> (&[u8], &[u8]) {
        let end = s
            .iter()
            .position(|x| !x.is_ascii_digit())
            .unwrap_or(s.len());
        let start = s[..end].iter().position(|&x| x != b'0').unwrap_or(end);
        (&s[start..end], &s[end..])
    }
    while let (Some(&x), Some(&y)) = (a.first(), b.first()) {
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (l, rest_a) = number(a);
            let (r, rest_b) = number(b);
            let cmp = l.len().cmp(&r.len()).then_with(|| l.cmp(r));
            if cmp != Ordering::Equal {
                return cmp;
            }
            a = rest_a;
            b = rest_b;
        } else if x != y {
            return x.cmp(&y);
        } else {
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}

impl Order {
    pub(super) fn time(&self, i: usize) -> Option<&str> {
        self.times.as_ref()?.get(i)?.as_deref()
    }

    pub(super) fn invalidate(&mut self, i: usize) {
        self.clocks.invalidate(i);
        if let Some(time) = self.times.as_mut().and_then(|v| v.get_mut(i)) {
            *time = None;
        }
        self.ranks.clear();
    }

    pub(super) fn prepare(&mut self, photos: &[Value]) {
        if let Some(times) = &mut self.times {
            // A new virtual copy inherits its original's clock. A newly imported
            // file is undated until the photographer requests another scan.
            while times.len() < photos.len() {
                let i = times.len();
                let same = photos[..i].iter().position(|v| {
                    ["path", "time", "stamp"]
                        .iter()
                        .all(|&k| v[k] == photos[i][k])
                });
                self.clocks.append(i, same);
                times.push(same.and_then(|j| times[j].clone()));
            }
        }
        if self.ranks.len() == photos.len() || !matches!(self.sort, Sort::Name | Sort::Capture) {
            return;
        }
        let mut indices: Vec<_> = (0..photos.len()).collect();
        if self.sort == Sort::Name {
            let names: Vec<_> = photos
                .iter()
                .map(|v| base(string(v, "path")).to_lowercase())
                .collect();
            indices.sort_unstable_by(|&a, &b| {
                self.direction(natural(names[a].as_bytes(), names[b].as_bytes()))
                    .then(a.cmp(&b))
            });
        } else {
            indices.sort_unstable_by(|&a, &b| {
                match (self.timeline(a), self.timeline(b)) {
                    (Some(x), Some(y)) => self.direction(x.cmp(y)),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    _ => Ordering::Equal,
                }
                .then(a.cmp(&b))
            });
        }
        self.ranks.resize(indices.len(), 0);
        for (rank, i) in indices.into_iter().enumerate() {
            self.ranks[i] = rank;
        }
    }

    fn direction(&self, cmp: Ordering) -> Ordering {
        if self.reverse {
            cmp.reverse()
        } else {
            cmp
        }
    }

    pub(super) fn compare(&self, index: &library_index::Index, a: usize, b: usize) -> Ordering {
        match self.sort {
            Sort::Project => self.direction(a.cmp(&b)),
            Sort::Rating => self
                .direction(index.stars(b).cmp(&index.stars(a)))
                .then(a.cmp(&b)),
            Sort::Name | Sort::Capture => self.ranks.get(a).cmp(&self.ranks.get(b)).then(a.cmp(&b)),
        }
    }
}

impl Room {
    pub(super) fn sort_available(&self) -> bool {
        !matches!(self.source, Source::Stack(_) | Source::Burst(_))
    }
    pub(super) fn custom_order(&self) -> bool {
        self.sort_available() && (self.order.reverse || self.order.sort != Sort::Project)
    }
    pub(super) fn rating_order(&self) -> bool {
        self.sort_available() && self.order.sort == Sort::Rating
    }
    fn set_order(&mut self, sort: Sort, reverse: bool) {
        self.order.sort = sort;
        self.order.reverse = reverse;
        self.order.ranks.clear();
        self.filter();
    }
    fn scan_times(&mut self, ctx: &Context, cameras: bool) {
        if !self.ready() {
            return;
        }
        let data = self
            .photos
            .iter()
            .map(|v| json!([v["path"], v["stamp"], v["time"].as_str()]))
            .collect();
        let mut args = vec!["capture-times".into(), self.root.clone()];
        let task = if cameras {
            args.push("--cameras".into());
            Task::CameraModels(self.active, self.reference)
        } else {
            Task::CaptureTimes
        };
        self.start(ctx, task, args, Some(Value::Array(data)));
    }
    pub(super) fn receive_times(&mut self, mut result: Value) {
        let Ok(times) = serde_json::from_value::<Vec<Option<String>>>(result["times"].take())
        else {
            self.fault = "Couldn’t read capture times. The photo order is unchanged.".into();
            return;
        };
        if times.len() != self.photos.len() {
            self.fault = "The project changed during the scan. Choose Capture time again.".into();
            return;
        }
        let reverse = self.order.sort == Sort::Capture && self.order.reverse;
        let found = times.iter().flatten().count();
        self.message = format!(
            "Found capture times for {found} of {} versions",
            times.len()
        );
        self.read_alignment_status(result["alignment"].take());
        self.order.clocks.refresh(&times);
        self.order.times = Some(times);
        self.set_order(Sort::Capture, reverse);
    }

    pub(super) fn sort_menu(&mut self, ui: &mut Ui, grid: bool) {
        if !self.sort_available() {
            return;
        }
        let sort = self.order.sort;
        let descending = self.order.reverse ^ (sort == Sort::Rating);
        let title = if grid {
            format!("{}  {}", sort.title(), if descending { "↓" } else { "↑" })
        } else {
            "Sort photos".into()
        };
        let scanning = matches!(
            self.job.as_ref().map(|j| &j.kind),
            Some(
                Task::CaptureTimes
                    | Task::CameraModels(..)
                    | Task::CheckAlignment
                    | Task::SaveAlignment
                    | Task::RemoveAlignment
            )
        );
        ui.add_enabled_ui(!scanning, |ui| {
            ui.menu_button(title, |ui| self.sort_choices(ui))
                .response
                .on_hover_text("Sort photos");
        });
    }

    fn sort_choices(&mut self, ui: &mut Ui) {
        ui.set_min_width(170.);
        let sort = self.order.sort;
        for key in [Sort::Project, Sort::Capture, Sort::Name, Sort::Rating] {
            let scan = key == Sort::Capture && self.order.times.is_none();
            let mut response = ui
                .add_enabled_ui(!scan || self.ready(), |ui| {
                    ui.selectable_label(sort == key, key.title())
                })
                .inner;
            if key == Sort::Capture {
                let tip="Use project dates first. Read missing dates from camera files. Undated photos stay at the end.";
                response = response
                    .on_hover_text(tip)
                    .on_disabled_hover_text("Wait for the current job or save to finish.");
            }
            if response.clicked() {
                if scan {
                    self.scan_times(ui.ctx(), false);
                } else if sort != key {
                    self.set_order(key, false);
                }
                ui.close_menu();
            }
        }
        ui.separator();
        let mut reverse = self.order.reverse;
        if ui.checkbox(&mut reverse, "Reverse order").changed() {
            self.set_order(sort, reverse);
            ui.close_menu();
        }
        if sort == Sort::Capture {
            self.clock_choices(ui);
        }
        if sort == Sort::Capture
            && ui
                .add_enabled(self.ready(), egui::Button::new("Read times again"))
                .clicked()
        {
            self.scan_times(ui.ctx(), false);
            ui.close_menu();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shoot() -> Room {
        let mut room = Room {
            photos: vec![
                json!({"path":"A/shot10.NEF","id":"master","star":4,"stack":17,"position":2}),
                json!({"path":"A/shot10.NEF","id":"copy","star":3,"stack":17,"position":1}),
                json!({"path":"B/SHOT2.nef","id":"master","star":5}),
                json!({"path":"C/shot3.nef","id":"master","star":0}),
                json!({"path":"D/shot1.nef","id":"master","star":3}),
            ],
            ..Default::default()
        };
        room.filter();
        room
    }
    fn check(r: &Room, want: &[usize]) {
        assert_eq!(r.visible, want);
        for (pos, &i) in want.iter().enumerate() {
            assert_eq!(r.visible_position(i), Ok(pos));
        }
    }

    #[test]
    fn natural_filenames_preserve_versions_stack_order_and_selection() {
        let mut r = shoot();
        let originals = r.photos.clone();
        r.delivery.plan = json!({"plan":"checked"});
        r.select(1);
        r.set_order(Sort::Name, false);
        check(&r, &[4, 2, 3, 0, 1]);
        assert_eq!(r.active, 1);
        assert!(r.delivery.plan.is_null());
        r.open_stack(17, 0);
        check(&r, &[1, 0]);
        assert!(!r.sort_available());
        r.leave_group();
        assert_eq!(r.active, 1);
        check(&r, &[4, 2, 3, 0, 1]);
        r.set_order(Sort::Name, true);
        check(&r, &[0, 1, 3, 2, 4]);
        r.query = "SHOT1".into();
        r.filter();
        check(&r, &[0, 1, 4]);
        r.set_order(Sort::Project, true);
        check(&r, &[4, 1, 0]);
        assert_eq!(r.photos, originals);
        assert!(r.pending.is_empty());
        assert_eq!(
            natural(
                b"f000000000000000000000000000000009",
                b"f10000000000000000000000000"
            ),
            Ordering::Less
        );
    }

    #[test]
    fn undated_last_in_both_directions_and_failed_scan_keeps_order() {
        let mut r = shoot();
        r.receive_times(json!({"times":["10","10",null,"09",null]}));
        check(&r, &[3, 0, 1, 2, 4]);
        assert_eq!(r.message, "Found capture times for 3 of 5 versions");
        r.set_order(Sort::Capture, true);
        check(&r, &[0, 1, 3, 2, 4]);
        r.receive_times(json!({"times":["12"]}));
        assert!(!r.fault.is_empty());
        check(&r, &[0, 1, 3, 2, 4]);
        r.photos.push(r.photos[0].clone());
        r.filter();
        check(&r, &[0, 1, 5, 3, 2, 4]);
        r.order.invalidate(0);
        r.filter();
        check(&r, &[1, 5, 3, 0, 2, 4]);
        r.set_order(Sort::Project, false);
        check(&r, &[0, 1, 2, 3, 4, 5]);
        assert!(r.pending.is_empty());
    }

    #[test]
    fn rating_changes_move_only_that_version_and_auto_advance_uses_previous_neighbour() {
        let mut r = shoot();
        r.auto = true;
        r.set_order(Sort::Rating, false);
        check(&r, &[2, 0, 1, 4, 3]);
        r.decision("star", json!(1));
        check(&r, &[2, 1, 4, 0, 3]);
        assert_eq!(r.active, 1);
        r.undo_action(false);
        check(&r, &[2, 0, 1, 4, 3]);
        assert_eq!(r.active, 0);
        r.undo_action(true);
        check(&r, &[2, 1, 4, 0, 3]);
        r.set_order(Sort::Rating, true);
        check(&r, &[3, 0, 1, 4, 2]);
        r.filters = Filters::at_least(3);
        r.filter();
        r.decision("star", json!(0));
        check(&r, &[4, 2]);
        assert_eq!(r.active, 4);
        r.undo_action(false);
        check(&r, &[1, 4, 2]);
        assert_eq!(r.active, 1);
        r.view = View::Compare;
        r.reference = Some(4);
        r.decision("star", json!(5));
        check(&r, &[4, 1, 2]);
        assert_eq!(r.active, 2);
    }

    #[test]
    fn compact_and_wide_sort_choices_fit_both_palettes() {
        for dark in [true, false] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, dark);
            let mut room = shoot();
            room.receive_times(json!({"times":[null,null,null,null,null]}));
            for width in [240., 480., 1200.] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 520.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            room.sort_menu(ui, true);
                            room.sort_choices(ui);
                            assert!(ui.min_size().x <= available + 1.);
                        });
                    },
                );
            }
        }
    }
}
