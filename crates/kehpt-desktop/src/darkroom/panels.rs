use super::*;
use egui::{vec2, Align, Button, Frame, Layout, Margin, ScrollArea, SidePanel, TopBottomPanel};
use icons::{button, Icon};
fn surfaces(ctx: &Context) -> Color32 {
    if ctx.style().visuals.dark_mode {
        Color32::from_gray(29)
    } else {
        Color32::from_gray(220)
    }
}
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
fn fold(ui: &mut Ui, title: &str, nested: bool, body: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(("develop", title));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        matches!(title, "Light" | "Effects"),
    );
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if nested { 30. } else { 38. }),
        egui::Sense::click(),
    );
    if response.clicked() {
        state.toggle(ui);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::CollapsingHeader,
            true,
            state.is_open(),
            title,
        )
    });
    let p = ui.painter();
    if nested || response.hovered() || response.has_focus() {
        p.rect_filled(
            r.expand2(vec2(5., 0.)),
            4.,
            if response.hovered() || response.has_focus() {
                ui.visuals().widgets.active.bg_fill
            } else {
                theme::raised(ui)
            },
        );
    }
    if nested {
        icons::paint(
            p,
            egui::Rect::from_center_size(r.left_center() + vec2(10., 0.), vec2(19., 19.)),
            Icon::Curve,
            theme::sub(ui),
        );
    } else {
        p.hline(r.expand(22.).x_range(), r.top(), (1., theme::raised(ui)));
    }
    let arrow = r.left_center() + vec2(if nested { r.width() - 9. } else { 6. }, 0.);
    let points = if state.is_open() {
        [(-4., -2.), (0., 2.), (4., -2.)]
    } else {
        [(-2., -4.), (2., 0.), (-2., 4.)]
    };
    p.add(egui::Shape::line(
        points
            .into_iter()
            .map(|(x, y)| arrow + vec2(x, y))
            .collect(),
        (1.2, theme::sub(ui)),
    ));
    p.text(
        r.left_center() + vec2(if nested { 29. } else { 20. }, 0.),
        egui::Align2::LEFT_CENTER,
        title,
        theme::bold(if nested { 13. } else { 14. }),
        theme::paper(ui),
    );
    state.show_body_unindented(ui, body);
}
fn source_row(ui: &mut Ui, icon: Icon, name: &str, selected: bool, count: Option<usize>) -> bool {
    let (r, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 28.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, name)
    });
    let p = ui.painter();
    if selected || response.hovered() || response.has_focus() {
        p.rect_filled(
            r,
            4.,
            if selected {
                surfaces(ui.ctx())
            } else {
                ui.visuals().widgets.active.bg_fill
            },
        );
    }
    let ink = if selected {
        accent(ui)
    } else {
        theme::paper(ui)
    };
    icons::paint(
        p,
        egui::Rect::from_center_size(r.left_center() + vec2(16., 0.), vec2(17., 17.)),
        icon,
        if selected { ink } else { theme::sub(ui) },
    );
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_owned(),
        egui::FontId::proportional(12.5),
        ink,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(
        (r.width() - if count.is_some() { 88. } else { 36. }).max(20.),
    );
    let label = ui.fonts(|f| f.layout_job(job));
    p.galley(
        r.left_center() + vec2(32., -label.size().y / 2.),
        label,
        ink,
    );
    if let Some(n) = count {
        p.text(
            r.right_center() - vec2(8., 0.),
            egui::Align2::RIGHT_CENTER,
            n,
            egui::FontId::proportional(11.),
            theme::sub(ui),
        );
    }
    response.on_hover_text(name).clicked()
}
fn side(ctx: &Context) -> Frame {
    Frame::new()
        .fill(ctx.style().visuals.panel_fill)
        .inner_margin(Margin::symmetric(12, 8))
}
impl Room {
    fn shortcuts(&mut self, ctx: &Context) {
        if ctx.wants_keyboard_input() || self.migration.open || self.visible.is_empty() {
            return;
        }
        let consume = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
            self.undo(false)
        }
        if ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z))
        {
            self.undo(true)
        }
        if self.module == Module::Develop && consume(Key::O) {
            self.local.toggle_overlay();
        }
        if consume(Key::Z) {
            if self.view != View::Compare {
                self.view = View::Loupe;
            }
            self.zoom = 1.;
            self.detail.toggle(None);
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
            self.view = View::Compare
        }
        if consume(Key::ArrowRight) {
            self.step(1)
        }
        if consume(Key::ArrowLeft) {
            self.step(-1)
        }
        if consume(Key::P) {
            self.decision("flag", json!(1))
        }
        if consume(Key::X) {
            self.decision("flag", json!(-1))
        }
        if consume(Key::U) {
            self.decision("flag", json!(0))
        }
        for (n, k) in [
            Key::Num0,
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ]
        .into_iter()
        .enumerate()
        {
            if consume(k) {
                if n <= 5 {
                    self.decision("star", json!(n))
                } else {
                    self.decision("label", json!(["Red", "Yellow", "Green", "Blue"][n - 6]))
                }
            }
        }
        if consume(Key::Backslash) || consume(Key::Y) {
            self.before = !self.before;
            self.view = View::Loupe;
        }
        if consume(Key::Tab) {
            if self.left || self.right {
                self.left = false;
                self.right = false;
            } else {
                self.left = matches!(self.module, Module::Library | Module::Cull);
                self.right = self.module != Module::Library;
            }
        }
        if consume(Key::L) || ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::Tab)) {
            self.hidden = !self.hidden
        }
        if consume(Key::F) {
            self.lightbox = !self.lightbox;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.lightbox));
        }
        if consume(Key::Escape) {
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
    fn header(&mut self, ui: &mut Ui, card: bool) {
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
                ui.add_enabled_ui(self.ready(), |ui| {
                    if ui.button("Open Folder…").clicked() {
                        self.choose_folder(&ctx);
                        ui.close_menu()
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
                        self.migration = Migration {
                            open: true,
                            refresh: true,
                            path: string(&self.info["project"], "catalog").to_owned(),
                            destination: self.root.clone(),
                            ..Default::default()
                        };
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
                ui.add_enabled_ui(self.changes.iter().any(|(i, _)| *i == self.active), |ui| {
                    if button(ui, Icon::Back, "Undo", false, 28.) {
                        self.undo(false)
                    }
                });
                ui.add_enabled_ui(self.redo.iter().any(|(i, _)| *i == self.active), |ui| {
                    if button(ui, Icon::Forward, "Redo", false, 28.) {
                        self.undo(true)
                    }
                });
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
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .frame(false)
                                    .desired_width((width - 20.).max(28.)),
                            );
                            if edit.changed() {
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
                            edit.on_hover_text("Search photos and keywords");
                        },
                    );
                }
            });
        });
    }
    fn left_panel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().button_padding = vec2(9., 5.);
        ui.spacing_mut().item_spacing.y = 5.;
        if self.module == Module::Develop && !self.visible.is_empty() {
            self.preset_panel(ui);
            return;
        }
        if self.module == Module::Cull {
            let running = self
                .job
                .as_ref()
                .is_some_and(|j| matches!(j.kind, Task::Suggest));
            ui.add_enabled_ui(!running, |ui| self.assist_controls(ui));
            if running {
                ui.label("Rating resumes when analysis ends.");
            }
        }
        ui.spacing_mut().item_spacing.y = 2.;
        ui.spacing_mut().interact_size.y = 28.;
        let mut next = self.assisted.queues(ui, &self.source);
        section(ui, "My photos");
        for (source, icon, title) in [
            (Source::All, Icon::GridPhoto, "All photos"),
            (Source::Picked, Icon::FlagPick, "Picks"),
            (Source::Rejected, Icon::FlagReject, "Rejected"),
            (Source::Review, Icon::Info, "Check imported edits"),
        ] {
            let count = if source == Source::All {
                Some(self.photos.len())
            } else if self.source == source {
                Some(self.visible.len())
            } else {
                None
            };
            if source_row(ui, icon, title, self.source == source, count) {
                next = Some(source);
            }
        }
        if !self.client.is_empty()
            && ui
                .selectable_label(
                    self.source == Source::Client,
                    format!("Client favourites  ·  {}", self.client.len()),
                )
                .clicked()
        {
            next = Some(Source::Client);
        }
        for (key, title) in [("folders", "Folders"), ("collections", "Collections")] {
            if let Some(items) = self.info[key].as_array().filter(|a| !a.is_empty()) {
                ui.add_space(10.);
                section(ui, title);
                for s in items.iter().filter_map(Value::as_str) {
                    let source = if key == "folders" {
                        Source::Folder(s.into())
                    } else {
                        Source::Album(s.into())
                    };
                    if source_row(
                        ui,
                        if key == "folders" {
                            Icon::Folder
                        } else {
                            Icon::Versions
                        },
                        s,
                        self.source == source,
                        None,
                    ) {
                        next = Some(source)
                    }
                }
            }
        }
        if let Some(source) = next {
            self.source = source;
            self.filter()
        }
        ui.add_space(18.);
        ui.separator();
        section(ui, "Project");
        let missing = self.info["project"]["missing"]
            .as_array()
            .map_or(0, Vec::len);
        if missing > 0 {
            ui.label(format!("{missing} unavailable originals"));
            ui.weak("Reconnect the drive and refresh from Lightroom.");
        }
        if let Some(w) = self.info["warnings"].as_array().filter(|a| !a.is_empty()) {
            ui.collapsing(format!("{} notices", w.len()), |ui| {
                for item in w {
                    ui.label(item.as_str().unwrap_or_default());
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if theme::action(ui, "Open Folder…", self.ready(), false) {
                self.choose_folder(ui.ctx())
            }
            if theme::action(ui, "Import…", self.ready(), false) {
                self.tools_page = Some(3)
            }
        });
    }
    fn preset_panel(&mut self, ui: &mut Ui) {
        let editable = self.photos[self.active]["legacy"] != true;
        if self.drawer == Drawer::Versions {
            section(ui, "Versions");
            let path = string(&self.photos[self.active], "path").to_owned();
            let mut next = None;
            for (i, v) in self
                .photos
                .iter()
                .enumerate()
                .filter(|(_, v)| string(v, "path") == path)
            {
                if ui
                    .selectable_label(i == self.active, string(v, "name"))
                    .clicked()
                {
                    next = Some(i)
                }
            }
            if let Some(i) = next {
                self.source = Source::All;
                self.min_star = 0;
                self.query.clear();
                self.filter();
                self.select(i)
            }
            if theme::action(ui, "+  New version", editable && self.ready(), false) {
                let mut v = self.photos[self.active].clone();
                // Persist the starting version first, even in a previously untouched folder.
                if v["source"].is_null() {
                    self.dirty();
                }
                let id = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                v["id"] = json!(format!("local-{id}"));
                v["name"] = json!(format!(
                    "Copy {}",
                    self.photos
                        .iter()
                        .filter(|v| string(v, "path") == path)
                        .count()
                ));
                v["new"] = json!(true);
                self.photos.push(v);
                self.select(self.photos.len() - 1);
                self.dirty();
                self.source = Source::All;
                self.query.clear();
                self.filter();
            }
        }
        if self.drawer == Drawer::Presets {
            section(ui, "Presets");
            if theme::action(ui, "Import presets…", self.ready(), false) {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter("Lightroom presets", &["xmp", "lrtemplate"])
                    .pick_files()
                {
                    let mut args = vec!["presets".into(), self.root.clone()];
                    args.extend(paths.into_iter().map(|p| p.display().to_string()));
                    self.start(ui.ctx(), Task::Presets, args, None)
                }
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.preset_filter)
                    .hint_text("Find a preset")
                    .desired_width(f32::INFINITY),
            );
            let mut updates = None;
            let mut last = "";
            for v in self.info["presets"].as_array().into_iter().flatten() {
                let name = string(v, "name");
                if !name
                    .to_lowercase()
                    .contains(&self.preset_filter.to_lowercase())
                {
                    continue;
                }
                if last != string(v, "group") {
                    last = string(v, "group");
                    ui.add_space(4.);
                    ui.strong(last);
                }
                let skipped = &v["skipped"];
                let hint = if skipped.as_array().is_none_or(Vec::is_empty) {
                    "Uses Kehpt rendering".into()
                } else {
                    format!("Skipped {skipped}")
                };
                if ui
                    .selectable_label(false, name)
                    .on_hover_text(hint)
                    .clicked()
                {
                    updates = Some(v["settings"].clone())
                }
            }
            if let Some(p) = updates {
                let mut settings = self.photos[self.active]["settings"].clone();
                colour::apply_preset(&mut settings, &p);
                self.adjust(settings);
            }
            if self.info["presets"].as_array().is_none_or(Vec::is_empty) {
                ui.weak("Installed Lightroom presets will appear here.");
            }
            return;
        }
        if self.drawer == Drawer::Versions {
            ui.separator();
            section(ui, "Snapshots");
            let mut snapshot = None;
            if let Some(o) = self.photos[self.active]["snapshots"].as_object() {
                for (k, v) in o {
                    if ui.selectable_label(false, k).clicked() {
                        snapshot = Some(v.clone())
                    }
                }
            }
            if let Some(s) = snapshot {
                self.adjust(s)
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.snapshot)
                    .hint_text("Snapshot name")
                    .char_limit(48),
            );
            if theme::action(
                ui,
                "Save snapshot",
                editable && !self.snapshot.trim().is_empty(),
                false,
            ) {
                let v = &mut self.photos[self.active];
                let name = self.snapshot.trim().to_owned();
                if v["snapshots"].get(&name).is_none() {
                    v["snapshots"][name] = v["settings"].clone();
                    self.snapshot.clear();
                    self.dirty()
                } else {
                    self.fault = "Choose a different snapshot name".into()
                }
            }
            return;
        }
        section(ui, "History");
        if self.photos[self.active]["history"]
            .as_array()
            .is_none_or(Vec::is_empty)
        {
            ui.weak("No saved history for this version.");
        }
        let mut previous = None;
        for item in self.photos[self.active]["history"]
            .as_array()
            .into_iter()
            .flatten()
            .rev()
        {
            if ui.selectable_label(false, string(item, "name")).clicked() {
                previous = Some(item["settings"].clone())
            }
        }
        if let Some(p) = previous {
            self.adjust(p)
        }
    }
    fn inspector(&mut self, ui: &mut Ui) {
        let mode = if self.info_open {
            Module::Library
        } else {
            self.module
        };
        if self.visible.is_empty() {
            if mode == Module::Deliver {
                self.delivery_panel(ui);
            } else {
                ui.weak("Select a photo to inspect it.");
            }
            return;
        }
        let i = self.active;
        if mode != Module::Deliver {
            if self.detail.enabled && matches!(self.view, View::Loupe | View::Compare) {
                self.detail_navigator(ui);
            } else {
                self.pictures.histogram(ui, i);
            }
        }
        let v = &self.photos[i];
        if mode != Module::Develop {
            ui.horizontal_wrapped(|ui| {
                ui.strong(base(string(v, "path")));
                ui.weak(string(v, "name"));
            });
        }
        if let Some(state) = v["status"].as_str() {
            ui.collapsing(state, |ui| {
                ui.weak("Lightroom and Kehpt can render this photo differently.");
                if let Some(a) = v["skipped"].as_array() {
                    for p in a {
                        ui.label(p.as_str().unwrap_or_default());
                    }
                }
            });
        }
        if mode != Module::Develop {
            ui.separator();
        }
        if v["legacy"] == true && mode != Module::Deliver {
            ui.label("This photo has a classic project edit. Use Classic Review for local adjustments and delivery.");
            if ui.button("Open classic tools").clicked() {
                self.tools_page = Some(1)
            }
            return;
        }
        match mode {
            Module::Develop => self.develop(ui),
            Module::Deliver => self.delivery_panel(ui),
            _ => {
                if mode == Module::Cull {
                    if let Some(group) = self.assisted.explain(ui, i) {
                        self.source = Source::Burst(group);
                        self.query.clear();
                        self.min_star = 0;
                        self.view = View::Survey;
                        self.filter();
                        return;
                    }
                }
                section(ui, "Photograph");
                for (key, title) in [
                    ("title", "Title"),
                    ("caption", "Caption"),
                    ("time", "Capture time"),
                    ("label", "Label"),
                ] {
                    if let Some(s) = v[key].as_str().filter(|s| !s.is_empty()) {
                        ui.weak(title);
                        ui.label(s);
                    }
                }
                if let Some(words) = v["keywords"].as_array().filter(|v| !v.is_empty()) {
                    section(ui, "Keywords");
                    for w in words {
                        ui.label(w.as_str().unwrap_or_default());
                    }
                }
                if let Some(stack) = v["stack"].as_i64() {
                    ui.label(format!("Stack {stack}"));
                }
                ui.weak(string(v, "path"));
                ui.separator();
                section(ui, "Culling");
                ui.checkbox(&mut self.auto, "Advance after rating");
                if ui.button("Pin as reference").clicked() {
                    self.pin_reference();
                }
                if self.reference.is_some() && ui.button("Clear reference").clicked() {
                    self.reference = None;
                }
                ui.weak("P   Pick      X   Reject      U   Clear");
                ui.weak("1–5   Rate      6–9   Label");
                if theme::action(ui, "Develop   D", true, true) {
                    self.select_module(Module::Develop)
                }
            }
        }
    }
    pub(super) fn adjustments(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 22.;
        ui.spacing_mut().button_padding = vec2(6., 3.);
        ui.spacing_mut().item_spacing = vec2(5., 5.);
        let mut settings = self.photos[self.active]["settings"].clone();
        ui.add_space(10.);
        ui.label(RichText::new("Edit").font(theme::bold(16.)));
        ui.horizontal(|ui| {
            for (title, redo) in [("Undo", false), ("Redo", true)] {
                let available = if redo { &self.redo } else { &self.changes };
                if ui
                    .add_enabled(
                        available.iter().any(|(i, _)| *i == self.active),
                        Button::new(RichText::new(title).font(theme::bold(11.))),
                    )
                    .clicked()
                {
                    self.undo(redo);
                    settings = self.photos[self.active]["settings"].clone();
                }
            }
            let mono = settings["look"] == "mono";
            if ui
                .add(Button::new(RichText::new("B&W").font(theme::bold(11.))).selected(mono))
                .clicked()
            {
                settings["look"] = json!(if mono { "neutral" } else { "mono" });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button(RichText::new("Reset").font(theme::bold(11.)))
                    .clicked()
                {
                    settings = json!({})
                }
            });
        });
        ui.add_space(6.);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Profile").color(theme::sub(ui)));
            let look = settings["look"].as_str().unwrap_or("neutral").to_owned();
            let options = [("neutral", "Colour"), ("warm", "Warm"), ("mono", "B&W")];
            egui::ComboBox::from_id_salt("profile")
                .width(95.)
                .selected_text(
                    options
                        .iter()
                        .find(|(key, _)| *key == look)
                        .map_or(look.as_str(), |(_, name)| *name),
                )
                .show_ui(ui, |ui| {
                    for (key, name) in options {
                        if ui.selectable_label(key == look, name).clicked() {
                            settings["look"] = json!(key);
                        }
                    }
                });
        });
        ui.add_space(4.);
        for (title, controls) in [
            (
                "Light",
                &[
                    ("exposure", "Exposure", -4., 4.),
                    ("contrast", "Contrast", 0., 2.),
                    ("highlights", "Highlights", -100., 100.),
                    ("shadows", "Shadows", -100., 100.),
                    ("lights", "Lights", -100., 100.),
                    ("darks", "Darks", -100., 100.),
                ][..],
            ),
            (
                "Colour",
                &[
                    ("vibrance", "Vibrance", -100., 100.),
                    ("saturation", "Saturation", 0., 2.),
                ][..],
            ),
            (
                "Effects",
                &[
                    ("vignette", "Vignette", -100., 100.),
                    ("midpoint", "Midpoint", 0., 100.),
                    ("feather", "Feather", 0., 100.),
                    ("roundness", "Roundness", -100., 100.),
                    ("protect", "Protect", 0., 100.),
                    ("grain", "Grain", 0., 100.),
                    ("grain_size", "Size", 0., 100.),
                    ("roughness", "Roughness", 0., 100.),
                ][..],
            ),
        ] {
            fold(ui, title, false, |ui| {
                if title == "Colour" {
                    self.balance_panel(ui, &mut settings);
                }
                for &(key, name, low, high) in controls {
                    self.adjustment(ui, &mut settings, key, name, low, high);
                }
                if title == "Light" {
                    ui.add_space(4.);
                    fold(ui, "Curve", true, |ui| self.colour.curve(ui, &mut settings));
                }
                if title == "Colour" {
                    self.colour_controls(ui, &mut settings);
                }
                ui.add_space(6.);
            });
        }
        self.adjust(settings);
    }
    pub(super) fn adjustment(
        &self,
        ui: &mut Ui,
        settings: &mut Value,
        key: &str,
        name: &str,
        low: f64,
        high: f64,
    ) {
        let default = self.info["defaults"][key].as_f64().unwrap_or_default();
        Self::slider(ui, settings, key, name, low..=high, default);
    }
    pub(super) fn slider(
        ui: &mut Ui,
        settings: &mut Value,
        key: &str,
        name: &str,
        range: std::ops::RangeInclusive<f64>,
        default: f64,
    ) {
        let (low, high) = range.into_inner();
        let prior = settings[key].as_f64().unwrap_or(default);
        let mut value = prior;
        let step = if high <= 4. { 0.01 } else { 1. };
        let mut changed = false;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            ui.spacing_mut().interact_size.y = 20.;
            ui.spacing_mut().button_padding = vec2(2., 1.);
            ui.horizontal(|ui| {
                let label = ui
                    .add(
                        egui::Label::new(RichText::new(name).size(12.5))
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_text("Double-click to reset");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let w = &mut ui.visuals_mut().widgets.inactive;
                    w.weak_bg_fill = Color32::TRANSPARENT;
                    w.bg_stroke = egui::Stroke::NONE;
                    let number = ui.add(
                        egui::DragValue::new(&mut value)
                            .speed(step)
                            .range(low..=high)
                            .clamp_existing_to_range(false)
                            .fixed_decimals(if step < 1. { 2 } else { 0 })
                            .custom_formatter(move |n, _| {
                                let precision = if step < 1. { 2 } else { 0 };
                                if n > 0. && low < 0. {
                                    format!("+{n:.precision$}")
                                } else {
                                    format!("{n:.precision$}")
                                }
                            }),
                    );
                    changed = number.changed();
                });
                if label.double_clicked() {
                    value = default;
                    changed = true;
                }
            });
            // Preserve egui's keyboard and pointer handling under the thin custom track.
            let slider = ui
                .scope(|ui| {
                    ui.set_opacity(0.);
                    ui.spacing_mut().slider_width = ui.available_width();
                    ui.add(
                        egui::Slider::new(&mut value, low..=high)
                            .clamping(egui::SliderClamping::Edits)
                            .step_by(step)
                            .show_value(false),
                    )
                })
                .inner;
            changed |= slider.changed();
            if slider.double_clicked() {
                value = default;
                changed = true;
            }
            let r = slider.rect;
            let x = egui::lerp(
                r.shrink2(vec2(r.height() / 2.5, 0.)).x_range(),
                ((value - low) / (high - low)).clamp(0., 1.) as f32,
            );
            let active = slider.hovered() || slider.has_focus() || slider.dragged();
            let ink = if active { accent(ui) } else { theme::sub(ui) };
            ui.painter()
                .hline(r.x_range(), r.center().y, (1.5, ink.gamma_multiply(0.48)));
            ui.painter().circle(
                egui::pos2(x, r.center().y),
                if active { 8.5 } else { 7.5 },
                theme::bg(ui),
                (1.65, ink),
            );
        });
        // Egui may round while laying out a stepped slider. A passive
        // visit to Develop must never dirty a Lightroom version.
        let rounded = (value / step).round() * step;
        if changed && (rounded - prior).abs() > 1e-8 {
            settings[key] = if step == 1. {
                json!(rounded as i64)
            } else {
                json!((rounded * 100.).round() / 100.)
            };
        }
    }
}
impl Room {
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
    fn toolbar(&mut self, ui: &mut Ui) {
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
                            for zoom in ["Fit", "1:1", "2×"] {
                                if zoom == "1:1" && self.view == View::Survey {
                                    continue;
                                }
                                if ui.selectable_label(current == zoom, zoom).clicked() {
                                    self.detail = Default::default();
                                    self.zoom = if zoom == "2×" { 2. } else { 1. };
                                    if zoom == "1:1" {
                                        self.detail.toggle(None);
                                    }
                                }
                            }
                        })
                        .response
                        .on_hover_text("Zoom · Z for actual pixels");
                }
                if ui.available_width() > 150. {
                    ui.add_space(8.);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.message).size(11.).color(theme::sub(ui)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&self.message);
                }
            });
        });
    }
    pub(crate) fn show(&mut self, ctx: &Context, card: bool) -> Option<usize> {
        self.poll(ctx);
        if self.hidden && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hidden = false;
        }
        if self.ready() && !self.migration.open {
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
        if !loading {
            self.shortcuts(ctx)
        }
        let setup = self.migration.open || self.root.is_empty() || loading;
        if !self.hidden || setup {
            TopBottomPanel::top("workspace")
                .exact_height(42.)
                .frame(side(ctx).inner_margin(Margin::symmetric(12, 0)))
                .show(ctx, |ui| self.header(ui, card));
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
            if !self.hidden {
                if ctx.screen_rect().width() < 980. && self.left && self.right {
                    if self.module == Module::Cull {
                        self.right = false;
                    } else {
                        self.left = false;
                    }
                }
                SidePanel::right("tool-rail")
                    .resizable(false)
                    .exact_width(46.)
                    .frame(
                        Frame::new()
                            .fill(ctx.style().visuals.panel_fill)
                            .inner_margin(Margin::symmetric(6, 10)),
                    )
                    .show(ctx, |ui| self.rail(ui));
                if self.left {
                    SidePanel::left("sources")
                        .default_width(222.)
                        .width_range(180.0..=(ctx.screen_rect().width() - 390.).clamp(222., 360.))
                        .frame(side(ctx))
                        .show(ctx, |ui| {
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .id_salt((self.module as u8, self.drawer as u8))
                                .show(ui, |ui| self.left_panel(ui));
                        });
                }
                if self.right {
                    SidePanel::right("inspector")
                        .default_width(270.)
                        .width_range(
                            250.0..=(ctx.available_rect().width() - 265.).clamp(270., 410.),
                        )
                        .frame(side(ctx).inner_margin(Margin::symmetric(21, 0)))
                        .show(ctx, |ui| {
                            ScrollArea::vertical()
                                .id_salt((self.module as u8, self.info_open, self.local.panel_id()))
                                .auto_shrink([false, false])
                                .show(ui, |ui| self.inspector(ui));
                        });
                }
                TopBottomPanel::bottom("controls")
                    .exact_height(46.)
                    .frame(side(ctx).inner_margin(Margin::symmetric(10, 7)))
                    .show(ctx, |ui| self.toolbar(ui));
                if !self.hide_strip && self.view != View::Grid {
                    let max_strip = (ctx.available_rect().height() * 0.27).clamp(70., 180.);
                    TopBottomPanel::bottom("film")
                        .default_height(if ctx.screen_rect().height() < 720. {
                            96.
                        } else {
                            136.
                        })
                        .height_range(70.0..=max_strip)
                        .resizable(true)
                        .frame(
                            Frame::new()
                                .fill(surfaces(ctx))
                                .inner_margin(Margin::symmetric(6, 4)),
                        )
                        .show(ctx, |ui| self.filmstrip(ui));
                }
            }
            egui::CentralPanel::default()
                .frame(
                    Frame::new()
                        .fill(surfaces(ctx))
                        .inner_margin(if self.view == View::Grid { 8 } else { 18 }),
                )
                .show(ctx, |ui| self.canvas(ui));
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

    #[test]
    fn showing_develop_does_not_save_a_spurious_edit() {
        let ctx = Context::default();
        theme::install(&ctx);
        let settings = json!({"exposure":0.125,"contrast":1.08,"shadows":16,"highlights":106});
        let mut room = Room {
            photos: vec![json!({"settings":settings})],
            ..Default::default()
        };
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(260.);
                    room.adjustments(ui);
                });
            });
        }
        assert_eq!(room.photos[0]["settings"], settings);
        assert!(room.pending.is_empty());
    }
}
