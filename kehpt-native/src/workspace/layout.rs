//! Tools sidebar, shoot switcher, activity and page routing.
use super::*;
impl Workspace {
    fn steps(&self, ui: &mut Ui) {
        ui.label(RichText::new("Moving Your Files").font(bold(18.)));
        for (i, (title, text)) in [
            (
                "Verify",
                if self.recover_drive {
                    "Start with a deep scan of the original drive."
                } else {
                    "Verify the originals before moving your shoot."
                },
            ),
            (
                "Move",
                "Move the entire folder, including hidden files. Keep names and subfolders intact.",
            ),
            (
                "Check",
                "Select the new location and check that every file matches.",
            ),
            (
                "Reconnect",
                "Kehpt backs up your catalogue before updating the links.",
            ),
        ]
        .iter()
        .enumerate()
        {
            ui.add_space(10.);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 14., theme::raised(ui));
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    i + 1,
                    bold(14.),
                    theme::accent(ui),
                );
                label(ui, title);
            });
            note(ui, *text);
        }
    }

    pub(super) fn select_shoot(&mut self, path: String) {
        if path != self.shoot {
            self.studio = Default::default();
            self.camera_icc.clear();
            self.fav.clear();
            self.prices.clear();
            self.dest.clear();
            self.rename_plan = None;
            self.move_review = None;
            self.shoot = path;
            self.train_confirm = false;
            self.track_repairs = false;
            self.share_keywords = false;
            self.face_search = false;
            self.new_location.clear();
            self.editor_copies.clear();
            self.open_original = false;
        }
    }
    fn switcher(&mut self, ctx: &egui::Context) {
        if !self.switching {
            return;
        }
        let frame = Frame::popup(&ctx.style()).inner_margin(20);
        let dialog = egui::Modal::new(egui::Id::new("open-shoot"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 64.).clamp(250., 440.));
                ui.heading("Open Shoot");
                note(ui, "Use the same folder in Cull, Review and Deliver.");
                folder(ui, "Shoot folder", &mut self.next_shoot);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.switching = false;
                        return;
                    }
                    let ready = !self.next_shoot.trim().is_empty();
                    if primary(ui, "Open", ready)
                        || (ready
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && !ui.ctx().wants_keyboard_input())
                    {
                        self.select_shoot(self.next_shoot.trim().to_owned());
                        if self.page > 2 {
                            self.page = 0;
                        }
                        self.switching = false;
                    }
                });
            });
        if dialog.should_close() {
            self.switching = false;
        }
    }

    fn activity(&mut self, ctx: &egui::Context) {
        if let Some(status) = &self.progress {
            status.show(ctx);
            return;
        }
        if self.message.is_empty() && self.job.is_none() && self.session.is_none() {
            return;
        }
        egui::TopBottomPanel::bottom("activity")
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.job.is_some() {
                        ui.spinner();
                        label(ui, "Working…");
                    } else if let Some(s) = &self.session {
                        if let Some(url) = &s.url {
                            ui.hyperlink_to("Return to open session", url);
                        } else {
                            ui.spinner();
                        }
                        if ui.button("End session").clicked() {
                            self.session = None;
                            self.strip.invalidate();
                            self.message.clear();
                        }
                    } else {
                        ui.colored_label(
                            if self.error {
                                ui.visuals().error_fg_color
                            } else if self.needs_review {
                                ui.visuals().warn_fg_color
                            } else if self.stopped {
                                theme::paper(ui)
                            } else {
                                theme::success(ui)
                            },
                            if self.error {
                                "Couldn’t finish"
                            } else if self.needs_review {
                                "Needs review"
                            } else if self.stopped {
                                "Stopped"
                            } else {
                                "Complete"
                            },
                        );
                        if ui.button("Dismiss").clicked() {
                            self.message.clear();
                        }
                    }
                });
                if !self.message.is_empty() {
                    ScrollArea::vertical().max_height(88.).show(ui, |ui| {
                        ui.label(&self.message);
                    });
                }
            });
    }

    fn offer(&mut self, ctx: &egui::Context) {
        if let Some(o) = self.assistant.offer().cloned() {
            egui::TopBottomPanel::top("card")
                .frame(
                    Frame::new()
                        .fill(ctx.style().visuals.window_fill)
                        .inner_margin(12),
                )
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        label(ui, &format!("Card connected   ·   {}", o.card));
                        if o.remembered {
                            note(
                                ui,
                                format!(
                                    "Suggested destination   {}   /   {}",
                                    o.library,
                                    assistant::FORMATS[o.format].0
                                ),
                            );
                        }
                        if ui.button("Review import").clicked() {
                            self.page = 3;
                            self.card = o.card;
                            self.library = o.library;
                            self.backup = o.backup;
                            self.use_backup = !self.backup.is_empty();
                            self.import_format = o.format;
                            self.assistant.dismiss();
                        } else if ui.button("Dismiss").clicked() {
                            self.assistant.dismiss();
                        }
                    });
                });
        }
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) {
        let busy = self.job.is_some() || self.session.is_some();
        self.strip.picks.locked = busy;
        if !self.smoke {
            self.assistant.update(ctx);
        }
        let old_page = self.page;
        if self.navigation.show(
            ctx,
            &mut self.page,
            &self.shoot,
            !busy && !self.switching,
            self.studio.open,
        ) {
            self.next_shoot = self.shoot.clone();
            self.switching = true;
        }
        if old_page != self.page {
            if old_page == 1 {
                self.studio.pause();
            }
            self.train_confirm = false;
        }
        self.activity(ctx);
        self.switcher(ctx);
        let video = self.page == 2 && self.format == 3;
        let film = self.page == 2 && self.format == 4;
        self.film
            .update_playback(ctx, film && !busy && !self.switching);
        let preview = film && self.film.has_preview();
        if !busy && !self.switching {
            self.offer(ctx);
            if let Some(path) =
                ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
            {
                if self.page == 1 && self.studio.open && path.is_file() {
                    self.studio.choose(ctx.input(|i| {
                        i.raw
                            .dropped_files
                            .iter()
                            .filter_map(|f| f.path.as_ref())
                            .map(|p| p.display().to_string())
                            .collect()
                    }));
                } else if video {
                    if path.is_file() {
                        self.select_clip(&path);
                    }
                } else if path.is_dir() {
                    let dir = path.display().to_string();
                    match self.page {
                        3 => self.card = dir,
                        4 => self.volume = dir,
                        5 => self.new_location = dir,
                        _ => self.select_shoot(dir),
                    }
                }
            }
        }
        match self.page {
            2 if video => self.strip.update(ctx, &self.video_file, strip::Mode::Video),
            3 => self.strip.update(ctx, &self.card, strip::Mode::Source),
            4 => self.strip.update(ctx, "", strip::Mode::Library),
            5 => self.strip.invalidate(),
            _ => self.strip.update(ctx, &self.shoot, strip::Mode::Shoot),
        }
        let margin = if ctx.available_rect().width() < 1040. {
            16
        } else {
            28
        };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(margin),
            )
            .show(ctx, |ui| {
                let browse_card = self.page == 3 && !self.strip.sheet.tiles.is_empty();
                if (busy && !browse_card) || self.switching {
                    ui.disable();
                }
                let area = ui.max_rect();
                let width = area.width().min(1430.);
                let gap = 24.;
                let empty = match self.page {
                    0..=2 if !video && !preview && !(self.page == 1 && self.studio.open) => {
                        self.shoot.is_empty()
                    }
                    3 => self.card.is_empty(),
                    _ => false,
                };
                let narrow = empty || width < 790. || area.height() < 390.;
                let form = if narrow {
                    width.min(580.)
                } else {
                    (width * 0.44).clamp(420., 500.)
                };
                let mut right = Rect::from_center_size(area.center(), vec2(form, area.height()));
                if !narrow {
                    right = right.translate(vec2((width - form) / 2., 0.));
                    let left = Rect::from_min_max(
                        area.center_top() - vec2(width / 2., 0.),
                        right.left_bottom() - vec2(gap, 0.),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
                        if preview {
                            self.film.stage(ui, false);
                        } else if self.page == 1 && self.studio.open {
                            self.studio.stage(ui);
                        } else if self.page < 4 {
                            let path = if video {
                                &self.video_file
                            } else if self.page == 3 {
                                &self.card
                            } else {
                                &self.shoot
                            };
                            if canvas::stage(ui, self.page, path, &mut self.strip, video, busy)
                                && !busy
                            {
                                if video {
                                    self.choose_clip()
                                } else if self.page == 3 {
                                    browse("Source folder", &mut self.card);
                                } else {
                                    let mut folder = self.shoot.clone();
                                    browse("Open shoot", &mut folder);
                                    self.select_shoot(folder);
                                }
                            }
                        } else {
                            card(ui).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height((left.height() - 40.).max(60.));
                                ScrollArea::vertical()
                                    .id_salt("context")
                                    .max_height(left.height() - 40.)
                                    .show(ui, |ui| {
                                        if self.page == 4 {
                                            self.catalogue(ui);
                                        } else {
                                            self.steps(ui);
                                        }
                                    });
                            });
                        }
                    });
                }
                ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
                    let form_height = if self.page == 3 {
                        (ui.available_height() - 100.).max(80.)
                    } else {
                        ui.available_height()
                    };
                    ScrollArea::vertical()
                        .max_height(form_height)
                        .id_salt(("settings", self.page))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.page == 1 && self.studio.open {
                                if narrow {
                                    self.studio.stage(ui);
                                }
                            } else {
                                let (title, description) = [
                                    (
                                        "Cull Photos",
                                        "Choose how many photos to keep from each shoot.",
                                    ),
                                    (
                                        "Review Photos",
                                        "Compare similar frames, rate photos and edit your picks.",
                                    ),
                                    if film {
                                        ("Deliver a Film", "Build a timeline, preview frames and export a movie.")
                                    } else if video {
                                        ("Deliver Video", "Prepare a review copy of a video clip.")
                                    } else {
                                        ("Deliver Photos", "Select a format and destination for your finished work.")
                                    },
                                    (
                                        "Import Photos",
                                        "Copy photos into dated folders and verify each copy.",
                                    ),
                                    (
                                        "Add a Source",
                                        "Index a folder or drive to browse its photos offline.",
                                    ),
                                    (
                                        "Reconnect Files",
                                        "Update the links to a folder or drive you moved.",
                                    ),
                                ][self.page];
                                ui.heading(title);
                                note(ui, description);
                                ui.add_space(6.);
                            }
                            if narrow {
                                if self.page == 5 {
                                    ui.collapsing("Four steps to reconnect", |ui| self.steps(ui));
                                }
                                if self.page < 3
                                    && !video
                                    && !film
                                    && self.shoot.is_empty()
                                    && !(self.page == 1 && self.studio.open)
                                {
                                    card(ui).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            label(ui, "No Shoot Open");
                                            if ui.button("Open Shoot…").clicked() {
                                                self.next_shoot.clear();
                                                self.switching = true;
                                            }
                                        });
                                        note(ui, "Open a folder or drop it here to get started.");
                                    });
                                }
                                if preview {
                                    self.film.stage(ui, true);
                                } else if self.page == 3 {
                                    canvas::compact_sheet(ui, &mut self.strip);
                                } else if self.page < 3
                                    && self.strip.available()
                                    && !(self.page == 1 && self.studio.open)
                                {
                                    canvas::compact(ui, &mut self.strip);
                                }
                            }
                            if busy {
                                ui.disable();
                            }
                            match self.page {
                                0 => self.cull(ui),
                                1 => self.review(ui),
                                2 => self.deliver(ui, narrow),
                                3 => self.import(ui),
                                4 => {
                                    self.library(ui);
                                    if narrow {
                                        self.catalogue(ui);
                                    }
                                }
                                _ => self.reconnect(ui),
                            }
                            ui.add_space(22.);
                        });
                    if self.page == 3 {
                        ui.separator();
                        ui.add_enabled_ui(!busy, |ui| self.import_actions(ui));
                    }
                });
            });
    }
}
