//! Decision history spans the open shoot. Develop has its own per-version
//! adjustment history, so undoing a pick never rolls back a render setting.
use super::*;

const LIMIT: usize = 200;

struct Mark {
    index: usize,
    path: String,
    version: String,
    key: &'static str,
    previous: Option<Value>,
    next: Value,
}

#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Mark>,
    redo: VecDeque<Mark>,
}

impl History {
    fn stacks(&mut self, redo: bool) -> (&mut VecDeque<Mark>, &mut VecDeque<Mark>) {
        if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        }
    }

    pub(super) fn resolve(&mut self, index: usize, copy: Option<(usize, &Value)>) {
        for stack in [&mut self.undo, &mut self.redo] {
            stack.retain_mut(|step| {
                if step.index != index {
                    return true;
                }
                let Some((i, local)) = copy else { return false };
                step.index = i;
                step.version = string(local, "id").to_owned();
                true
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
        let row = &mut self.photos[i];
        if row[key] != value {
            let history = &mut self.review_history;
            if history.undo.len() == LIMIT {
                history.undo.pop_front();
            }
            history.undo.push_back(Mark {
                index: i,
                path: string(row, "path").to_owned(),
                version: string(row, "id").to_owned(),
                key,
                previous: row.get(key).cloned(),
                next: value.clone(),
            });
            history.redo.clear();
            row[key] = value;
            self.dirty();
            self.refilter_decision(i);
        }
        if self.auto && self.active == i {
            self.step(1)
        }
    }

    fn reviewed_mark(&self, redo: bool) -> Option<&Mark> {
        if !self.can_mark() {
            return None;
        }
        let history = &self.review_history;
        let step = if redo {
            history.redo.back()?
        } else {
            history.undo.back()?
        };
        let row = self.photos.get(step.index)?;
        let expected = if redo {
            step.previous.as_ref()
        } else {
            Some(&step.next)
        };
        (row["legacy"] != true
            && string(row, "path") == step.path
            && string(row, "id") == step.version
            && row.get(step.key) == expected)
            .then_some(step)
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
        let Some(step) = self.reviewed_mark(redo) else {
            return (false, format!("{verb} decision"));
        };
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
        let Some(step) = self.reviewed_mark(redo) else {
            return;
        };
        let i = step.index;
        let (from, to) = self.review_history.stacks(redo);
        let step = from.pop_back().unwrap();
        let value = if redo {
            Some(&step.next)
        } else {
            step.previous.as_ref()
        };
        if let Some(value) = value {
            self.photos[i][step.key] = value.clone();
        } else {
            self.photos[i].as_object_mut().unwrap().remove(step.key);
        }
        to.push_back(step);
        self.dirty_version(i);
        self.refilter_decision(i);
        // A filter may have hidden the affected frame, even the last one.
        // Leave unrelated results and the user's search intact.
        let visible = self.visible.binary_search(&i).is_ok();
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
        r.min_star = 4;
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
