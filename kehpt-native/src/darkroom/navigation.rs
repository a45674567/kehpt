//! Keyboard shortcuts, project menu, search and photo controls.
use super::*;
use egui::{vec2, Align, Button, Frame, Layout, Margin};
use icons::{button, Icon};
use panels::surfaces;
fn tab(ui: &mut Ui, title: &str, on: bool) -> bool {
    let fg = if on { accent(ui) } else { theme::sub(ui) };
    ui.add(
        Button::new(RichText::new(title).font(theme::bold(12.)).color(fg))
            .frame(on)
            .fill(if on {
                ui.visuals().widgets.active.bg_fill
            } else {
                Color32::TRANSPARENT
            })
            .stroke(egui::Stroke::NONE),
    )
    .clicked()
}
fn search_id() -> egui::Id {
    egui::Id::new("folder-photo-search")
}

impl Room {
    fn review_key(&mut self, event: &egui::Event) -> bool {
        if self.stack_browser.is_some() {
            return false;
        }
        let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            repeat,
            ..
        } = event
        else {
            return false;
        };
        if self.reviewing()
            && *key == Key::S
            && !self.index.stacks.order.is_empty()
            && (modifiers.matches_exact(egui::Modifiers::NONE)
                || modifiers.matches_exact(egui::Modifiers::SHIFT))
        {
            if !repeat {
                self.stack_shortcut(modifiers.shift);
            }
            return true;
        }
        if *key == Key::Z && modifiers.command && !modifiers.alt && self.reviewing() {
            if !repeat {
                self.undo_action(modifiers.shift);
            }
            return true;
        }
        if self.reviewing()
            && modifiers.matches_exact(egui::Modifiers::SHIFT)
            && matches!(key, Key::C | Key::U)
        {
            if !repeat {
                if *key == Key::C {
                    self.pin_reference();
                } else {
                    self.clear_reference();
                }
            }
            return true;
        }
        if !modifiers.matches_logically(egui::Modifiers::NONE) {
            return false;
        }
        if self.module == Module::Cull && matches!(key, Key::OpenBracket | Key::CloseBracket) {
            if !repeat {
                self.browse_burst(if *key == Key::OpenBracket { -1 } else { 1 });
            }
            return true;
        }
        if self.visible.is_empty() {
            return false;
        }
        match key {
            Key::Home if self.view == View::Grid => self.select(self.visible[0]),
            Key::End if self.view == View::Grid => self.select(*self.visible.last().unwrap()),
            Key::ArrowUp if self.view == View::Grid => self.step_row(-1),
            Key::ArrowDown if self.view == View::Grid => self.step_row(1),
            Key::ArrowRight => self.step(1),
            Key::ArrowLeft => self.step(-1),
            _ => {
                let (field, value) = match key {
                    Key::P => ("flag", json!(1)),
                    Key::X => ("flag", json!(-1)),
                    Key::U => ("flag", json!(0)),
                    Key::Num0 => ("star", json!(0)),
                    Key::Num1 => ("star", json!(1)),
                    Key::Num2 => ("star", json!(2)),
                    Key::Num3 => ("star", json!(3)),
                    Key::Num4 => ("star", json!(4)),
                    Key::Num5 => ("star", json!(5)),
                    Key::Num6 => ("label", json!("Red")),
                    Key::Num7 => ("label", json!("Yellow")),
                    Key::Num8 => ("label", json!("Green")),
                    Key::Num9 => ("label", json!("Blue")),
                    _ => return false,
                };
                // Holding a rating key must not mark subsequent photos as
                // the review advances, including after a filter removes one.
                if !repeat {
                    self.decision(field, value);
                }
            }
        }
        true
    }

    pub(super) fn shortcuts(&mut self, ctx: &Context) {
        if self.migration.open {
            return;
        }
        if !self.root.is_empty()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F))
        {
            self.hidden = false;
            ctx.memory_mut(|m| m.request_focus(search_id()));
            return;
        }
        // egui releases focus on Escape before dispatching the key to widgets.
        if ctx.memory(|m| m.has_focus(search_id()) || m.had_focus_last_frame(search_id()))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.query.clear();
            self.filter();
            ctx.memory_mut(|m| m.surrender_focus(search_id()));
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        // Respect the order of ratings, navigation and undo within a slow
        // frame. Undo can also repopulate an empty filtered review.
        ctx.input_mut(|input| input.events.retain(|event| !self.review_key(event)));
        if self.stack_browser.is_some() || self.visible.is_empty() {
            return;
        }
        let consume = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if !self.reviewing() {
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
            }) {
                self.undo(true)
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
                self.undo(false)
            }
        }
        if self.module == Module::Develop {
            let mods = egui::Modifiers::SHIFT;
            if ctx.input_mut(|i| i.consume_key(mods, Key::C)) {
                self.copy_settings();
                return;
            }
            if ctx.input_mut(|i| i.consume_key(mods, Key::V)) {
                self.review_settings(true);
                return;
            }
        }
        if consume(Key::R) {
            self.begin_crop();
            return;
        }
        if self.pins_available() && consume(Key::I) {
            self.pins.enabled = !self.pins.enabled;
            self.right = true;
            self.hidden = false;
        }
        if self.clipping_available() && consume(Key::J) {
            self.clipping = !self.clipping;
            self.detail.peaking = false;
        }
        if self.module != Module::Deliver
            && !self.detail.enabled
            && preview::Preferences::cycle(ctx, self.view == View::Grid)
        {
            self.hidden = false;
            self.right = true;
            if ctx.screen_rect().width() < 980. {
                self.left = false;
            }
        }
        if consume(Key::K) {
            self.toggle_peaking();
        }
        if self.module == Module::Develop {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::O)) {
                self.local
                    .cycle_mask_view(&self.photos[self.active]["settings"]);
            } else if consume(Key::O) {
                self.local.toggle_overlay();
            }
        }
        if consume(Key::Z) {
            self.toggle_actual_pixels();
        }
        if consume(Key::D) {
            self.select_module(Module::Develop)
        }
        if consume(Key::G) {
            self.select_module(Module::Library)
        }
        if consume(Key::E) {
            self.view = View::Loupe;
        }
        if consume(Key::N) {
            self.view = View::Survey
        }
        if consume(Key::C) {
            self.view = View::Compare;
            self.ensure_candidate();
        }
        if consume(Key::Backslash) || consume(Key::Y) {
            self.before = !self.before;
            self.view = View::Loupe;
        }
        // Tab must reach the delivery form even before it has keyboard focus.
        let delivery_form = self.module == Module::Deliver && self.right && !self.hidden;
        if !delivery_form && consume(Key::Tab) {
            if self.left || self.right {
                self.left = false;
                self.right = false;
            } else {
                self.left = matches!(self.module, Module::Library | Module::Cull);
                self.right = self.module != Module::Library;
            }
        }
        if consume(Key::L)
            || (!delivery_form
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::Tab)))
        {
            self.hidden = !self.hidden
        }
        if consume(Key::F) {
            self.lightbox = !self.lightbox;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.lightbox));
        }
        if consume(Key::Escape) {
            if self.pins.enabled && self.pins_available() {
                self.pins.enabled = false;
                return;
            }
            self.detail = Default::default();
            self.local.reset();
            self.hidden = false;
            self.zoom = 1.;
            self.before = false;
            if self.lightbox {
                self.lightbox = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
    }
    pub(super) fn header(&mut self, ui: &mut Ui, card: bool) {
        let ctx = ui.ctx().clone();
        let compact = ui.available_width() < 840.;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            ui.spacing_mut().interact_size.y = 26.;
            ui.spacing_mut().button_padding = vec2(8., 4.);
            ui.menu_button("☰", |ui| {
                ui.spacing_mut().button_padding = vec2(7., 3.);
                ui.spacing_mut().interact_size.y = 23.;
                ui.spacing_mut().item_spacing.y = 3.;
                if compact && self.reviewing() && !self.root.is_empty() && !self.migration.open {
                    for redo in [false,true] {
                        let (enabled, title) = self.history_action(redo);
                        let label = if redo { "Redo decision" } else { "Undo decision" };
                        if ui.add_enabled(enabled, Button::new(label)).on_hover_text(title).clicked() {
                            self.undo_action(redo);
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                }
                ui.add_enabled_ui(self.ready(), |ui| {
                    if ui.button("Open Folder…").clicked() {
                        self.choose_folder(&ctx);
                        ui.close_menu()
                    }
                    if !self.root.is_empty() && !self.migration.open && ui.button("Archive Project…").clicked() {
                        self.choose_archive(&ctx, false);
                        ui.close_menu();
                    }
                    if !self.migration.open && ui.button("Restore Archive…").clicked() {
                        self.choose_archive(&ctx, true);
                        ui.close_menu();
                    }
                    if !self.recent.is_empty() {
                        ui.menu_button("Open Recent", |ui| {
                            for path in self.recent.clone() {
                                if ui.button(base(&path)).on_hover_text(&path).clicked() {
                                    self.open(&ctx, path);
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                    if ui.button("Continue from Lightroom…").clicked() {
                        self.choose_catalog();
                        ui.close_menu()
                    }
                    if self.info["project"]["catalog"].is_string()
                        && ui.button("Refresh from Lightroom…").clicked()
                    {
                        self.migration = Migration::existing(&self.info["project"], &self.root, false);
                        ui.close_menu()
                    }
                    if !self.root.is_empty()
                        && !self.migration.open
                        && ui.button("Reconnect Edits…").clicked()
                    {
                        self.scan_edits(&ctx);
                        ui.close_menu()
                    }
                    if !self.root.is_empty() && !self.migration.open {
                        if !self.visible.is_empty() && self.photos.get(self.active).is_some()
                            && ui.button("Restore Edits for Selected Photo…").clicked()
                        {
                            let path = string(&self.photos[self.active], "path").to_owned();
                            self.check_backups(&ctx, Some(path));
                            ui.close_menu()
                        }
                        if ui.button("Restore Edits in Project…").clicked() {
                            self.scan_backups(&ctx);
                            ui.close_menu()
                        }
                    }
                    if self.info["classic_database"] == true
                        && !self.migration.open
                        && ui.button("Review Classic Picks…").clicked()
                    {
                        self.scan_decisions(&ctx);
                        ui.close_menu()
                    }
                    if !self.root.is_empty() && ui.button("Reload from Folder").clicked() {
                        self.open(&ctx, self.root.clone());
                        ui.close_menu()
                    }
                    if ui.button("Import from Card…").clicked() {
                        self.tools_page = Some(3);
                        ui.close_menu()
                    }
                    ui.separator();
                    ui.menu_button("More tools", |ui| {
                        for (title, page) in [
                            ("AI Culling", 0),
                            ("Classic Review and Studio", 1),
                            ("Proofs, Film and Batch Delivery", 2),
                            ("Drive Search and Indexing", 4),
                            ("Reconnect Files", 5),
                        ] {
                            if ui.button(title).clicked() {
                                self.tools_page = Some(page);
                                ui.close_menu()
                            }
                        }
                    });
                });
                ui.separator();
                if ui.button("Preview settings…").on_hover_text("Ctrl+, or ⌘,").clicked() {
                    self.open_preview_settings(&ctx);
                    ui.close_menu();
                }
                egui::widgets::global_theme_preference_buttons(ui);
                if ui.checkbox(&mut self.high, "High contrast").changed() {
                    theme::appearance(&ctx, self.high)
                }
                if ui.checkbox(&mut self.left, "Show sources").changed()
                    && self.left
                    && ctx.screen_rect().width() < 980.
                {
                    self.right = false;
                }
                if ui.checkbox(&mut self.right, "Show inspector").changed()
                    && self.right
                    && ctx.screen_rect().width() < 980.
                {
                    self.left = false;
                }
                if !self.root.is_empty() && ui.button("Lights out   L").clicked() {
                    self.hidden = true;
                    ui.close_menu()
                }
            });
            if card && self.ready() && ui.button("Card detected").clicked() {
                self.tools_page = Some(3);
            }
            if self.root.is_empty() || self.migration.open {
                ui.label(RichText::new("Kehpt").font(theme::bold(15.)));
                return;
            }
            if button(ui, Icon::Sidebar, "Toggle sidebar", self.left, 28.) {
                self.left = !self.left;
                if self.left && ctx.screen_rect().width() < 980. {
                    self.right = false;
                }
            }
            if !compact {
                for (redo,icon) in [(false,Icon::Back),(true,Icon::Forward)] {
                    let (enabled, title) = self.history_action(redo);
                    ui.add_enabled_ui(enabled, |ui| {
                        if button(ui,icon,&title,false,28.) {
                            self.undo_action(redo)
                        }
                    });
                }
            }
            if ui.available_width() > 880. {
                ui.add_space(10.);
                ui.add_sized(
                    [115., 23.],
                    egui::Label::new(RichText::new(base(&self.root)).color(theme::sub(ui)))
                        .truncate(),
                )
                .on_hover_text(&self.root);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(
                    ui,
                    Icon::Share,
                    "Deliver",
                    self.module == Module::Deliver && !self.info_open,
                    28.,
                ) {
                    self.select_module(Module::Deliver);
                }
                for (m, name) in [
                    (Module::Develop, "Develop"),
                    (Module::Cull, "Cull"),
                    (Module::Library, "Library"),
                ] {
                    if tab(ui, name, self.module == m) {
                        self.select_module(m);
                    }
                }
                let avail = ui.available_rect_before_wrap();
                let width = (ctx.screen_rect().width() * 0.4).min(avail.width() - 48.);
                if width > 70. {
                    let pad = (avail.right() - ctx.screen_rect().center().x - width / 2. - 34.)
                        .max(0.)
                        .min(avail.width() - width - 38.);
                    ui.add_space(pad);
                    let filter = ui
                        .menu_button(
                            if self.min_star == 0 {
                                "  ".to_owned()
                            } else {
                                format!("{} ★", self.min_star)
                            },
                            |ui| {
                                ui.set_min_width(128.);
                                for n in 0..=5 {
                                    if ui
                                        .selectable_value(
                                            &mut self.min_star,
                                            n,
                                            if n == 0 {
                                                "All ratings".to_owned()
                                            } else {
                                                format!("{n} ★ and up")
                                            },
                                        )
                                        .clicked()
                                    {
                                        self.filter();
                                        ui.close_menu();
                                    }
                                }
                            },
                        )
                        .response
                        .on_hover_text("Filter by rating");
                    if self.min_star == 0 {
                        icons::paint(
                            ui.painter(),
                            filter.rect.shrink(3.),
                            Icon::Filter,
                            theme::sub(ui),
                        );
                    }
                    let width = width.min(ui.available_width() - 4.);
                    ui.allocate_ui_with_layout(
                        vec2(width, 28.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let rect = ui.max_rect();
                            ui.painter().rect(
                                rect,
                                4.,
                                theme::raised(ui),
                                (1., theme::line(ui)),
                                egui::StrokeKind::Inside,
                            );
                            ui.add_space(8.);
                            let clear = !self.query.is_empty();
                            let padding = if clear { 40. } else { 20. };
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .id(search_id())
                                    .frame(false)
                                    .desired_width((width - padding).max(28.)),
                            );
                            if edit.has_focus() {
                                ui.painter().rect_stroke(rect,4.,(1.5,accent(ui)),egui::StrokeKind::Inside);
                            }
                            if clear && button(ui, Icon::Clear, "Clear search", false, 22.) {
                                self.query.clear();
                                self.filter();
                                edit.request_focus();
                            } else if edit.changed() {
                                self.filter();
                            }
                            if self.query.is_empty() && !edit.has_focus() {
                                let centre = rect.center();
                                if width > 140. {
                                    ui.painter().text(
                                        centre + vec2(10., 0.),
                                        egui::Align2::CENTER_CENTER,
                                        "Search Photos",
                                        egui::FontId::proportional(13.),
                                        theme::sub(ui),
                                    );
                                }
                                let icon = egui::Rect::from_center_size(
                                    centre - vec2(if width > 140. { 49. } else { 0. }, 0.),
                                    vec2(18., 18.),
                                );
                                icons::paint(ui.painter(), icon, Icon::Search, theme::sub(ui));
                            }
                            edit.on_hover_text(if matches!(self.source, Source::Review { .. }) {
                                "Search skipped settings, conversion status, versions and photo metadata. Use quotes for an exact phrase."
                            } else {
                                "Search filenames, keywords, albums, labels and captions. Use quotes for an exact phrase."
                            });
                        },
                    );
                }
            });
        });
    }
    fn ratings(&mut self, ui: &mut Ui, small: bool) {
        ui.add_enabled_ui(self.can_decide(), |ui| {
            let flag = val(&self.photos[self.active], "flag");
            let stars = val(&self.photos[self.active], "star");
            Frame::new()
                .fill(surfaces(ui.ctx()))
                .corner_radius(15.)
                .inner_margin(Margin::symmetric(5, 2))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    for n in 1..=5 {
                        if button(
                            ui,
                            if n <= stars {
                                Icon::StarFilled
                            } else {
                                Icon::Star
                            },
                            &format!("Rate {n} stars"),
                            false,
                            if small { 19. } else { 22. },
                        ) {
                            self.decision("star", json!(if stars == n { 0 } else { n }));
                        }
                    }
                    ui.add_space(6.);
                    for (n, icon, title) in [
                        (1, Icon::FlagPick, "Pick   P"),
                        (-1, Icon::FlagReject, "Reject   X"),
                    ] {
                        if button(ui, icon, title, flag == n, if small { 20. } else { 22. }) {
                            self.decision("flag", json!(if flag == n { 0 } else { n }));
                        }
                    }
                });
        });
    }
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let small = width < 600.;
        let size = if small { 24. } else { 30. };
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().item_spacing.x = 2.;
        ui.spacing_mut().button_padding = vec2(6., 3.);
        ui.horizontal_centered(|ui| {
            for (view, icon, title) in [
                (View::Grid, Icon::GridPhoto, "Grid"),
                (View::Survey, Icon::Survey, "Survey   N"),
                (View::Loupe, Icon::Single, "Loupe   E"),
                (View::Compare, Icon::Compare, "Compare   C"),
            ] {
                if button(ui, icon, title, self.view == view, size) {
                    self.view = view;
                    self.ensure_candidate();
                    self.before = false;
                }
            }
            if width > 690. && self.view != View::Grid {
                ui.add_space(10.);
                ui.label(
                    RichText::new(format!("{} of {}", self.visible.len(), self.photos.len()))
                        .size(11.)
                        .color(theme::sub(ui)),
                );
            }
            if !self.visible.is_empty() {
                if width < 370. {
                    ui.menu_button("★", |ui| {
                        ui.horizontal(|ui| self.ratings(ui, false));
                    })
                    .response
                    .on_hover_text("Rate or flag this photo");
                } else {
                    ui.add_space(
                        (ui.available_width() - width / 2. - if small { 77. } else { 92. }).max(0.),
                    );
                    self.ratings(ui, small);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.view == View::Grid {
                    ui.spacing_mut().slider_width = ui.available_width().clamp(55., 130.);
                    ui.add(egui::Slider::new(&mut self.cell, 120.0..=300.0).show_value(false))
                        .on_hover_text("Thumbnail size");
                } else {
                    if ui.available_width() > 147.
                        && button(
                            ui,
                            Icon::BeforeAfter,
                            "Show original   Y",
                            self.before,
                            size,
                        )
                    {
                        self.before = !self.before;
                    }
                    if button(
                        ui,
                        Icon::Filmstrip,
                        "Toggle filmstrip",
                        !self.hide_strip,
                        size,
                    ) {
                        self.hide_strip = !self.hide_strip;
                        self.scroll = true;
                    }
                    let current = if self.detail.enabled {
                        "1:1"
                    } else if self.zoom > 1. {
                        "2×"
                    } else {
                        "Fit"
                    };
                    egui::ComboBox::from_id_salt("zoom")
                        .width(54.)
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            if matches!(self.view, View::Loupe | View::Compare) {
                                ui.set_min_width(if self.detail.peaking { 212. } else { 134. });
                            }
                            for zoom in ["Fit", "1:1", "2×"] {
                                if zoom == "1:1" && self.view == View::Survey {
                                    continue;
                                }
                                if ui.selectable_label(current == zoom, zoom).clicked() {
                                    self.zoom = if zoom == "2×" { 2. } else { 1. };
                                    if self.detail.enabled != (zoom == "1:1") {
                                        self.detail.toggle(None);
                                    }
                                }
                            }
                            if matches!(self.view, View::Loupe | View::Compare) {
                                ui.separator();
                                self.peaking_control(ui);
                                self.peaking_sensitivity(ui);
                            }
                        })
                        .response
                        .on_hover_text("Zoom · Z for actual pixels · K for focus peaking");
                }
                if ui.available_width() > 150. {
                    ui.add_space(8.);
                    let saving = matches!(self.job.as_ref().map(|j| &j.kind), Some(Task::Save(_)));
                    let remaining = self.pending.len() + usize::from(saving);
                    let status = if remaining > 1 && !self.blocked && (saving || self.job.is_none())
                    {
                        format!(
                            "{} left to save",
                            crate::canvas::quantity(remaining, "edit")
                        )
                    } else {
                        self.message.clone()
                    };
                    ui.add(
                        egui::Label::new(RichText::new(&status).size(11.).color(theme::sub(ui)))
                            .truncate(),
                    )
                    .on_hover_text(status);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn clipping_is_a_view_setting_and_pauses_for_the_original() {
        let ctx = Context::default();
        let photo = json!({"path":"ramp.tif","settings":{"exposure":1}});
        let mut room = Room {
            module: Module::Develop,
            view: View::Loupe,
            visible: vec![0],
            photos: vec![photo.clone()],
            ..Default::default()
        };
        for (k, expected) in [
            (Key::J, true),
            (Key::Y, false),
            (Key::Y, true),
            (Key::J, false),
        ] {
            let input = egui::RawInput {
                events: vec![key(k, egui::Modifiers::NONE)],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| room.shortcuts(ctx));
            assert_eq!(room.clipping && room.clipping_available(), expected);
        }
        assert!(room.pending.is_empty() && room.changes.is_empty());
        assert_eq!(room.photos[0], photo);
    }

    #[test]
    fn peaking_enters_actual_pixels_and_switches_cleanly_with_clipping() {
        let ctx = Context::default();
        let mut room = Room {
            module: Module::Develop,
            view: View::Loupe,
            visible: vec![0],
            photos: vec![json!({"settings":{}})],
            ..Default::default()
        };
        for (k, detail, peaking, clipping) in [
            (Key::J, false, false, true),
            (Key::K, true, true, false),
            (Key::J, true, false, true),
            (Key::K, true, true, false),
            (Key::K, true, false, false),
            (Key::K, true, true, false),
            (Key::Z, false, false, false),
        ] {
            let input = egui::RawInput {
                events: vec![key(k, egui::Modifiers::NONE)],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| room.shortcuts(ctx));
            assert_eq!(
                (room.detail.enabled, room.detail.peaking, room.clipping),
                (detail, peaking, clipping)
            );
        }
        assert!(room.pending.is_empty() && room.changes.is_empty());
    }

    #[test]
    fn a_burst_of_keys_keeps_decisions_in_order_and_repeats_only_navigation() {
        let mut room = Room {
            photos: (0..40)
                .map(|i| json!({"path": format!("{i}.jpg")}))
                .collect(),
            ..Default::default()
        };
        room.filter();
        let ctx = Context::default();
        let press = |k| key(k, egui::Modifiers::NONE);
        let mut events = vec![press(Key::End)];
        events.extend((0..26).map(|_| press(Key::ArrowLeft)));
        events.extend([
            press(Key::P),
            press(Key::Num4),
            press(Key::ArrowLeft),
            press(Key::Num8),
        ]);
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| room.shortcuts(ctx));
        assert_eq!(room.active, 12);
        assert_eq!(room.pending, [13, 12]);
        assert_eq!(room.photos[13]["flag"], 1);
        assert_eq!(room.photos[13]["star"], 4);
        assert_eq!(room.photos[12]["label"], "Green");

        room.auto = true;
        let mut held = press(Key::X);
        assert!(room.review_key(&held));
        if let egui::Event::Key { repeat, .. } = &mut held {
            *repeat = true;
        }
        assert!(room.review_key(&held));
        assert_eq!(room.active, 13);
        assert_eq!(room.photos[13]["flag"], 1);
        assert!(!room.review_key(&key(Key::ArrowRight, egui::Modifiers::COMMAND)));
    }

    #[test]
    fn undo_can_reopen_an_empty_pick_queue_and_respects_event_order() {
        for module in [Module::Library, Module::Cull] {
            let mut room = Room {
                root: "Shoot".into(),
                module,
                auto: true,
                source: Source::Picked,
                photos: vec![
                    json!({"path":"a.jpg","id":"master","flag":1,"star":0}),
                    json!({"path":"b.jpg","id":"master","flag":0,"star":0}),
                ],
                ..Default::default()
            };
            room.filter();
            let ctx = Context::default();
            let frame = |room: &mut Room, events: Vec<egui::Event>| {
                let raw = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| room.shortcuts(ctx));
            };
            let undo = || key(Key::Z, egui::Modifiers::COMMAND);
            let release = || egui::Event::Key {
                key: Key::Z,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&mut room, vec![key(Key::X, egui::Modifiers::NONE)]);
            assert!(room.visible.is_empty());
            frame(&mut room, vec![undo(), release()]);
            assert_eq!(room.visible, [0]);
            assert_eq!(room.photos[0]["flag"], 1);
            frame(
                &mut room,
                vec![
                    key(Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT),
                    release(),
                ],
            );
            assert!(room.visible.is_empty());
            frame(
                &mut room,
                vec![
                    undo(),
                    release(),
                    key(Key::Num5, egui::Modifiers::NONE),
                    undo(),
                    release(),
                ],
            );
            assert_eq!(room.visible, [0]);
            assert_eq!(room.photos[0]["star"], 0);
            assert_eq!(room.photos[1]["star"], 0);
            assert_eq!(room.pending, [0]);
            assert!(room.history_action(true).0);
            assert!(!room.detail.enabled);
        }
    }

    #[test]
    fn find_works_with_empty_results_and_keeps_typing_out_of_the_cull() {
        for (width, dark) in [(640., false), (1220., true)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            let mut room = Room {
                root: "Pictures".into(),
                hidden: true,
                photos: vec![
                    json!({"path":"Day 1/portrait.jpg","star":4}),
                    json!({"path":"Day 1/reception.jpg","star":1}),
                ],
                min_star: 3,
                query: "missing".into(),
                ..Default::default()
            };
            room.filter();
            assert!(room.visible.is_empty());
            let frame = |room: &mut Room, events: Vec<egui::Event>| {
                let raw = egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 480.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    room.shortcuts(ctx);
                    egui::TopBottomPanel::top("workspace")
                        .exact_height(42.)
                        .show(ctx, |ui| room.header(ui, false));
                });
            };
            frame(&mut room, vec![key(Key::F, egui::Modifiers::COMMAND)]);
            assert!(!room.hidden && !room.lightbox);
            assert!(ctx.memory(|m| m.has_focus(search_id())));
            frame(&mut room, vec![key(Key::Escape, egui::Modifiers::NONE)]);
            assert_eq!(room.visible, [0]);
            assert!(room.query.is_empty());
            frame(&mut room, vec![key(Key::F, egui::Modifiers::COMMAND)]);
            frame(
                &mut room,
                vec![
                    key(Key::P, egui::Modifiers::NONE),
                    egui::Event::Text("p".into()),
                ],
            );
            assert_eq!(room.query, "p");
            assert!(room.pending.is_empty() && room.photos[0]["flag"].is_null());
            frame(&mut room, vec![key(Key::Enter, egui::Modifiers::NONE)]);
            assert!(!ctx.memory(|m| m.has_focus(search_id())));
            assert_eq!(room.query, "p");
        }
    }
}
