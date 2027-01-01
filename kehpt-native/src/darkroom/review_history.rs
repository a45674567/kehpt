//! Decision history spans the open shoot. Develop has its own per-version
//! adjustment history, so undoing a pick never rolls back a render setting.
use super::*;

const LIMIT: usize = 200;

pub(super) struct Mark {
    index: usize,
    path: String,
    version: String,
    key: &'static str,
    previous: Option<Value>,
    next: Value,
}

impl Mark {
    fn new(index: usize, row: &Value, key: &'static str, next: Value) -> Self {
        Self {
            index,
            path: string(row, "path").to_owned(),
            version: string(row, "id").to_owned(),
            key,
            previous: row.get(key).cloned(),
            next,
        }
    }

    pub(super) fn clear_reject(index: usize, row: &Value) -> Self {
        Self::new(index, row, "flag", json!(0))
    }

    fn matches(&self, photos: &[Value], redo: bool) -> bool {
        let expected = if redo {
            self.previous.as_ref()
        } else {
            Some(&self.next)
        };
        photos.get(self.index).is_some_and(|row| {
            row["legacy"] != true
                && string(row, "path") == self.path
                && string(row, "id") == self.version
                && row.get(self.key) == expected
        })
    }
}

// A review is one undo step, including when it spans more than LIMIT versions.
type Step = Vec<Mark>;

#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Step>,
    redo: VecDeque<Step>,
}

impl History {
    fn record(&mut self, step: Step) {
        self.redo.clear();
        // Keep the latest action intact but bound the cost of repeated large reviews.
        let mut total = self.undo.iter().map(Vec::len).sum::<usize>() + step.len();
        while self.undo.len() >= LIMIT || total > 20_000 {
            let Some(oldest) = self.undo.pop_front() else {
                break;
            };
            total -= oldest.len();
        }
        self.undo.push_back(step);
    }

    fn stacks(&mut self, redo: bool) -> (&mut VecDeque<Step>, &mut VecDeque<Step>) {
        if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        }
    }

    pub(super) fn resolve(&mut self, index: usize, copy: Option<(usize, &Value)>) {
        for stack in [&mut self.undo, &mut self.redo] {
            stack.retain_mut(|step| {
                step.retain_mut(|mark| {
                    if mark.index != index {
                        return true;
                    }
                    let Some((i, local)) = copy else { return false };
                    mark.index = i;
                    mark.version = string(local, "id").to_owned();
                    true
                });
                !step.is_empty()
            });
        }
    }
}

impl Room {
    pub(super) fn reviewing(&self) -> bool {
        matches!(self.module, Module::Library | Module::Cull)
    }

    fn can_mark(&self) -> bool {
        !self.blocked
            && !self.sync.running()
            && self.job.as_ref().is_none_or(|job| {
                !matches!(
                    job.kind,
                    Task::Suggest
                        | Task::Open
                        | Task::Restored(_)
                        | Task::Reconnected(_)
                        | Task::DecisionsSaved(_)
                        | Task::Copy
                )
            })
    }

    pub(super) fn can_decide(&self) -> bool {
        self.can_mark()
            && !self.visible.is_empty()
            && !self.is_reference(self.active)
            && self.photos[self.active]["legacy"] != true
    }

    pub(super) fn decision(&mut self, key: &'static str, value: Value) {
        if !self.can_decide() {
            return;
        }
        let i = self.active;
        // A rating can move the active photo before auto-advance runs.
        let advance = self.auto.then(|| self.step_target(1)).flatten();
        let row = &mut self.photos[i];
        if row[key] != value {
            self.review_history
                .record(vec![Mark::new(i, row, key, value.clone())]);
            row[key] = value;
            self.dirty();
            self.refilter_decision(i);
        }
        if let Some(next) = advance.filter(|_| self.active == i) {
            self.select(next);
        }
    }

    fn reviewed_step(&self, redo: bool) -> Option<&Step> {
        if !self.can_mark() {
            return None;
        }
        let history = &self.review_history;
        let step = if redo {
            history.redo.back()?
        } else {
            history.undo.back()?
        };
        // The toolbar is drawn every frame. Validate the entire set on replay.
        (step.len() > 1 || step[0].matches(&self.photos, redo)).then_some(step)
    }

    pub(super) fn clear_rejects(&mut self, step: Vec<Mark>) {
        if !self.ready()
            || self.source != Source::Rejected
            || step.is_empty()
            || !step.iter().all(|mark| {
                mark.key == "flag"
                    && mark.previous.as_ref().and_then(Value::as_i64) == Some(-1)
                    && mark.next == 0
                    && self.reference != Some(mark.index)
                    && self.visible_position(mark.index).is_ok()
                    && mark.matches(&self.photos, true)
            })
        {
            self.fault = "The selection changed. Review rejected photos again.".into();
            return;
        }
        let n = step.len();
        self.apply_marks(&step, true);
        self.review_history.record(step);
        self.message = format!(
            "Cleared {}  ·  Undo available",
            crate::canvas::quantity(n, "reject flag")
        );
    }

    fn apply_marks(&mut self, step: &[Mark], redo: bool) {
        for mark in step {
            let row = &mut self.photos[mark.index];
            if let Some(value) = if redo {
                Some(&mark.next)
            } else {
                mark.previous.as_ref()
            } {
                row[mark.key] = value.clone();
            } else {
                row.as_object_mut().unwrap().remove(mark.key);
            }
        }
        if let [mark] = step {
            self.dirty_version(mark.index);
            self.refilter_decision(mark.index);
        } else {
            // Rebuild the filtered view once. Removing individual entries and
            // scanning the pending queue per photo would both be quadratic.
            self.delivery.invalidate();
            self.last_change = Some(Instant::now());
            let mut queued: std::collections::HashSet<_> = self.pending.iter().copied().collect();
            for mark in step {
                let i = mark.index;
                self.index.replace(i, &self.photos[i]);
                if queued.insert(i) {
                    self.pending.push_back(i);
                }
            }
            self.filter();
        }
    }

    pub(super) fn history_action(&self, redo: bool) -> (bool, String) {
        let verb = if redo { "Redo" } else { "Undo" };
        if !self.reviewing() {
            let stack = if redo { &self.redo } else { &self.changes };
            return (
                stack.iter().any(|(i, _)| *i == self.active),
                format!("{verb} adjustment"),
            );
        }
        let Some(step) = self.reviewed_step(redo) else {
            return (false, format!("{verb} decision"));
        };
        if step.len() > 1 {
            return (true, format!("{verb} clearing {} reject flags", step.len()));
        }
        let step = &step[0];
        let field = match step.key {
            "star" => "rating",
            "label" => "colour label",
            _ => "flag",
        };
        let name = string(&self.photos[step.index], "name");
        (true, format!("{verb} {field}  ·  {}  ·  {name}", step.path))
    }

    pub(super) fn undo_action(&mut self, redo: bool) {
        if !self.reviewing() {
            self.undo(redo);
            return;
        }
        let Some(step) = self.reviewed_step(redo) else {
            return;
        };
        if !step.iter().all(|mark| mark.matches(&self.photos, redo)) {
            self.fault = "A reviewed version changed. No flags were changed.".into();
            return;
        }
        let i = step[0].index;
        let n = step.len();
        let step = self.review_history.stacks(redo).0.pop_back().unwrap();
        self.apply_marks(&step, redo);
        self.review_history.stacks(redo).1.push_back(step);
        if n > 1 {
            let verb = if redo { "Cleared" } else { "Restored" };
            self.message = format!("{verb} {n} reject flags");
            return;
        }
        // A filter may have hidden the affected frame, even the last one.
        // Leave unrelated results and the user's search intact.
        let visible = self.visible_position(i).is_ok();
        if visible && !self.is_reference(i) {
            self.select(i);
        }
        self.ensure_candidate();
        let verb = if redo { "Redid" } else { "Undid" };
        let outside = if visible {
            ""
        } else {
            "  ·  Outside current results"
        };
        self.message = format!(
            "{verb} decision  ·  {}{outside}",
            string(&self.photos[i], "path")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shoot() -> Room {
        let mut r = Room {
            module: Module::Cull,
            auto: true,
            photos: vec![
                json!({"path":"A/01.nef","id":"master","name":"Original","settings":{},"star":4,"flag":1,"label":"Green"}),
                json!({"path":"A/01.nef","id":"local-1","name":"Mono","settings":{"look":"mono"},"star":4,"flag":1,"label":"Green"}),
                json!({"path":"B/01.nef","id":"master","name":"Original","settings":{},"star":5,"flag":1,"label":"Green"}),
            ],
            ..Default::default()
        };
        r.filter();
        r
    }

    #[test]
    fn undo_and_redo_keep_search_membership_sorted_and_never_advance_twice() {
        let mut r = shoot();
        r.query = "green".into();
        r.source = Source::Picked;
        r.filters = Filters::at_least(4);
        r.filter();
        let original = r.photos.clone();
        r.select(1);
        r.decision("star", json!(1));
        assert_eq!(r.active, 2);
        r.decision("flag", json!(-1));
        assert_eq!(r.active, 0);
        r.decision("label", json!("Red"));
        assert!(r.visible.is_empty());
        assert_eq!(r.pending, [1, 2, 0]);
        for (i, visible) in [(0, vec![0]), (2, vec![0, 2]), (1, vec![0, 1, 2])] {
            r.undo_action(false);
            assert_eq!(r.active, i);
            assert_eq!(r.visible, visible);
        }
        assert_eq!(r.photos, original);
        assert!(r.history_action(true).1.contains("Mono"));
        for visible in [vec![0, 2], vec![0], vec![]] {
            r.undo_action(true);
            assert_eq!(r.visible, visible);
            r.filter();
            assert_eq!(r.visible, visible);
        }
        assert_eq!(r.pending, [1, 2, 0]);
        assert_eq!(r.query, "green");
        assert_eq!(r.photos[1]["settings"], original[1]["settings"]);
    }

    #[test]
    fn auto_advance_can_be_undone_after_save_and_a_new_choice_branches_history() {
        let mut r = shoot();
        r.decision("flag", json!(-1));
        assert_eq!(r.active, 1);
        r.pending.clear();
        r.photos[0]["revision"] = json!("saved");
        r.select_module(Module::Library);
        r.undo_action(false);
        assert_eq!(r.active, 0);
        assert_eq!(r.pending, [0]);
        assert_eq!(r.photos[0]["flag"], 1);
        r.decision("star", json!(4)); // same rating advances without discarding redo
        assert_eq!(r.active, 1);
        assert!(r.history_action(true).0);
        r.decision("star", json!(3));
        assert!(!r.history_action(true).0);
        r.select_module(Module::Develop);
        r.adjust(json!({"exposure":1.0}));
        r.undo_action(false);
        assert_eq!(r.photos[2]["settings"], json!({}));
        assert_eq!(r.photos[1]["star"], 3);
        r.select_module(Module::Cull);
        r.undo_action(false);
        assert_eq!(r.active, 1);
        assert_eq!(r.photos[1]["star"], 4);
        assert_eq!(r.redo.len(), 1);
    }

    #[test]
    fn review_history_follows_the_local_copy_or_is_discarded_with_it() {
        for both in [true, false] {
            let mut r = shoot();
            r.decision("flag", json!(-1));
            r.decision("label", json!("Blue"));
            r.undo_action(false);
            let disk = json!({"id":"master","path":"A/01.nef","flag":-1,"star":2});
            let mut local = r.photos[0].clone();
            local["id"] = json!("copy");
            r.accept_save(
                0,
                json!({"disk":disk,"local":local,"resolved":if both {"both"} else {"disk"}}),
            );
            assert_eq!(r.history_action(false).0, both);
            if both {
                r.undo_action(false);
                assert_eq!(r.active, 3);
                assert_eq!(r.photos[3]["flag"], 1);
                r.undo_action(true);
            }
            r.undo_action(true);
            assert_eq!(r.photos[1]["label"], "Blue");
            assert_eq!(r.photos[0], disk);
        }
    }

    #[test]
    fn changed_or_protected_rows_are_never_replayed() {
        let mut r = shoot();
        r.decision("star", json!(1));
        r.pending.clear();
        for (key, value) in [
            ("star", json!(3)),
            ("path", json!("other.nef")),
            ("id", json!("other")),
            ("legacy", json!(true)),
        ] {
            let original = r.photos[0].clone();
            r.photos[0][key] = value;
            let before = r.photos.clone();
            r.undo_action(false);
            assert_eq!(r.photos, before);
            assert!(r.pending.is_empty());
            r.photos[0] = original;
        }
        r.blocked = true;
        r.undo_action(false);
        assert!(r.pending.is_empty());
    }
}
