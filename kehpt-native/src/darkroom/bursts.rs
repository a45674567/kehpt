//! Burst membership is fixed by an accepted analysis. Filtered queues and
//! pinned comparisons are temporary views, independent of saved decisions.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Index {
    order: Vec<i64>,
    positions: HashMap<i64, usize>,
    groups: HashMap<i64, Vec<usize>>,
}

impl Index {
    pub(super) fn new(rows: &HashMap<usize, Value>) -> Self {
        // Analysis order and group IDs can differ from the filmstrip order.
        let mut groups = HashMap::<i64, Vec<usize>>::new();
        for (&i, row) in rows {
            if let Some(id) = row["group"].as_i64() {
                groups.entry(id).or_default().push(i);
            }
        }
        groups.retain(|_, frames| frames.len() > 1);
        for frames in groups.values_mut() {
            frames.sort_unstable();
        }
        let mut order: Vec<_> = groups.keys().copied().collect();
        order.sort_unstable_by_key(|id| groups[id][0]);
        let positions = order.iter().enumerate().map(|(i, &id)| (id, i)).collect();
        Self {
            order,
            positions,
            groups,
        }
    }

    pub(super) fn members(&self, group: i64) -> &[usize] {
        self.groups.get(&group).map_or(&[], Vec::as_slice)
    }
}

pub(super) struct Queue {
    source: Source,
    query: String,
    filters: Filters,
    view: View,
    active: usize,
}

impl Room {
    pub(super) fn is_reference(&self, i: usize) -> bool {
        self.view == View::Compare && !self.variation_queue() && self.reference == Some(i)
    }

    pub(super) fn ensure_candidate(&mut self) {
        if self.view != View::Compare {
            return;
        }
        self.before = false;
        if self.is_reference(self.active) {
            if let Ok(pos) = self.visible_position(self.active) {
                self.select(self.visible[(pos + 1) % self.visible.len()]);
            }
        }
    }

    pub(super) fn clear_reference(&mut self) {
        if self.variation_queue() {
            return;
        }
        if self.reference.take().is_some() && self.view == View::Compare {
            self.view = View::Loupe;
        }
    }

    pub(super) fn reference_controls(&mut self, ui: &mut Ui) {
        if self.variation_queue() {
            if self.reference.is_some() {
                ui.weak("Your pinned reference resumes outside Variations.");
            }
            return;
        }
        if let Some(i) = self.reference {
            let v = &self.photos[i];
            let path = string(v, "path");
            let version = string(v, "name");
            ui.add(egui::Label::new(format!("Reference  ·  {}", base(path))).truncate())
                .on_hover_text(format!("{path}\n{version}"));
            if self.is_reference(self.active) {
                ui.weak(
                    "Only the reference matches. Change filters or clear the reference to rate it.",
                );
            }
        }
        ui.horizontal_wrapped(|ui| {
            let pin = if self.reference.is_some() {
                "Replace reference"
            } else {
                "Pin as reference"
            };
            if ui
                .add_enabled(self.reference != Some(self.active), egui::Button::new(pin))
                .on_hover_text("Shift+C   Keep this photo on the left in Compare")
                .clicked()
            {
                self.pin_reference();
            }
            if self.reference.is_some()
                && ui
                    .button("Clear")
                    .on_hover_text("Shift+U   Clear reference")
                    .clicked()
            {
                self.clear_reference();
            }
        });
    }

    // Switching between temporary groups preserves the last ungrouped view.
    pub(super) fn remember_queue(&mut self) {
        if !matches!(self.source, Source::Burst(_) | Source::Stack(_)) {
            self.group_return = Some(Queue {
                source: std::mem::take(&mut self.source),
                query: std::mem::take(&mut self.query),
                filters: self.filters,
                view: self.view,
                active: self.active,
            });
        }
    }

    pub(super) fn enter_bursts(&mut self) {
        self.remember_queue();
        self.before = false;
        self.view = if self.reference.is_some() {
            View::Compare
        } else {
            View::Survey
        };
    }

    pub(super) fn leave_group(&mut self) {
        let Some(queue) = self.group_return.take() else {
            return;
        };
        self.source = queue.source;
        self.query = queue.query;
        self.filters = queue.filters;
        self.view = queue.view;
        self.before = false;
        self.select(queue.active);
        self.filter();
    }

    fn burst_position(&self) -> Option<usize> {
        let Source::Burst(id) = self.source else {
            return None;
        };
        self.assisted.bursts.positions.get(&id).copied()
    }

    pub(super) fn browse_burst(&mut self, delta: isize) {
        let index = &self.assisted.bursts;
        let pos = if let Some(pos) = self.burst_position() {
            let Some(next) = pos.checked_add_signed(delta) else {
                return;
            };
            next
        } else {
            self.assisted
                .group(self.active)
                .and_then(|id| index.positions.get(&id).copied())
                .unwrap_or_default()
        };
        if let Some(&id) = index.order.get(pos) {
            self.review_set(Source::Burst(id));
        }
    }

    pub(super) fn burst_controls(&mut self, ui: &mut Ui) {
        let count = self.assisted.bursts.order.len();
        if count == 0 {
            return;
        }
        if let Some(pos) = self.burst_position() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let prev = ui
                    .add_enabled_ui(pos > 0, |ui| {
                        icons::button(ui, icons::Icon::Back, "Previous burst   [", false, 26.)
                    })
                    .inner;
                let next = ui
                    .add_enabled_ui(pos + 1 < count, |ui| {
                        icons::button(ui, icons::Icon::Forward, "Next burst   ]", false, 26.)
                    })
                    .inner;
                let label = format!("Burst {} of {count}", pos + 1);
                let caption = if ui.available_width() < 116. {
                    format!("{} / {count}", pos + 1)
                } else {
                    label.clone()
                };
                ui.add(egui::Label::new(RichText::new(caption).strong()).truncate())
                    .on_hover_text(label);
                if prev {
                    self.browse_burst(-1);
                }
                if next {
                    self.browse_burst(1);
                }
            });
            if self.group_return.is_some()
                && ui
                    .button("Back to queue")
                    .on_hover_text("Restore your previous selection and filters")
                    .clicked()
            {
                self.leave_group();
            }
        } else if ui
            .button(format!("Review bursts  ·  {count}"))
            .on_hover_text(
                "Start with this burst or the first in the project. Use [ and ] to switch.",
            )
            .clicked()
        {
            self.browse_burst(0);
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shoot() -> Room {
        let mut room = Room {
            module: Module::Cull,
            view: View::Loupe,
            photos: ["a", "a", "solo", "b", "c", "d", "e"]
                .iter().enumerate()
                .map(|(i,path)| json!({"path":path,"stamp":1,"id":i.to_string(),"settings":{},"star":4}))
                .collect(),
            ..Default::default()
        };
        room.receive_suggestions(json!({"analysis":[
            {"path":"e","stamp":1,"group":2},
            {"path":"b","stamp":1,"group":79},
            {"path":"solo","stamp":1,"group":9},
            {"path":"c","stamp":1,"group":2,"suggested":true},
            {"path":"d","stamp":1,"group":2},
            {"path":"a","stamp":1,"group":79,"suggested":true}
        ]}));
        assert_eq!(room.visible, [0, 4]);
        room
    }

    #[test]
    fn survey_visits_analysed_originals_in_project_order_and_restores_filters() {
        let mut room = shoot();
        room.query = "c".into();
        room.filters = Filters::at_least(4);
        room.filter();
        assert_eq!(room.visible, [4]);
        room.browse_burst(0);
        assert!(room.view == View::Survey);
        assert_eq!(room.visible, [4, 5, 6]);
        assert_eq!(room.burst_position(), Some(1));
        room.browse_burst(1);
        assert_eq!(room.burst_position(), Some(1));
        room.browse_burst(-1);
        assert_eq!(room.visible, [0, 3]);
        room.browse_burst(-1);
        assert_eq!(room.burst_position(), Some(0));
        room.leave_group();
        assert!(room.source == Source::Suggested && room.view == View::Loupe);
        assert_eq!(room.query, "c");
        assert_eq!(room.filters, Filters::at_least(4));
        assert_eq!(room.visible, [4]);
        assert_eq!(room.active, 4);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn switching_bursts_keeps_linked_detail_and_never_rates_the_reference() {
        let mut room = shoot();
        let original = room.photos[0].clone();
        room.pin_reference();
        room.toggle_peaking();
        room.review_set(Source::Burst(79));
        assert_eq!(room.comparison(1), [0, 3]);
        room.auto = true;
        room.browse_burst(1);
        assert!(room.detail.enabled && room.detail.peaking && room.view == View::Compare);
        assert_eq!(room.comparison(0), [0, 4]);
        room.decision("flag", json!(1));
        assert_eq!(room.comparison(1), [0, 5]);
        room.browse_burst(-1);
        room.filters = Filters::at_least(4);
        room.filter();
        room.decision("star", json!(2));
        assert_eq!(room.visible, [0]);
        assert!(!room.can_decide());
        room.decision("flag", json!(-1));
        assert_eq!(room.photos[0], original);
        room.undo_action(false);
        assert_eq!(room.comparison(1), [0, 3]);
        room.leave_group();
        assert_eq!(room.comparison(1), [0, 4]);
        assert_eq!(room.photos[4]["flag"], 1);
        assert!(!room.pending.contains(&0));
    }

    #[test]
    fn changing_source_or_rerunning_analysis_discards_old_return_queue() {
        let mut room = shoot();
        room.browse_burst(0);
        room.source = Source::All;
        room.filter();
        assert!(room.group_return.is_none());
        room.browse_burst(0);
        let rows: Vec<_> = ["a", "solo", "b", "c", "d", "e"]
            .iter()
            .enumerate()
            .map(|(i, path)| json!({"path":path,"stamp":1,"group":i}))
            .collect();
        room.receive_suggestions(json!({"analysis":rows}));
        room.browse_burst(1);
        assert!(room.group_return.is_none() && room.source == Source::All);
        assert_eq!(room.visible.len(), 7);
    }

    #[test]
    fn controls_fit_narrow_panels_and_can_leave_an_empty_burst() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = shoot();
        room.photos[0]["path"] = json!("a-very-long-name-that-cannot-fit-the-panel-unchanged.nef");
        room.pin_reference();
        room.browse_burst(0);
        for width in [180., 222., 270.] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 360.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)))
                    .show(ctx, |ui| {
                        let available = ui.available_width();
                        ui.spacing_mut().button_padding = egui::vec2(9., 5.);
                        room.burst_controls(ui);
                        if width >= 222. {
                            room.reference_controls(ui);
                        }
                        let used = ui.min_rect().width();
                        assert!(used <= available + 1., "used {used} of {available}");
                    });
            });
        }
        room.filters = Filters::at_least(5);
        room.filter();
        assert!(room.visible.is_empty());
        room.browse_burst(-1);
        assert_eq!(room.comparison(1), [0, 3]);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn pin_browse_rate_and_clear_keys_are_ordered_even_in_one_frame() {
        let ctx = Context::default();
        let mut room = shoot();
        let events = [
            (Key::C, true, false),
            (Key::C, true, true),
            (Key::OpenBracket, false, false),
            (Key::P, false, false),
            (Key::CloseBracket, false, false),
            (Key::U, true, false),
        ]
        .into_iter()
        .map(|(key, shift, repeat)| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: egui::Modifiers {
                shift,
                ..Default::default()
            },
        })
        .collect();
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| room.shortcuts(ctx),
        );
        assert_eq!(room.photos[4]["flag"], 1);
        assert_eq!(room.pending, [4]);
        assert_eq!(room.reference, None);
        assert!(room.view == View::Loupe);
        assert_eq!(room.visible, [4, 5, 6]);
    }
}
