//! Per-user panel choices. A narrow window borrows space temporarily without
//! overwriting preferred widths or the photographer's choice of open panels.
use super::*;
use egui::{pos2, Rect, Sense};
use serde::{Deserialize, Serialize};
use std::{fs, io};

pub(super) const RAIL: f32 = 46.;
const CANVAS: f32 = 300.;
const DEFAULT: [f32; 2] = [222., 270.];
const MAX: [f32; 2] = [360., 410.];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Side {
    Sources,
    Inspector,
}
use Side::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Choice {
    widths: [f32; 2],
    open: [bool; 2],
    front: Side,
}

impl Choice {
    fn new(m: Module) -> Self {
        Self {
            widths: DEFAULT,
            open: [
                matches!(m, Module::Library | Module::Cull),
                m != Module::Library,
            ],
            front: if m == Module::Cull {
                Sources
            } else {
                Inspector
            },
        }
    }

    fn fit(self, width: f32, min: [f32; 2]) -> [f32; 2] {
        let available = (width - RAIL - CANVAS).max(0.);
        let mut result = [0.; 2];
        let first = self.front as usize;
        let both = self.open == [true, true] && available >= min[0] + min[1];
        for i in [first, 1 - first] {
            if !self.open[i] || (!both && result[1 - i] > 0.) {
                continue;
            }
            let reserve = if both && i == first { min[1 - i] } else { 0. };
            // On a compact display the single open drawer can borrow some
            // canvas space to keep its numeric inputs fully visible.
            let limit = (available - result[1 - i] - reserve).max(min[i]);
            result[i] = self.widths[i].clamp(min[i], MAX[i]).min(limit);
        }
        result
    }
}

#[derive(Clone, Default)]
pub(super) struct Layout {
    settings: Settings,
    path: Option<PathBuf>,
    dirty: bool,
    pub(super) inspector_folded: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    library: Choice,
    cull: Choice,
    develop: Choice,
    deliver: Choice,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library: Choice::new(Module::Library),
            cull: Choice::new(Module::Cull),
            develop: Choice::new(Module::Develop),
            deliver: Choice::new(Module::Deliver),
        }
    }
}

impl Layout {
    pub(super) fn load(path: Option<PathBuf>) -> Self {
        let settings = path
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            settings,
            path,
            dirty: false,
            inspector_folded: false,
        }
    }
    fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing settings folder"))?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file_mut(), &self.settings)?;
        tmp.persist(path)?;
        Ok(())
    }
    fn get(&self, m: Module) -> Choice {
        match m {
            Module::Library => self.settings.library,
            Module::Cull => self.settings.cull,
            Module::Develop => self.settings.develop,
            Module::Deliver => self.settings.deliver,
        }
    }
    fn put(&mut self, m: Module, settings: Choice) {
        let current = match m {
            Module::Library => &mut self.settings.library,
            Module::Cull => &mut self.settings.cull,
            Module::Develop => &mut self.settings.develop,
            Module::Deliver => &mut self.settings.deliver,
        };
        if *current != settings {
            *current = settings;
            self.dirty = true;
        }
    }
}

fn minimums(ctx: &Context) -> [f32; 2] {
    ctx.fonts(|fonts| {
        let measure = |label: &str| {
            fonts
                .layout_no_wrap(label.into(), theme::bold(13.), Color32::WHITE)
                .size()
                .x
        };
        // Include panel margins, gaps, scrollbar and the exact-value field.
        [
            (measure("Versions and snapshots") + 40.)
                .ceil()
                .clamp(184., MAX[0]),
            (measure("Highlight recovery") + measure("+100.00%") + 72.)
                .ceil()
                .clamp(250., MAX[1]),
        ]
    })
}

impl Room {
    pub(super) fn divider_shortcut(&self, ctx: &Context) -> bool {
        if self.root.is_empty() || self.hidden {
            return false;
        }
        let id = |side| egui::Id::new(("sidebar-divider", side as usize));
        if ctx.memory(|m| {
            [Sources, Inspector]
                .iter()
                .any(|&s| m.had_focus_last_frame(id(s)))
        }) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            return true;
        }
        if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F6)) {
            return false;
        }
        // egui installs the horizontal arrow lock after one focused pass.
        ctx.request_repaint();
        let [left, right] = self.panel_widths(ctx);
        ctx.memory_mut(|m| {
            if m.has_focus(id(Inspector)) {
                m.surrender_focus(id(Inspector));
            } else if left > 0. && !m.has_focus(id(Sources)) {
                m.request_focus(id(Sources));
            } else if right > 0. {
                m.request_focus(id(Inspector));
            } else {
                m.surrender_focus(id(Sources));
            }
        });
        true
    }
    pub(super) fn restore_sidebars(&mut self) {
        [self.left, self.right] = self.layout.get(self.module).open;
    }
    pub(super) fn set_sidebar(&mut self, side: Side, open: bool) {
        let mut choice = self.layout.get(self.module);
        choice.open[side as usize] = open;
        if open {
            choice.front = side;
        }
        self.layout.put(self.module, choice);
        self.restore_sidebars();
    }
    pub(super) fn panel_widths(&self, ctx: &Context) -> [f32; 2] {
        let mut choice = self.layout.get(self.module);
        choice.open = [self.left, self.right];
        choice.fit(ctx.screen_rect().width(), minimums(ctx))
    }
    pub(super) fn save_sidebars(&mut self, ctx: &Context) {
        if self.layout.dirty && !ctx.input(|i| i.pointer.any_down()) {
            self.layout.dirty = false;
            if let Err(e) = self.layout.save() {
                self.message = format!("Could not save workspace preferences. {e}");
            }
        }
    }
    pub(super) fn window_menu(&mut self, ui: &mut Ui) {
        ui.menu_button("Window", |ui| {
            for (side, title) in [(Sources, "Show sources"), (Inspector, "Show inspector")] {
                let mut open = self.layout.get(self.module).open[side as usize];
                if ui.checkbox(&mut open, title).changed() {
                    self.set_sidebar(side, open);
                }
            }
            ui.separator();
            ui.weak("F6 to select a divider · ← → to resize");
            if ui.button("Reset Workspace").clicked() {
                self.layout.settings = Settings::default();
                self.layout.dirty = true;
                self.restore_sidebars();
                self.hidden = false;
                ui.close_menu();
            }
        });
    }

    pub(super) fn divider(&mut self, ui: &mut Ui, side: Side, current: f32) {
        let i = side as usize;
        let sign = if side == Sources { 1. } else { -1. };
        let bounds = ui.clip_rect();
        let x = if side == Sources {
            bounds.right() - 4.
        } else {
            bounds.left() + 4.
        };
        let hit = Rect::from_x_y_ranges(x - 4. ..=x + 4., bounds.y_range());
        let rsp = ui
            .interact(
                hit,
                egui::Id::new(("sidebar-divider", i)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("Drag to resize or use ← and →. Double-click to reset.");
        if rsp.clicked() {
            ui.ctx().request_repaint();
            rsp.request_focus();
        }
        rsp.widget_info(|| {
            egui::WidgetInfo::slider(
                ui.is_enabled(),
                f64::from(current),
                if side == Sources {
                    "Sources width"
                } else {
                    "Inspector width"
                },
            )
        });
        let mut delta = if rsp.dragged() {
            rsp.drag_delta().x
        } else {
            0.
        };
        if rsp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    rsp.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        ..Default::default()
                    },
                )
            });
            delta += ui.input(|input| {
                8. * (input.num_presses(Key::ArrowRight) as f32
                    - input.num_presses(Key::ArrowLeft) as f32)
            });
        }
        if rsp.hovered() || rsp.dragged() || rsp.has_focus() {
            ui.painter().line_segment(
                [pos2(x, bounds.top()), pos2(x, bounds.bottom())],
                (2., accent(ui)),
            );
        }
        if delta != 0. || rsp.double_clicked() {
            let mut choice = self.layout.get(self.module);
            let min = minimums(ui.ctx());
            let other = if self.panel_widths(ui.ctx())[1 - i] > 0. {
                min[1 - i]
            } else {
                0.
            };
            let limit =
                (ui.ctx().screen_rect().width() - RAIL - CANVAS - other).clamp(min[i], MAX[i]);
            choice.widths[i] = if rsp.double_clicked() {
                DEFAULT[i]
            } else {
                (current + sign * delta).clamp(min[i], limit)
            };
            choice.front = side;
            self.layout.put(self.module, choice);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_resizes_preserve_manual_choices_and_room_for_the_photo() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room::default();
        room.select_module(Module::Cull);
        room.layout.settings.cull.widths = [319., 380.];
        for (scale, dark, high) in [
            (1., true, false),
            (1.25, false, true),
            (1.5, true, true),
            (2., false, false),
        ] {
            ctx.set_pixels_per_point(scale);
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            theme::appearance(&ctx, high);
            let _ = ctx.run(Default::default(), |ctx| {
                let min = minimums(ctx);
                let threshold = RAIL + CANVAS + min[0] + min[1];
                for _ in 0..20 {
                    let c = room.layout.get(Module::Cull);
                    for width in [
                        3840.,
                        threshold,
                        threshold - 1.,
                        640.,
                        threshold - 1.,
                        threshold,
                        3840.,
                    ] {
                        let [a, b] = c.fit(width, min);
                        assert!(a >= min[0]);
                        assert_eq!(b > 0., width >= threshold);
                        assert!(width - RAIL - a - b >= CANVAS - 0.01);
                        if width > 3000. {
                            assert_eq!([a, b], [319., 380.]);
                        }
                    }
                }
            });
        }
        room.set_sidebar(Inspector, false);
        room.select_module(Module::Develop);
        assert_eq!([room.left, room.right], [false, true]);
        room.select_module(Module::Cull);
        assert_eq!([room.left, room.right], [true, false]);
        assert_eq!(
            room.layout.settings.cull.fit(1600., [184., 250.]),
            [319., 0.]
        );
        assert!(room.pending.is_empty());
    }

    #[test]
    fn native_panels_follow_the_window_on_every_pass() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room {
            root: "test".into(),
            ..Default::default()
        };
        room.select_module(Module::Cull);
        room.layout.settings.cull.widths = [260., 320.];
        for (scale, dark, high) in [
            (1., true, false),
            (1.25, false, true),
            (1.5, true, true),
            (2., false, false),
        ] {
            ctx.set_pixels_per_point(scale);
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            theme::appearance(&ctx, high);
            let _ = ctx.run(Default::default(), |_| {});
            for _ in 0..20 {
                for (w, h) in [(640., 480.), (3840., 2160.)] {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(w, h),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            room.show(ctx, false);
                            let visible = [room.left, room.right];
                            assert_eq!(visible, [true, true]);
                            assert_eq!(room.layout.inspector_folded, w == 640.);
                            let state = |name| {
                                egui::containers::panel::PanelState::load(ctx, egui::Id::new(name))
                                    .unwrap()
                                    .size()
                                    .x
                            };
                            assert!((state("sources") - 260.).abs() <= 2.);
                            if w > 640. {
                                assert!((state("inspector") - 320.).abs() <= 2.);
                            }
                            assert!(room.pending.is_empty());
                        },
                    );
                }
            }
        }
    }

    #[test]
    fn keyboard_resize_drag_and_reset_use_preferences_outside_the_project() {
        let ctx = Context::default();
        theme::install(&ctx);
        let tmp = tempfile::tempdir().unwrap();
        let path = Some(tmp.path().join("prefs/workspace.json"));
        let mut room = Room {
            root: "project".into(),
            layout: Layout::load(path.clone()),
            ..Default::default()
        };
        room.select_module(Module::Cull);
        let frame = |room: &mut Room, time, events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280., 720.),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    room.shortcuts(ctx);
                    let [a, b] = room.panel_widths(ctx);
                    egui::SidePanel::left("sources")
                        .exact_width(a)
                        .resizable(false)
                        .show(ctx, |ui| room.divider(ui, Sources, a));
                    egui::SidePanel::right("inspector")
                        .exact_width(b)
                        .resizable(false)
                        .show(ctx, |ui| room.divider(ui, Inspector, b));
                    room.save_sidebars(ctx);
                },
            );
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut room, 0., vec![]);
        assert!(!path.as_ref().unwrap().exists());
        frame(&mut room, 0.1, vec![key(Key::F6)]);
        frame(&mut room, 0.15, vec![]);
        frame(&mut room, 0.2, vec![key(Key::ArrowRight)]);
        frame(&mut room, 0.3, vec![key(Key::F6)]);
        frame(&mut room, 0.35, vec![]);
        frame(&mut room, 0.4, vec![key(Key::ArrowLeft)]);
        assert_eq!(room.layout.settings.cull.widths, [230., 278.]);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let start = pos2(226., 160.);
        let end = pos2(260., 160.);
        frame(&mut room, 1., vec![egui::Event::PointerMoved(start)]);
        frame(&mut room, 1.1, vec![button(start, true)]);
        frame(&mut room, 1.2, vec![egui::Event::PointerMoved(end)]);
        frame(&mut room, 1.3, vec![button(end, false)]);
        assert_eq!(
            Layout::load(path.clone()).settings.cull.widths,
            [264., 278.]
        );
        for time in [2., 2.15] {
            frame(&mut room, time, vec![button(end, true)]);
            frame(&mut room, time + 0.01, vec![button(end, false)]);
        }
        assert_eq!(room.layout.settings.cull.widths, [222., 278.]);
        room.set_sidebar(Sources, false);
        frame(&mut room, 3., vec![]);
        let saved = Layout::load(path);
        assert_eq!(saved.settings.cull, room.layout.settings.cull);
        assert_eq!(saved.settings.library, Choice::new(Module::Library));
        assert!(room.pending.is_empty());
    }
}
