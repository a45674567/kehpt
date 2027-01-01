//! Lightroom folder stacks are a view over portable versions. The photo
//! indices used by saves, undo and preview caches never change.
use super::*;
use egui::{vec2, Align, Layout, Rect};
use std::{cmp::Ordering, collections::HashMap};

#[derive(Default)]
pub(super) struct Index {
    pub(super) order: Vec<i64>,
    groups: HashMap<i64, Vec<usize>>,
}

fn compare(photos: &[Value], a: usize, b: usize) -> Ordering {
    let position = |i: usize| {
        let p = &photos[i]["position"];
        p.as_f64()
            .or_else(|| p.as_str()?.parse().ok())
            .filter(|x| x.is_finite())
            .unwrap_or(f64::INFINITY)
    };
    position(a).total_cmp(&position(b)).then(a.cmp(&b))
}

pub(super) fn find(photos: &[Value], members: &[usize], i: usize) -> Result<usize, usize> {
    members.binary_search_by(|&j| compare(photos, j, i))
}

impl Index {
    pub(super) fn new(photos: &[Value]) -> Self {
        let mut index = Self::default();
        for (i, v) in photos.iter().enumerate() {
            if let Some(id) = v["stack"].as_i64() {
                let group = index.groups.entry(id).or_default();
                if group.is_empty() {
                    index.order.push(id);
                }
                group.push(i);
            }
        }
        for group in index.groups.values_mut() {
            group.sort_unstable_by(|&a, &b| compare(photos, a, b));
        }
        index
    }

    pub(super) fn members(&self, id: i64) -> &[usize] {
        self.groups.get(&id).map_or(&[], Vec::as_slice)
    }
}

pub(super) struct Browser {
    query: String,
    matches: Vec<(i64, usize)>,
    cursor: usize,
    scroll: bool,
}

impl Room {
    // Use the same total order for lookup and reinsertion after undo.
    pub(super) fn visible_position(&self, i: usize) -> Result<usize, usize> {
        if matches!(self.source, Source::Stack(_)) {
            find(&self.photos, &self.visible, i)
        } else if self.custom_order() {
            self.visible
                .binary_search_by(|&j| self.order.compare(&self.index, j, i))
        } else {
            self.visible.binary_search(&i)
        }
    }

    pub(super) fn active_stack(&self) -> Option<i64> {
        if self.visible.is_empty() {
            return None;
        }
        self.photos[self.active]["stack"].as_i64()
    }

    pub(super) fn open_stack(&mut self, id: i64, member: usize) {
        if self.index.stacks.members(id).is_empty()
            || self.photos.get(member).and_then(|v| v["stack"].as_i64()) != Some(id)
        {
            return;
        }
        self.remember_queue();
        self.source = Source::Stack(id);
        self.query.clear();
        self.filters = Filters::default();
        self.select(member);
        self.view = View::Grid;
        self.filter();
    }

    pub(super) fn browse_stacks(&mut self) {
        if self.index.stacks.order.is_empty() {
            return;
        }
        let matches = self.index.search_stacks("");
        let id = match self.source {
            Source::Stack(id) => Some(id),
            _ => self.active_stack(),
        };
        let cursor = matches
            .iter()
            .position(|(s, _)| Some(*s) == id)
            .unwrap_or_default();
        self.stack_browser = Some(Browser {
            query: String::new(),
            matches,
            cursor,
            scroll: true,
        });
    }

    pub(super) fn stack_shortcut(&mut self, browse: bool) {
        if browse {
            self.browse_stacks();
        } else if matches!(self.source, Source::Stack(_)) {
            self.leave_group();
        } else if let Some(id) = self.active_stack() {
            self.open_stack(id, self.active);
        } else {
            self.browse_stacks();
        }
    }

    pub(super) fn stack_controls(&mut self, ui: &mut Ui) {
        let n = self.index.stacks.order.len();
        if n == 0 {
            return;
        }
        let selected = matches!(self.source, Source::Stack(_));
        if library::source_row(ui, icons::Icon::Versions, "Stacks", selected, Some(n)) {
            self.browse_stacks();
        }
        if let Source::Stack(id) = self.source {
            let group = self.index.stacks.members(id);
            let cover = group.first().copied();
            ui.strong(format!("Stack {id}"));
            ui.weak(format!(
                "{} of {} versions",
                self.visible.len(),
                group.len()
            ));
            if let Some(i) = cover {
                let path = string(&self.photos[i], "path");
                let label = format!("Cover  ·  {}", base(path));
                let tip = format!("{}\n{}", path, string(&self.photos[i], "name"));
                if ui
                    .add(egui::Button::new(label).truncate())
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.open_stack(id, i);
                }
            }
            if ui
                .button("Back to queue")
                .on_hover_text("S   Restore selection and filters")
                .clicked()
            {
                self.leave_group();
            }
        } else if let Some(id) = self.active_stack() {
            let count = self.index.stacks.members(id).len();
            if ui
                .button(format!("Open stack  ·  {count}"))
                .on_hover_text("S   Show this version with its stack")
                .clicked()
            {
                self.open_stack(id, self.active);
            }
        }
    }

    pub(super) fn stack_panel(&mut self, ctx: &Context) {
        let Some(mut browser) = self.stack_browser.take() else {
            return;
        };
        let key = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if key(Key::Escape) {
            return;
        }
        let mut cancel = false;
        let search_id = egui::Id::new("stack-search");
        let mut open =
            ctx.memory(|m| m.focused().is_none() || m.has_focus(search_id)) && key(Key::Enter);
        for (keycode, direction) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
            if key(keycode) {
                browser.cursor = browser
                    .cursor
                    .saturating_add_signed(direction)
                    .min(browser.matches.len().saturating_sub(1));
                browser.scroll = true;
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(820.);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        cancel = ui.button("Back").clicked();
                        ui.heading("Lightroom stacks");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            open |=
                                theme::action(ui, "Open stack", !browser.matches.is_empty(), true);
                        });
                    });
                    ui.add_space(8.);
                    let field = egui::TextEdit::singleline(&mut browser.query)
                        .id(search_id)
                        .hint_text("Search all members by photo, version, keyword or stack number")
                        .desired_width(f32::INFINITY);
                    let search = ui.add(field);
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
                        search.request_focus();
                    }
                    if search.changed() {
                        browser.matches = self.index.search_stacks(&browser.query);
                        browser.cursor = 0;
                        browser.scroll = true;
                    }
                    ui.label(format!(
                        "{} of {} stacks   ·   ↑ ↓ to choose   ·   Enter to open",
                        browser.matches.len(),
                        self.index.stacks.order.len()
                    ));
                    ui.separator();
                    if browser.matches.is_empty() {
                        ui.label("No stacks match your search.");
                        return;
                    }
                    let height = 86.;
                    let pitch = height + ui.spacing().item_spacing.y;
                    let mut area = egui::ScrollArea::vertical()
                        .id_salt("lightroom-stacks")
                        .auto_shrink([false, false]);
                    if browser.scroll {
                        let centre =
                            browser.cursor as f32 * pitch + (height - ui.available_height()) * 0.5;
                        area = area.vertical_scroll_offset(centre.max(0.));
                        browser.scroll = false;
                    }
                    area.show_rows(ui, height, browser.matches.len(), |ui, rows| {
                        for pos in rows {
                            let (id, found) = browser.matches[pos];
                            let members = self.index.stacks.members(id);
                            let first = members[0];
                            let cover = &self.photos[first];
                            let path = string(cover, "path");
                            let caption = format!(
                                "Stack {id}   ·   {}",
                                crate::canvas::quantity(members.len(), "version")
                            );
                            let name =
                                format!("Cover   {}   ·   {}", base(path), string(cover, "name"));
                            let note = if first == found {
                                conflict::decision_summary(cover)
                            } else {
                                format!(
                                    "Matched   {}   ·   {}",
                                    string(&self.photos[found], "path"),
                                    string(&self.photos[found], "name")
                                )
                            };
                            let (r, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), height),
                                egui::Sense::click(),
                            );
                            if response.has_focus() {
                                browser.cursor = pos;
                            }
                            let selected = pos == browser.cursor;
                            let bg = if selected {
                                ui.visuals().selection.bg_fill
                            } else if response.hovered() {
                                ui.visuals().widgets.hovered.bg_fill
                            } else {
                                theme::raised(ui)
                            };
                            ui.painter().rect_filled(r, 5., bg);
                            if selected {
                                ui.painter().rect_stroke(
                                    r,
                                    5.,
                                    egui::Stroke::new(2_f32, accent(ui)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let preview =
                                Rect::from_min_size(r.min + vec2(5., 5.), vec2(102., height - 10.));
                            self.pictures
                                .stack_cover(ui, &self.root, first, cover, preview);
                            let body =
                                Rect::from_min_max(r.min + vec2(119., 9.), r.max - vec2(10., 4.));
                            let mut text = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(body)
                                    .layout(Layout::top_down(Align::Min)),
                            );
                            text.set_clip_rect(ui.clip_rect().intersect(body));
                            if selected {
                                text.visuals_mut().override_text_color =
                                    Some(ui.visuals().selection.stroke.color);
                            }
                            for line in [
                                RichText::new(&caption).strong(),
                                RichText::new(&name),
                                RichText::new(&note).size(12.),
                            ] {
                                text.add(
                                    egui::Label::new(line)
                                        .truncate()
                                        .selectable(false)
                                        .sense(egui::Sense::hover()),
                                );
                            }
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::SelectableLabel,
                                    true,
                                    selected,
                                    format!("{caption}  {name}  {note}"),
                                )
                            });
                            if response.clicked() {
                                browser.cursor = pos;
                                open = true;
                            }
                            response.on_hover_text(format!("Cover   {path}\n{note}"));
                        }
                    });
                });
            });
        });
        if cancel || open {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        if cancel {
            return;
        }
        if let Some(&(id, i)) = browser.matches.get(browser.cursor).filter(|_| open) {
            self.open_stack(id, i);
        } else {
            self.stack_browser = Some(browser);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        let mut room = Room {
            photos: vec![
                json!({"path":"A/a.jpg","name":"Original","id":"lr-a","position":3,"stack":20,"star":4,"keywords":["Été"],"collections":["Client"]}),
                json!({"path":"A/a.jpg","name":"Warm copy","id":"lr-b","position":1,"stack":20,"star":5}),
                json!({"path":"A/b.jpg","name":"Original","id":"lr-c","position":2,"stack":20,"star":4}),
                json!({"path":"B/c.jpg","name":"Original","id":"lr-d","position":1,"stack":12,"star":1}),
                json!({"path":"B/d.jpg","name":"Original","id":"lr-e","star":2}),
            ],
            module: Module::Library,
            view: View::Loupe,
            left: true,
            ..Default::default()
        };
        room.filter();
        room
    }

    #[test]
    fn opening_a_filtered_virtual_copy_and_returning_preserves_the_context() {
        let mut room = room();
        room.query = "été".into();
        room.filters = Filters::at_least(4);
        room.source = Source::Album("Client".into());
        room.filter();
        let original = room.photos.clone();
        assert_eq!(room.visible, [0]);
        assert_eq!(room.index.search_stacks(""), [(20, 1), (12, 3)]);
        assert_eq!(room.index.search_stacks("ÉTÉ a.jpg"), [(20, 0)]);
        assert_eq!(room.index.search_stacks("\"warm copy\""), [(20, 1)]);
        assert_eq!(room.index.search_stacks("12"), [(12, 3)]);
        assert!(room.index.search_stacks("d.jpg").is_empty());
        room.stack_shortcut(false);
        assert!(room.view == View::Grid && room.source == Source::Stack(20));
        assert_eq!(room.visible, [1, 2, 0]);
        assert_eq!(room.active, 0);
        room.step(-1);
        assert_eq!(room.active, 2);
        room.open_stack(12, 3);
        assert_eq!(room.visible, [3]);
        room.query = "no match".into();
        room.filter();
        assert!(room.visible.is_empty());
        room.stack_shortcut(false);
        assert!(room.source == Source::Album("Client".into()) && room.view == View::Loupe);
        assert_eq!(
            (room.filters, room.query.as_str(), room.active),
            (Filters::at_least(4), "été", 0)
        );
        assert_eq!(room.visible, [0]);
        assert!(room.pending.is_empty() && room.photos == original);
    }

    #[test]
    fn undo_reinserts_the_correct_member_in_catalog_order_and_keeps_the_pin() {
        let mut room = room();
        room.open_stack(20, 1);
        room.filters = Filters::at_least(4);
        room.filter();
        room.pin_reference();
        assert_eq!(room.active, 2);
        let untouched = room.photos[1].clone();
        room.decision("star", json!(2));
        assert_eq!(room.visible, [1, 0]);
        assert_eq!(room.active, 0);
        room.undo_action(false);
        assert_eq!(room.visible, [1, 2, 0]);
        assert_eq!(room.active, 2);
        assert_eq!(room.comparison(1), [1, 2]);
        room.undo_action(true);
        assert_eq!(room.active, 0);
        room.decision("flag", json!(1));
        assert_eq!(room.photos[0]["flag"], 1);
        assert_eq!(room.photos[1], untouched);
        assert_eq!(room.photos[2]["star"], 2);
        assert!(!room.pending.contains(&1));
        room.step(-1);
        assert_eq!(room.active, 0);
    }

    #[test]
    fn appended_versions_and_resolved_conflicts_refresh_membership() {
        let mut room = room();
        for pos in [Value::Null, json!("1.5"), json!(2), json!("missing")] {
            room.photos
                .push(json!({"path":"A/c.jpg","stack":20,"position":pos}));
        }
        room.filter();
        room.open_stack(20, 0);
        assert_eq!(room.visible, [1, 6, 2, 7, 0, 5, 8]);
        let mut disk = room.photos[0].clone();
        disk["stack"] = json!(12);
        room.accept_save(0, json!({"disk":disk,"resolved":"disk"}));
        assert_eq!(room.visible, [1, 6, 2, 7, 5, 8]);
        assert_eq!(room.index.stacks.members(12), [3, 0]);
        room.source = Source::All;
        room.filter();
        assert!(room.group_return.is_none());
        assert_eq!(room.visible, (0..9).collect::<Vec<_>>());
    }

    fn key(ctx: &Context, room: &mut Room, key: Key, shift: bool, size: egui::Vec2) -> usize {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            events: [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key,
                    physical_key: None,
                    repeat: false,
                    pressed,
                    modifiers: egui::Modifiers {
                        shift,
                        ..Default::default()
                    },
                })
                .collect(),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            if room.stack_browser.is_some() {
                room.stack_panel(ctx);
            } else {
                room.shortcuts(ctx);
            }
        })
        .shapes
        .len()
    }

    #[test]
    fn browser_limits_visible_covers_and_keeps_rating_keys_out_in_both_themes() {
        for (size, dark) in [(vec2(640., 480.), false), (vec2(1440., 900.), true)] {
            let mut room = room();
            for i in 100..10100 {
                room.photos
                    .push(json!({"path":format!("Long folder/{i}.jpg"),"stack":i,"position":1}));
            }
            room.filter();
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, dark);
            key(&ctx, &mut room, Key::S, true, size);
            assert_eq!(room.stack_browser.as_ref().unwrap().matches.len(), 10002);
            let shapes = key(&ctx, &mut room, Key::ArrowDown, false, size);
            assert!((10..400).contains(&shapes), "{shapes} shapes");
            key(&ctx, &mut room, Key::Num1, false, size);
            key(&ctx, &mut room, Key::Enter, false, size);
            assert!(room.stack_browser.is_none());
            assert_eq!(room.visible, [3]);
            assert_eq!(room.active, 3);
            key(&ctx, &mut room, Key::S, false, size);
            assert_eq!(room.active, 0);
            assert_eq!(room.visible.len(), 10005);
            key(&ctx, &mut room, Key::S, true, size);
            key(&ctx, &mut room, Key::Escape, false, size);
            assert!(room.stack_browser.is_none() && room.pending.is_empty());
            assert_eq!(room.photos[0]["star"], 4);
        }
    }
}
