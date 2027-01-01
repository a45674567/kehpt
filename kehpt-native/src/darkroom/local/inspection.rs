//! Inspection stays in the editor. Both preview paths key their caches by
//! the selected layer and mode, independently of the saved adjustments.
use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Mode {
    #[default]
    Tint,
    Mask,
    Black,
    White,
}

impl Mode {
    const ALL: [Self; 4] = [Self::Tint, Self::Mask, Self::Black, Self::White];
    fn title(self) -> &'static str {
        match self {
            Self::Tint => "Pink overlay",
            Self::Mask => "Black and white mask",
            Self::Black => "Photo on black",
            Self::White => "Photo on white",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Self::Tint => "Show the selected area in pink over the edited photo.",
            Self::Mask => {
                "White is selected. Grey shows partial coverage and black is outside the mask."
            }
            Self::Black => "Check light edges and stray highlights against black.",
            Self::White => "Check dark edges and gaps against white.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) struct Overlay {
    index: usize,
    view: Mode,
}

impl Overlay {
    pub(in crate::darkroom) fn arguments(self, args: &mut Vec<String>) {
        args.extend(["--overlay".into(), self.index.to_string()]);
        let view = match self.view {
            Mode::Tint => return,
            Mode::Mask => "mask",
            Mode::Black => "black",
            Mode::White => "white",
        };
        args.extend(["--mask-view".into(), view.into()]);
    }
}

impl Local {
    pub(in crate::darkroom) fn inspection(&self, settings: &Value) -> Option<Overlay> {
        self.overlay(settings).map(|index| Overlay {
            index,
            view: self.mask_view,
        })
    }

    pub(in crate::darkroom) fn cycle_mask_view(&mut self, settings: &Value) {
        if self.tab != Tab::Masks
            || self.mask >= items(settings, "gradients").len()
            || matches!(self.tool, Tool::New(_) | Tool::Colour(_))
        {
            return;
        }
        self.mask_view = match self.mask_view {
            Mode::Tint => Mode::Mask,
            Mode::Mask => Mode::Black,
            Mode::Black => Mode::White,
            Mode::White => Mode::Tint,
        };
        self.overlay = true;
    }

    pub(super) fn mask_view_picker(&mut self, ui: &mut Ui) {
        egui::ComboBox::from_id_salt("mask_view")
            .width(ui.available_width())
            .selected_text(self.mask_view.title())
            .show_ui(ui, |ui| {
                for mode in Mode::ALL {
                    if ui
                        .selectable_value(&mut self.mask_view, mode, mode.title())
                        .on_hover_text(mode.hint())
                        .clicked()
                    {
                        self.overlay = true;
                    }
                }
            })
            .response
            .on_hover_text("Cycle mask views with Shift+O. Press O to hide or show the selection.");
        if self.overlay {
            ui.weak(self.mask_view.hint());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_change_preview_keys_without_edits_and_restore_the_last_view() {
        let photo = json!({"path":"a.jpg","settings":{"gradients":[{},{}]}});
        let mut room = Room {
            module: Module::Develop,
            active: 0,
            visible: vec![0],
            photos: vec![photo.clone()],
            ..Default::default()
        };
        room.display_mask(1);
        let ctx = Context::default();
        let press = |room: &mut Room, modifiers| {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key: Key::O,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| room.shortcuts(ctx));
        };
        let view = |room: &Room| room.local.inspection(&room.photos[0]["settings"]);
        let mut seen = std::collections::HashSet::new();
        for name in ["mask", "black", "white", "tint"] {
            press(&mut room, egui::Modifiers::SHIFT);
            let preview = view(&room).unwrap();
            assert!(seen.insert(preview));
            let mut args = Vec::new();
            preview.arguments(&mut args);
            assert_eq!(&args[..2], ["--overlay", "1"]);
            if name == "tint" {
                assert_eq!(args.len(), 2)
            } else {
                assert_eq!(&args[2..], ["--mask-view", name]);
            }
            press(&mut room, egui::Modifiers::NONE);
            assert_eq!(view(&room), None);
            assert_eq!(
                room.local.scope_mask(0, &room.photos[0]["settings"]),
                Some(1)
            );
            assert_eq!(room.local.scope_mask(1, &room.photos[0]["settings"]), None);
            press(&mut room, egui::Modifiers::NONE);
            assert_eq!(view(&room), Some(preview));
        }
        room.local.start(Tool::Colour(ColourTarget::New));
        assert_eq!(view(&room), None);
        room.local.reset();
        press(&mut room, egui::Modifiers::SHIFT);
        assert_eq!(view(&room), None);
        assert_eq!(room.photos, [photo]);
        assert!(room.changes.is_empty() && room.pending.is_empty());
    }

    #[test]
    fn preview_modes_fit_compact_and_wide_inspectors() {
        for (width, light) in [(204., true), (360., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, !light);
            for mode in Mode::ALL {
                let mut local = Local {
                    mask_view: mode,
                    overlay: true,
                    ..Default::default()
                };
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 260.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        local.mask_view_picker(ui);
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
            }
        }
    }
}
