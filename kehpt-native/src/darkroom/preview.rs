//! Per-user display choices. These never enter photo recipes or project archives.
use super::*;
use scopes::{Channel, Mode};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

const MIB: usize = 1 << 20;
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Budget {
    Low,
    #[default]
    Balanced,
    High,
}
impl Budget {
    pub(super) fn bytes(self) -> usize {
        match self {
            Self::Low => 64 * MIB,
            Self::Balanced => 128 * MIB,
            Self::High => 256 * MIB,
        }
    }
    pub(super) fn large_limit(self) -> usize {
        match self {
            Self::Low => 6,
            Self::Balanced => 10,
            Self::High => 20,
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub(super) channel: Channel,
    pub(super) scope: Mode,
    pub(super) budget: Budget,
    pub(super) reduced_exposure: bool,
}

fn file() -> io::Result<PathBuf> {
    recent_file()
        .map(|p| p.with_file_name("preview-settings.json"))
        .ok_or_else(|| io::Error::other("Home folder unavailable"))
}
impl Preferences {
    fn id() -> egui::Id {
        egui::Id::new("kehpt-preview-settings")
    }
    pub(super) fn get(ctx: &Context) -> Self {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }
    fn apply(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
    fn read(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub(super) fn load(ctx: &Context) {
        if let Ok(path) = file() {
            Self::read(&path).apply(ctx);
        }
    }
    fn save(self, path: &Path) -> io::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("No settings folder"))?;
        std::fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file_mut(), &self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
    pub(super) fn selector(mut self, ui: &mut Ui) -> Mode {
        let previous = self.scope;
        self.scope.select(ui);
        if self.scope != previous {
            self.apply(ui.ctx());
        }
        self.scope
    }

    fn shortcut(&mut self, ctx: &Context, grid: bool) -> bool {
        if !grid && ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::H)) {
            self.scope = self.scope.next();
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::H)) {
            if grid || self.scope == Mode::Histogram {
                self.channel = self.channel.next();
            } else {
                self.scope = Mode::Histogram;
            }
        } else {
            return false;
        }
        true
    }

    pub(super) fn cycle(ctx: &Context, grid: bool) -> bool {
        let mut next = Self::get(ctx);
        if !next.shortcut(ctx, grid) {
            return false;
        }
        next.apply(ctx);
        true
    }
}

pub(super) struct Dialog {
    draft: Preferences,
    error: String,
    clear: bool,
}

impl Dialog {
    fn form(&mut self, ui: &mut Ui, (count, bytes): (usize, usize)) -> (bool, bool) {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.spacing_mut().interact_size.y = 30.;
        ui.heading("Preview settings");
        theme::check(
            ui,
            &mut self.draft.reduced_exposure,
            "Use a smaller preview while dragging Exposure",
        );
        theme::note(
            ui,
            "Release the slider for full Fit quality. Exports stay unchanged.",
        );
        ui.separator();
        theme::label(ui, "Preview memory per view");
        ui.horizontal_wrapped(|ui| {
            for budget in [Budget::Low, Budget::Balanced, Budget::High] {
                if theme::choice(
                    ui,
                    &format!("{} MiB", budget.bytes() / MIB),
                    self.draft.budget == budget,
                ) {
                    self.draft.budget = budget;
                }
            }
        });
        let ratio = bytes as f32 / self.draft.budget.bytes() as f32;
        ui.add_space(4.);
        ui.add(egui::ProgressBar::new(ratio.min(1.)).desired_height(5.));
        ui.label(format!(
            "Workspace  ·  {count} previews  ·  {:.1} MiB",
            bytes as f64 / MIB as f64
        ));
        theme::check(ui, &mut self.clear, "Clear workspace previews when saving");
        theme::note(
            ui,
            "Visible photos load again as needed. Files on disk stay untouched.",
        );
        ui.separator();
        self.draft.scope.select(ui);
        if self.draft.scope == Mode::Histogram {
            ui.horizontal_wrapped(|ui| {
                for channel in Channel::ALL {
                    if theme::choice(ui, channel.name(), self.draft.channel == channel) {
                        self.draft.channel = channel;
                    }
                }
            });
        }
        theme::note(ui, "Shift+H switches scopes. H cycles histogram channels.");
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            let save = theme::action(ui, "Save settings", true, true);
            let cancel = ui.button("Cancel").clicked();
            if ui.button("Defaults").clicked() {
                self.draft = Preferences::default();
                self.clear = false;
            }
            (save, cancel)
        })
        .inner
    }
}

impl Room {
    pub(super) fn open_preview_settings(&mut self, ctx: &Context) {
        self.preview_settings = Some(Dialog {
            draft: Preferences::get(ctx),
            error: String::new(),
            clear: false,
        });
    }
    pub(super) fn preview_panel(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.preview_settings.take() else {
            return;
        };
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            return;
        }
        let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        dialog.draft.shortcut(ctx, false);
        let usage = self.pictures.usage();
        let top = ((ctx.screen_rect().height() - 440.) / 2.).max(12.);
        let (save, cancel) = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(panels::surfaces(ctx)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .show(ui, |ui| {
                        ui.add_space(top);
                        ui.horizontal(|ui| {
                            ui.add_space(((ui.available_width() - 492.) / 2.).max(8.));
                            theme::card(ui)
                                .show(ui, |ui| {
                                    ui.set_width(450.);
                                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                        dialog.form(ui, usage)
                                    })
                                    .inner
                                })
                                .inner
                        })
                        .inner
                    })
                    .inner
            })
            .inner;
        if cancel {
            return;
        }
        if save || enter {
            match file().and_then(|p| dialog.draft.save(&p)) {
                Ok(()) => {
                    dialog.draft.apply(ctx);
                    if dialog.clear {
                        self.pictures.clear_previews();
                    } else {
                        self.pictures.trim_cache(dialog.draft.budget);
                    }
                    return;
                }
                Err(error) => dialog.error = format!("Couldn’t save preview settings. {error}"),
            }
        }
        self.preview_settings = Some(dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_survive_restart_and_missing_or_invalid_data_is_safe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("user/preview-settings.json");
        assert_eq!(Preferences::read(&path), Preferences::default());
        for budget in [Budget::High, Budget::Low, Budget::Balanced] {
            let p = Preferences {
                channel: Channel::Blue,
                scope: Mode::Parade,
                reduced_exposure: true,
                budget,
            };
            p.save(&path).unwrap();
            assert_eq!(Preferences::read(&path), p);
        }
        std::fs::write(&path, br#"{"channel":"green"}"#).unwrap();
        assert_eq!(
            Preferences::read(&path),
            Preferences {
                channel: Channel::Green,
                ..Default::default()
            }
        );
        std::fs::write(&path, br#"{"budget":99999999}"#).unwrap();
        assert_eq!(Preferences::read(&path), Preferences::default());
        assert!(Preferences::default().save(dir.path()).is_err());
    }

    #[test]
    fn preview_form_fits_the_smallest_workspace_and_respects_session_choices() {
        let ctx = Context::default();
        theme::install(&ctx);
        let active = Preferences {
            budget: Budget::Low,
            channel: Channel::Luma,
            scope: Mode::Histogram,
            reduced_exposure: true,
        };
        active.apply(&ctx);
        let mut room = Room::default();
        room.open_preview_settings(&ctx);
        let dialog = room.preview_settings.as_mut().unwrap();
        assert_eq!(dialog.draft, active);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640., 480.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let form = theme::card(ui)
                    .show(ui, |ui| {
                        ui.set_width(450.);
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            dialog.form(ui, (3000, 64 * MIB));
                        });
                    })
                    .response
                    .rect;
                assert!(form.width() <= 485. && form.height() <= 450., "{form:?}");
                assert!(ctx.screen_rect().contains_rect(form));
            });
        });
    }

    #[test]
    fn fit_scope_shortcut_restores_the_inspector_and_leaves_grid_and_detail_alone() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room {
            module: Module::Develop,
            view: View::Loupe,
            photos: vec![json!({"settings":{"contrast":0.9}})],
            visible: vec![0],
            root: "test".into(),
            hidden: true,
            right: false,
            ..Default::default()
        };
        let photos = room.photos.clone();
        let send = |room: &mut Room, modifiers| {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::H,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| room.shortcuts(ctx));
            Preferences::get(&ctx)
        };
        for expected in [
            Mode::Waveform,
            Mode::Parade,
            Mode::Vector,
            Mode::Histogram,
            Mode::Waveform,
        ] {
            let prefs = send(&mut room, egui::Modifiers::SHIFT);
            assert_eq!(prefs.scope, expected);
            assert_eq!(prefs.channel, Channel::Rgb);
            assert!(room.right && !room.hidden);
        }
        room.detail.enabled = true;
        assert_eq!(
            send(&mut room, egui::Modifiers::SHIFT).scope,
            Mode::Waveform
        );
        room.detail.enabled = false;
        room.view = View::Grid;
        let grid = send(&mut room, egui::Modifiers::NONE);
        assert_eq!((grid.scope, grid.channel), (Mode::Waveform, Channel::Red));
        room.view = View::Compare;
        let hist = send(&mut room, egui::Modifiers::NONE);
        assert_eq!((hist.scope, hist.channel), (Mode::Histogram, Channel::Red));
        assert_eq!(room.photos, photos);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn keyboard_preview_settings_cancel_without_rating_or_changing_the_photo() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room {
            photos: vec![json!({"settings":{"exposure":0.2}})],
            visible: vec![0],
            root: "test".into(),
            ..Default::default()
        };
        let original = room.photos.clone();
        let send = |room: &mut Room, key, modifiers| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640., 480.),
                )),
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                room.show(ctx, false);
            });
        };
        send(&mut room, Key::Comma, egui::Modifiers::COMMAND);
        assert!(room.preview_settings.is_some());
        send(&mut room, Key::H, egui::Modifiers::NONE);
        send(&mut room, Key::Num5, egui::Modifiers::NONE);
        assert_eq!(
            room.preview_settings.as_ref().unwrap().draft.channel,
            Channel::Red
        );
        send(&mut room, Key::Escape, egui::Modifiers::NONE);
        assert!(room.preview_settings.is_none());
        assert_eq!(Preferences::get(&ctx), Preferences::default());
        assert_eq!(room.photos, original);
        assert!(room.pending.is_empty());
        for expected in [
            Channel::Red,
            Channel::Green,
            Channel::Blue,
            Channel::Luma,
            Channel::Rgb,
        ] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::H,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| room.shortcuts(ctx));
            assert_eq!(Preferences::get(&ctx).channel, expected);
            assert!(room.right);
            assert_eq!(room.photos, original);
        }
    }
}
