//! A single set of measurements feeds every plot, regardless of placement.
use super::float::{Panel, Place};
use super::*;
use egui::{Rect, Sense, UiBuilder};

pub(in crate::darkroom) struct Input<'a> {
    pub(in crate::darkroom) tile: Option<Arc<Histogram>>,
    pub(in crate::darkroom) row: &'a Value,
    pub(in crate::darkroom) mask: Option<(&'a str, usize)>,
    pub(in crate::darkroom) before: bool,
    pub(in crate::darkroom) grid: bool,
}

pub(in crate::darkroom) struct Board {
    panel: Panel,
    count: usize,
    extra: [Mode; 3],
    plots: [Monitor; 4],
    reader: Reader,
    opacity: u8,
    intensity: u8,
    pub(in crate::darkroom) active: bool,
}
impl Default for Board {
    fn default() -> Self {
        Self {
            panel: Panel::default(),
            count: 1,
            extra: [Mode::Waveform, Mode::Parade, Mode::Vector],
            plots: Default::default(),
            reader: Default::default(),
            opacity: 94,
            intensity: 100,
            active: false,
        }
    }
}

impl Board {
    pub(in crate::darkroom) fn clear(&mut self) {
        self.reader = Reader::default();
        self.plots = Default::default();
    }

    pub(in crate::darkroom) fn mode(&self, ctx: &Context) -> Mode {
        let primary = preview::Preferences::get(ctx).scope;
        if !self.active {
            return primary;
        }
        if self.panel.place == Place::Hidden {
            return Mode::Histogram;
        }
        self.extra[..self.count - 1]
            .iter()
            .copied()
            .find(|m| *m != Mode::Histogram)
            .unwrap_or(primary)
    }

    pub(in crate::darkroom) fn needs_clean_photo(&self) -> bool {
        self.active && self.panel.place != Place::Hidden && !self.reader.enabled
    }

    pub(in crate::darkroom) fn floating(&self) -> bool {
        self.active && self.panel.place == Place::Float
    }

    pub(in crate::darkroom) fn shortcut(&mut self, ctx: &Context) -> bool {
        self.panel.shortcut(ctx, self.count)
    }

    pub(in crate::darkroom) fn reveal(&mut self) {
        if self.panel.place == Place::Hidden {
            self.panel.place = Place::Dock;
        }
    }

    fn header(&mut self, ui: &mut Ui, rect: Option<Rect>) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().interact_size = vec2(20., 24.);
            ui.spacing_mut().button_padding = vec2(5., 3.);
            ui.spacing_mut().item_spacing.x = 4.;
            let floating = rect.is_some();
            if let Some(rect) = rect {
                self.panel
                    .title(ui, (ui.available_width() - 166.).max(48.), rect);
            } else if ui.available_width() > 221. {
                theme::label(ui, "Scopes");
            }
            for n in [1, 2, 4] {
                if ui
                    .add_sized(
                        [23., 24.],
                        egui::SelectableLabel::new(self.count == n, n.to_string()),
                    )
                    .on_hover_text(if n == 1 {
                        "One plot".into()
                    } else {
                        format!("{n} plots")
                    })
                    .clicked()
                {
                    self.count = n;
                    for slot in &mut self.plots[n..] {
                        *slot = Monitor::default();
                    }
                }
            }
            if ui
                .button(if floating { "Dock" } else { "Float" })
                .on_hover_text(if floating {
                    "Dock in the inspector · F7"
                } else {
                    "Float over photo · F7"
                })
                .clicked()
            {
                self.panel.place = if floating { Place::Dock } else { Place::Float };
            }
            ui.menu_button("…", |ui| {
                ui.set_min_width(184.);
                if ui.button("Hide scopes").clicked() {
                    self.panel.place = Place::Hidden;
                    ui.close_menu();
                }
                ui.separator();
                ui.label("Trace intensity");
                ui.add(egui::Slider::new(&mut self.intensity, 25..=100).suffix("%"));
                if floating {
                    ui.label("Background opacity");
                    ui.add(egui::Slider::new(&mut self.opacity, 45..=100).suffix("%"));
                    if ui
                        .button("Reset position and size")
                        .on_hover_text("Alt + Home")
                        .clicked()
                    {
                        self.panel.reset();
                        ui.close_menu();
                    }
                }
            })
            .response
            .on_hover_text("Scope settings");
        });
    }

    pub(in crate::darkroom) fn dock(&mut self, ui: &mut Ui, input: Input<'_>) {
        if self.active {
            match self.panel.place {
                Place::Dock => self.header(ui, None),
                Place::Float => {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Dock scopes").on_hover_text("F7").clicked() {
                            self.panel.place = Place::Dock;
                        }
                        if ui.button("Hide").clicked() {
                            self.panel.place = Place::Hidden;
                        }
                    });
                    return;
                }
                Place::Hidden => {
                    if ui.button("Show scopes").clicked() {
                        self.reveal();
                    }
                    return;
                }
            }
        }
        self.body(ui, input, None);
    }

    pub(in crate::darkroom) fn overlay(&mut self, ctx: &Context, area: Rect, input: Input<'_>) {
        if area.width() < 160. || area.height() < 72. {
            return;
        }
        let rect = self.panel.rect(area, self.count);
        egui::Area::new(egui::Id::new("develop-scopes"))
            .order(egui::Order::Middle)
            .movable(false)
            .sense(Sense::click_and_drag())
            .constrain(false)
            .fixed_pos(rect.min)
            .default_size(rect.size())
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                let rect = Rect::from_min_size(ui.min_rect().min, rect.size());
                ui.set_clip_rect(rect);
                let opacity = f32::from(self.opacity) / 100.;
                ui.painter().rect(
                    rect,
                    8.,
                    ui.visuals().panel_fill.gamma_multiply(opacity),
                    ui.visuals().widgets.noninteractive.bg_stroke,
                    egui::StrokeKind::Inside,
                );
                let mut inside = ui.new_child(UiBuilder::new().max_rect(rect.shrink(9.)));
                inside.spacing_mut().item_spacing.y = 4.;
                inside.spacing_mut().interact_size.y = 24.;
                self.header(&mut inside, Some(rect));
                let height = inside.available_height();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(&mut inside, |ui| {
                        self.body(ui, input, Some(height));
                    });
                self.panel.edges(ui, rect);
            });
    }

    fn body(&mut self, ui: &mut Ui, input: Input<'_>, height: Option<f32>) {
        let prefs = preview::Preferences::get(ui.ctx());
        let count = if self.active { self.count } else { 1 };
        let top = ui.cursor().top();
        let mask = input.mask.filter(|_| self.reader.control(ui));
        let data = if let Some((root, index)) = mask {
            ui.scope(|ui| {
                ui.set_min_height(
                    2. * ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y,
                );
                self.reader.show(ui, root, input.row, index)
            })
            .inner
        } else {
            input.tile
        };
        if self.active {
            let source = if mask.is_some() {
                "Mask"
            } else if input.before {
                "Before"
            } else {
                "Fit"
            };
            ui.label(
                RichText::new(format!("{source}   ·   sRGB   ·   0–255"))
                    .size(11.)
                    .color(theme::sub(ui)),
            );
        }
        let columns = if count > 1 && ui.available_width() >= 360. {
            2
        } else {
            1
        };
        let gap = 6.;
        let rows = count / columns;
        let width = (ui.available_width() - gap * (columns - 1) as f32) / columns as f32;
        let height = height.map(|space| {
            let overhead = ui.cursor().top() - top;
            ((space - overhead - gap * (rows - 1) as f32) / rows as f32).max(114.)
        });
        let origin = ui.cursor().min;
        let stride = height.unwrap_or(158.);
        let mut bottom = origin.y;
        for i in 0..count {
            let position = origin
                + vec2(
                    (i % columns) as f32 * (width + gap),
                    (i / columns) as f32 * (stride + gap),
                );
            let cell = Rect::from_min_size(position, vec2(width, stride));
            let mut cell_ui = ui.new_child(UiBuilder::new().id_salt(("plot", i)).max_rect(cell));
            cell_ui.spacing_mut().interact_size.y = 24.;
            cell_ui.spacing_mut().item_spacing.y = 4.;
            let mode = if input.grid {
                Mode::Histogram
            } else if i == 0 {
                prefs.selector(&mut cell_ui)
            } else {
                let mode = &mut self.extra[i - 1];
                mode.select(&mut cell_ui);
                *mode
            };
            let plot = Plot {
                height: if height.is_some() || count > 1 {
                    cell_ui.available_height().max(80.)
                } else {
                    mode.height(&cell_ui)
                },
                intensity: f32::from(self.intensity) / 100.,
                opacity: if height.is_some() {
                    f32::from(self.opacity) / 100.
                } else {
                    1.
                },
            };
            if mode == Mode::Histogram {
                self.plots[i] = Monitor::default();
                Histogram::draw(&mut cell_ui, data.as_deref(), prefs.channel, plot);
            } else {
                self.plots[i].draw(&mut cell_ui, mode, data.as_deref(), plot);
            }
            bottom = bottom.max(cell_ui.min_rect().bottom());
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(
            origin,
            pos2(origin.x + ui.available_width(), bottom),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton};

    fn input<'a>(row: &'a Value, tile: &Arc<Histogram>) -> Input<'a> {
        Input {
            tile: Some(tile.clone()),
            row,
            before: false,
            mask: None,
            grid: false,
        }
    }

    #[test]
    fn docked_layouts_fit_and_secondary_plots_request_spatial_bins() {
        let ctx = Context::default();
        theme::install(&ctx);
        let row = json!({"settings":{}});
        let tile = Arc::new(Histogram::measure(&[0, 127, 255], Some(1)));
        let mut board = Board {
            active: true,
            ..Default::default()
        };
        for count in [1, 2, 4] {
            board.count = count;
            assert_eq!(board.mode(&ctx) == Mode::Histogram, count == 1);
            for (width, theme) in [(184., egui::Theme::Light), (368., egui::Theme::Dark)] {
                ctx.set_theme(theme);
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 1000.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let body = ui.vertical(|ui| {
                                ui.set_width(width);
                                board.dock(ui, input(&row, &tile));
                            });
                            assert!(
                                body.response.rect.width() <= width + 1.,
                                "{:?} at {width}",
                                body.response.rect
                            );
                        });
                    },
                );
            }
        }
        board.extra = [Mode::Histogram; 3];
        assert_eq!(board.mode(&ctx), Mode::Histogram);
        board.extra[2] = Mode::Vector;
        assert_eq!(board.mode(&ctx), Mode::Vector);
        board.panel.place = Place::Hidden;
        assert_eq!(board.mode(&ctx), Mode::Histogram);
        board.reveal();
        assert_eq!(board.mode(&ctx), Mode::Vector);
        assert_eq!(Arc::strong_count(&tile), 1);
    }

    #[test]
    fn overlay_owns_drags_and_reuses_the_three_density_textures() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut board = Board {
            active: true,
            count: 4,
            ..Default::default()
        };
        board.panel.place = Place::Float;
        let bounds = Rect::from_min_size(pos2(20., 30.), vec2(880., 650.));
        let mut chart = Vec::new();
        for v in 0..=255 {
            chart.extend([v; 3]);
        }
        chart.extend([255, 0, 0, 0, 255, 0, 0, 0, 255]);
        let tile = Arc::new(Histogram::region(&chart, Some(259), Some(&[255; 259])));
        let row = json!({"settings":{}});
        let frame = |board: &mut Board, events: Vec<Event>| {
            let output = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(bounds.expand(15.)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let photo =
                            ui.interact(bounds, ui.id().with("photo"), Sense::click_and_drag());
                        assert!(
                            !photo.dragged()
                                && !photo.clicked()
                                && !photo.is_pointer_button_down_on()
                        );
                        board.overlay(ctx, bounds, input(&row, &tile));
                    });
                },
            );
            output
                .textures_delta
                .set
                .iter()
                .filter(|(_, d)| d.image.size()[1] == 128 || d.image.size() == [129, 129])
                .count()
        };
        frame(&mut board, vec![]);
        frame(&mut board, vec![]);
        let r = board.panel.rect(bounds, 4);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let origin = r.min + vec2(50., 20.);
        let end = origin + vec2(-120., 45.);
        for events in [
            vec![Event::PointerMoved(origin)],
            vec![press(origin, true)],
            vec![Event::PointerMoved(end)],
            vec![press(end, false)],
            vec![],
        ] {
            assert_eq!(frame(&mut board, events), 0);
        }
        assert_eq!(board.panel.rect(bounds, 4).min, r.min + (end - origin));
        let x = board.panel.rect(bounds, 4).center();
        assert_eq!(
            frame(
                &mut board,
                vec![Event::PointerMoved(x), press(x, true), press(x, false)]
            ),
            0
        );
        assert_eq!(Arc::strong_count(&tile), 1);
    }
}
