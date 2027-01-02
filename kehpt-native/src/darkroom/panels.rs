//! Compose the native workspace and adapt panel visibility to window size.
use super::*;
use egui::{Frame, Margin, ScrollArea, SidePanel, TopBottomPanel};
pub(super) fn surfaces(ctx: &Context) -> Color32 {
    theme::photo_background(&ctx.style().visuals)
}
fn side(ctx: &Context) -> Frame {
    Frame::new()
        .fill(ctx.style().visuals.panel_fill)
        .inner_margin(Margin::symmetric(12, 8))
}
impl Room {
    fn filmstrip_panel(&mut self, ctx: &Context) -> egui::Rect {
        use egui::containers::panel::PanelState;
        let id = egui::Id::new("film");
        let limit = (ctx.available_rect().height() * 0.27).clamp(70., 180.);
        let preferred = PanelState::load(ctx, id).filter(|p| p.size().y > limit);
        let panel = TopBottomPanel::bottom(id)
            .default_height(if ctx.screen_rect().height() < 720. {
                96.
            } else {
                136.
            })
            .height_range(70.0..=limit)
            .resizable(true)
            .frame(Frame::new().inner_margin(Margin::symmetric(6, 4)))
            .show(ctx, |ui| {
                ui.set_min_height(ui.available_height());
                self.filmstrip(ui);
            });
        let rect = panel.response.rect;
        // egui saves the visible height even when the window forced it down.
        // Keep the taller choice unless the user dragged below the new limit.
        if let Some(previous) = preferred.filter(|_| rect.height() >= limit - 1.) {
            ctx.data_mut(|d| d.insert_persisted(id, previous));
        }
        rect
    }

    pub(crate) fn show(&mut self, ctx: &Context, card: bool) -> Option<usize> {
        self.poll(ctx);
        if self.conflict.is_some() {
            self.conflict_panel(ctx);
            return None;
        }
        if self.crop.is_some() {
            self.crop_panel(ctx);
            return None;
        }
        if self.pick_check.is_some() {
            self.pick_check_panel(ctx);
            return None;
        }
        if self.delivery.review.is_some() {
            self.proof_review_panel(ctx);
            return None;
        }
        if self.sync.open() {
            self.sync_panel(ctx);
            return None;
        }
        if self.archive.is_some() {
            self.archive_panel(ctx);
            return None;
        }
        if self.rejects.is_some() {
            self.rejects_panel(ctx);
            return None;
        }
        if self.decisions.is_some() {
            self.decisions_panel(ctx);
            return None;
        }
        if self.import_check.open {
            self.import_check_panel(ctx);
            return None;
        }
        if self.restore.is_some() {
            self.restore_panel(ctx);
            return None;
        }
        if self.reconnect.is_some() {
            self.reconnect_panel(ctx);
            return None;
        }
        if self.stack_browser.is_some() {
            self.stack_panel(ctx);
            return None;
        }
        if self.missing_review.is_some() {
            self.missing_panel(ctx);
            return None;
        }
        if self.preset_review.is_some() {
            self.preset_review_panel(ctx);
            return None;
        }
        let aligning = self.order.aligning();
        if !aligning
            && self.preview_settings.is_none()
            && !self.migration.open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Comma))
        {
            self.open_preview_settings(ctx);
        }
        if self.preview_settings.is_some() {
            self.preview_panel(ctx);
            return None;
        }
        if !aligning && self.hidden && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hidden = false;
        }
        if !aligning && self.ready() && !self.migration.open {
            if let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|d| d.path.clone()))
            {
                if path.is_dir() {
                    self.open(ctx, path.display().to_string())
                } else if path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("lrcat"))
                {
                    self.migration.begin(path)
                } else {
                    self.fault = "Drop a folder or Lightroom Classic catalog here.".into()
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O)) {
                self.choose_folder(ctx)
            }
        }
        let loading = matches!(self.job.as_ref().map(|j| &j.kind), Some(Task::Open));
        if !aligning && !loading {
            self.shortcuts(ctx)
        }
        let setup = self.migration.open || self.root.is_empty() || loading;
        if !self.hidden || setup {
            TopBottomPanel::top("workspace")
                .exact_height(42.)
                .frame(side(ctx).inner_margin(Margin::symmetric(12, 0)))
                .show(ctx, |ui| self.header(ui, card));
        }
        if !setup && !self.hidden && self.order.matching_drift() && self.reviewing() {
            TopBottomPanel::top("clock-drift")
                .frame(side(ctx))
                .show(ctx, |ui| self.drift_bar(ui));
        }
        if !setup && !self.hidden && self.filters_open {
            egui::TopBottomPanel::top("photo-filters")
                .frame(side(ctx).inner_margin(Margin::symmetric(12, 5)))
                .show(ctx, |ui| self.filter_bar(ui));
        }
        if !self.fault.is_empty() {
            TopBottomPanel::top("issues")
                .frame(side(ctx))
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(ui.visuals().error_fg_color, &self.fault);
                        if self.blocked {
                            if ui.button("Retry save").clicked() {
                                self.blocked = false;
                                self.fault.clear()
                            }
                            if ui.button("Discard pending edits…").clicked()
                                && rfd::MessageDialog::new()
                                    .set_title("Discard unsaved edits?")
                                    .set_description(
                                        "Reload the folder and lose all pending changes?",
                                    )
                                    .set_buttons(rfd::MessageButtons::YesNo)
                                    .show()
                                    == rfd::MessageDialogResult::Yes
                            {
                                self.pending.clear();
                                self.blocked = false;
                                self.open(ctx, self.root.clone());
                            }
                        } else if ui.button("Dismiss").clicked() {
                            self.fault.clear()
                        }
                    });
                });
        }
        if setup {
            egui::CentralPanel::default()
                .frame(side(ctx))
                .show(ctx, |ui| {
                    if loading {
                        ui.centered_and_justified(|ui| ui.spinner());
                    } else if self.migration.open {
                        self.migration(ui)
                    } else {
                        self.welcome(ui)
                    }
                });
        } else {
            self.pictures.board.active = self.develop_scopes();
            if !self.hidden {
                SidePanel::right("tool-rail")
                    .resizable(false)
                    .exact_width(sidebars::RAIL)
                    .frame(
                        Frame::new()
                            .fill(ctx.style().visuals.panel_fill)
                            .inner_margin(Margin::symmetric(6, 10)),
                    )
                    .show(ctx, |ui| self.rail(ui));
                let [sources, inspector] = self.panel_widths(ctx);
                self.layout.inspector_folded = self.right && inspector == 0.;
                if sources > 0. {
                    SidePanel::left("sources")
                        .resizable(false)
                        .exact_width(sources)
                        .frame(side(ctx))
                        .show(ctx, |ui| {
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .id_salt((self.module as u8, self.drawer as u8))
                                .show(ui, |ui| self.left_panel(ui));
                            self.divider(ui, sidebars::Side::Sources, sources);
                        });
                }
                if inspector > 0. {
                    SidePanel::right("inspector")
                        .resizable(false)
                        .exact_width(inspector)
                        .frame(side(ctx).inner_margin(0))
                        .show(ctx, |ui| {
                            ScrollArea::vertical()
                                .id_salt((self.module as u8, self.info_open, self.local.panel_id()))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    // Leave the floating scrollbar in the outer gutter.
                                    // The inspector's values and plots use the inset width.
                                    Frame::new()
                                        .inner_margin(Margin::symmetric(21, 0))
                                        .show(ui, |ui| self.inspector(ui));
                                });
                            self.divider(ui, sidebars::Side::Inspector, inspector);
                        });
                }
                TopBottomPanel::bottom("controls")
                    .exact_height(46.)
                    .frame(side(ctx).inner_margin(Margin::symmetric(10, 7)))
                    .show(ctx, |ui| self.toolbar(ui));
                if !self.hide_strip && self.view != View::Grid {
                    self.filmstrip_panel(ctx);
                }
            }
            // A delayed UI pass may receive the last motion and pointer-up
            // together. Attribute release to the inspector's final revision
            // before the canvas can record its first matching frame.
            self.pictures.trace_release(ctx);
            egui::CentralPanel::default()
                .frame(Frame::new().inner_margin(if self.view == View::Grid { 8 } else { 18 }))
                .show(ctx, |ui| {
                    let area = ui.available_rect_before_wrap();
                    self.canvas(ui);
                    if self.develop_scopes() && !self.hidden {
                        self.show_scopes(ui, Some(area));
                    }
                });
        }
        self.save_sidebars(ctx);
        if aligning {
            self.clock_panel(ctx);
            return None;
        }
        if self.ready() {
            self.tools_page.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn photo_panels_leave_the_cleared_background_visible_in_both_themes() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room {
            root: "test".into(),
            ..Default::default()
        };
        room.select_module(Module::Cull);
        for (mode, gray) in [(egui::Theme::Dark, 29), (egui::Theme::Light, 220)] {
            ctx.set_theme(mode);
            for high in [false, true] {
                theme::appearance(&ctx, high);
                for (w, h) in [(640., 480.), (1220., 800.)] {
                    let output = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(w, h),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            room.show(ctx, false);
                        },
                    );
                    assert_eq!(surfaces(&ctx), Color32::from_gray(gray));
                    // Both the central panel and the resizable filmstrip used
                    // to emit solid rectangles in the window clear colour.
                    assert!(!output.shapes.iter().any(|shape| matches!(
                        &shape.shape, egui::Shape::Rect(r)
                        if r.rect.width() >= 200. && r.rect.height() >= 70.
                            && r.fill == Color32::from_gray(gray)
                    )));
                }
            }
        }
    }

    #[test]
    fn compact_windows_borrow_filmstrip_height_without_erasing_pointer_resizes() {
        use egui::{pos2, vec2, Event, PointerButton, Rect};
        for scale in [1., 1.25, 1.5, 2.] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(Default::default(), |_| {});
            let mut room = Room::default();
            let mut frame = |height, events| {
                let mut strip = Rect::NOTHING;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(640., height))),
                        events,
                        ..Default::default()
                    },
                    |ctx| strip = room.filmstrip_panel(ctx),
                );
                strip
            };
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            };
            let original = frame(800., vec![]);
            assert!((original.height() - 136.).abs() <= 1.);
            let start = original.center_top();
            let end = start - vec2(0., 24.);
            frame(800., vec![Event::PointerMoved(start), button(start, true)]);
            frame(800., vec![Event::PointerMoved(end)]);
            let chosen = frame(800., vec![button(end, false)]).height();
            assert!((chosen - 160.).abs() <= 2., "{chosen}");
            for _ in 0..20 {
                for h in [480., 340., 440., 800.] {
                    let actual = frame(h, vec![]).height();
                    assert!(
                        (actual - chosen.min(h * 0.27)).abs() <= 2.,
                        "{scale} {h} {actual}"
                    );
                }
            }
            // An intentional resize while compact replaces the wide choice.
            let start = frame(400., vec![]).center_top();
            let end = start + vec2(0., 20.);
            frame(400., vec![Event::PointerMoved(start), button(start, true)]);
            frame(400., vec![Event::PointerMoved(end)]);
            frame(400., vec![button(end, false)]);
            let chosen = frame(800., vec![]).height();
            assert!((chosen - 88.).abs() <= 2., "{chosen}");
            assert!(room.pending.is_empty());
        }
    }

    #[test]
    fn switching_modules_restores_the_expected_panels() {
        let mut room = Room::default();
        for (module, left, right) in [
            (Module::Library, true, false),
            (Module::Develop, false, true),
            (Module::Cull, true, true),
            (Module::Deliver, false, true),
        ] {
            room.info_open = true;
            room.select_module(module);
            assert_eq!((room.left, room.right), (left, right));
            assert!(!room.info_open);
            assert_eq!(room.view == View::Grid, module == Module::Library);
        }
    }
}
