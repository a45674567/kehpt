use super::*;
use egui::{vec2, Align, Button, Frame, Layout, Margin, ScrollArea, SidePanel, TopBottomPanel};
fn tab(ui: &mut Ui, title: &str, on: bool) -> bool {
    let color = if on {
        accent(ui)
    } else {
        ui.visuals().text_color()
    };
    let r = ui.add(
        Button::new(RichText::new(title).size(14.).color(color).strong())
            .frame(false)
            .min_size(vec2(0., 30.)),
    );
    if on {
        ui.painter()
            .hline(r.rect.x_range(), r.rect.bottom(), (2_f32, color));
    }
    r.clicked()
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
            self.left = !self.left;
            self.right = self.left;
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
        let compact = ui.available_width() < 880.;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 15.;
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
            if !compact || self.root.is_empty() {
                ui.label(RichText::new("Kehpt").font(theme::bold(18.)));
            }
            if !self.root.is_empty()
                && ctx.screen_rect().width() < 980.
                && ui
                    .button(if self.right { "Sources" } else { "Inspector" })
                    .clicked()
            {
                self.right = !self.right;
                self.left = !self.right;
            }
            if card && self.ready() && ui.button("Card detected").clicked() {
                self.tools_page = Some(3)
            }
            if self.root.is_empty() || self.migration.open {
                return;
            }
            if !compact {
                ui.separator();
                ui.add_sized(
                    [148., 24.],
                    egui::Label::new(RichText::new(base(&self.root)).weak()).truncate(),
                )
                .on_hover_text(&self.root);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (m, name) in [
                    (Module::Deliver, "Deliver"),
                    (Module::Develop, "Develop"),
                    (Module::Cull, "Cull"),
                    (Module::Library, "Library"),
                ] {
                    if tab(ui, name, self.module == m) {
                        self.select_module(m);
                        if compact && m == Module::Deliver {
                            self.right = true;
                            self.left = false;
                        }
                    }
                }
                if !compact || ui.available_width() > 148. {
                    ui.add_space(8.);
                    let w = ui.available_width().min(300.);
                    if w > 100.
                        && ui
                            .add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .hint_text("Search photos and keywords")
                                    .desired_width(w - 16.),
                            )
                            .changed()
                    {
                        self.filter()
                    }
                }
            });
        });
    }
    fn left_panel(&mut self, ui: &mut Ui) {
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
        let mut next = self.assisted.queues(ui, &self.source);
        section(ui, "Library");
        for (source, title) in [
            (Source::All, "All photographs"),
            (Source::Picked, "Picks"),
            (Source::Rejected, "Rejected"),
            (Source::Review, "Check imported edits"),
        ] {
            if ui.selectable_label(self.source == source, title).clicked() {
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
                ui.separator();
                section(ui, title);
                for s in items.iter().filter_map(Value::as_str) {
                    let source = if key == "folders" {
                        Source::Folder(s.into())
                    } else {
                        Source::Album(s.into())
                    };
                    if ui.selectable_label(self.source == source, s).clicked() {
                        next = Some(source)
                    }
                }
            }
        }
        if let Some(source) = next {
            self.source = source;
            self.filter()
        }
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
        if theme::action(ui, "Open Folder…", self.ready(), false) {
            self.choose_folder(ui.ctx())
        }
        if theme::action(ui, "Import…", self.ready(), false) {
            self.tools_page = Some(3)
        }
    }
    fn preset_panel(&mut self, ui: &mut Ui) {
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
        let editable = self.photos[self.active]["legacy"] != true;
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
        ui.separator();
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
        ui.separator();
        section(ui, "History");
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
        if self.visible.is_empty() {
            if self.module == Module::Deliver {
                self.delivery_panel(ui);
            } else {
                ui.weak("Select a photo to inspect it.");
            }
            return;
        }
        let i = self.active;
        if self.module != Module::Deliver {
            if self.detail.enabled && matches!(self.view, View::Loupe | View::Compare) {
                self.detail_navigator(ui);
            } else {
                self.pictures.histogram(ui, i);
            }
        }
        let v = &self.photos[i];
        ui.horizontal_wrapped(|ui| {
            ui.strong(base(string(v, "path")));
            ui.weak(string(v, "name"));
        });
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
        ui.separator();
        if v["legacy"] == true && self.module != Module::Deliver {
            ui.label("This photo has a classic project edit. Use Classic Review for local adjustments and delivery.");
            if ui.button("Open classic tools").clicked() {
                self.tools_page = Some(1)
            }
            return;
        }
        match self.module {
            Module::Develop => self.develop(ui),
            Module::Deliver => self.delivery_panel(ui),
            _ => {
                if self.module == Module::Cull {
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
        ui.horizontal_wrapped(|ui| {
            if ui.button("Undo").clicked() {
                self.undo(false);
                settings = self.photos[self.active]["settings"].clone()
            }
            if ui.button("Redo").clicked() {
                self.undo(true);
                settings = self.photos[self.active]["settings"].clone()
            }
            if ui.button("Reset").clicked() {
                settings = json!({})
            }
        });
        ui.horizontal_wrapped(|ui| {
            let look = settings["look"].as_str().unwrap_or("neutral").to_owned();
            for (key, name) in [("neutral", "Colour"), ("warm", "Warm"), ("mono", "B&W")] {
                if ui.selectable_label(key == look, name).clicked() {
                    settings["look"] = json!(key)
                }
            }
        });
        self.balance_panel(ui, &mut settings);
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
            if title == "Effects" {
                self.colour_controls(ui, &mut settings);
            }
            ui.separator();
            egui::CollapsingHeader::new(RichText::new(title).strong())
                .default_open(title != "Effects")
                .show(ui, |ui| {
                    for &(key, name, low, high) in controls {
                        self.adjustment(ui, &mut settings, key, name, low, high);
                    }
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
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let label = ui.add_sized(
                [65., 22.],
                egui::Label::new(RichText::new(name).size(12.)).sense(egui::Sense::click()),
            );
            ui.spacing_mut().slider_width = (ui.available_width() - 56.).max(48.);
            let slider = ui.add(
                egui::Slider::new(&mut value, low..=high)
                    .step_by(step)
                    .show_value(false),
            );
            let number = ui.add_sized(
                [50., 22.],
                egui::DragValue::new(&mut value)
                    .speed(step)
                    .range(low..=high)
                    .fixed_decimals(if step < 1. { 2 } else { 0 }),
            );
            changed = slider.changed() || number.changed();
            if label.double_clicked() || slider.double_clicked() {
                value = default;
                changed = true;
            }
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
    fn toolbar(&mut self, ui: &mut Ui) {
        let compact = ui.available_width() < 900.;
        if compact {
            ui.spacing_mut().item_spacing.x = 4.;
        }
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().button_padding = vec2(if compact { 4. } else { 8. }, 4.);
        ui.horizontal_wrapped(|ui| {
            for (v, label) in [
                (View::Grid, "Grid"),
                (View::Loupe, "Loupe"),
                (View::Compare, "Compare"),
                (View::Survey, "Survey"),
            ] {
                if ui.selectable_label(self.view == v, label).clicked() {
                    self.view = v;
                    self.before = false
                }
            }
            ui.separator();
            if !self.visible.is_empty() {
                ui.add_enabled_ui(self.can_decide(), |ui| {
                    let flag = val(&self.photos[self.active], "flag");
                    let stars = val(&self.photos[self.active], "star");
                    for (n, label) in [(1, "Pick"), (-1, "Reject")] {
                        if ui.selectable_label(flag == n, label).clicked() {
                            self.decision("flag", json!(if flag == n { 0 } else { n }))
                        }
                    }
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        ui.spacing_mut().button_padding.x = 2.;
                        for n in 1..=5 {
                            let color = if n <= stars {
                                accent(ui)
                            } else {
                                ui.visuals().weak_text_color()
                            };
                            if ui
                                .add(
                                    Button::new(
                                        RichText::new(if n <= stars { "★" } else { "☆" })
                                            .color(color)
                                            .size(19.),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.decision("star", json!(if stars == n { 0 } else { n }))
                            }
                        }
                    });
                });
                ui.separator();
            }
            egui::ComboBox::from_id_salt("min-stars")
                .width(90.)
                .selected_text(if self.min_star == 0 {
                    "All ratings".to_owned()
                } else {
                    format!("{} ★ and up", self.min_star)
                })
                .show_ui(ui, |ui| {
                    for n in 0..=5 {
                        if ui
                            .selectable_value(
                                &mut self.min_star,
                                n,
                                if n == 0 {
                                    "All ratings".into()
                                } else {
                                    format!("{n} ★ and up")
                                },
                            )
                            .changed()
                        {
                            self.filter()
                        }
                    }
                });
            if self.view == View::Grid {
                ui.spacing_mut().slider_width = 78.;
                ui.add(egui::Slider::new(&mut self.cell, 120.0..=300.0).show_value(false))
                    .on_hover_text("Thumbnail size");
            } else {
                ui.toggle_value(&mut self.before, "Before");
                if ui
                    .selectable_label(!self.detail.enabled && self.zoom <= 1., "Fit")
                    .clicked()
                {
                    self.detail = Default::default();
                    self.zoom = 1.;
                }
                if self.view != View::Survey
                    && ui
                        .selectable_label(self.detail.enabled, "1:1")
                        .on_hover_text(
                            "Actual pixels · Z. Drag to pan or use the navigator in the inspector.",
                        )
                        .clicked()
                {
                    self.detail.toggle(None);
                    self.zoom = 1.;
                }
                if ui
                    .selectable_label(!self.detail.enabled && self.zoom > 1., "2×")
                    .on_hover_text("Enlarge the fitted preview")
                    .clicked()
                {
                    self.detail = Default::default();
                    self.zoom = 2.;
                }
            }
            if ui.available_width() > 70. {
                ui.separator();
                ui.weak(format!("{} of {}", self.visible.len(), self.photos.len()));
            }
            if ui.available_width() > 100. {
                ui.add(egui::Label::new(RichText::new(&self.message).weak().small()).truncate())
                    .on_hover_text(&self.message);
            }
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
                .exact_height(47.)
                .frame(side(ctx))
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
                TopBottomPanel::bottom("film")
                    .default_height(108.)
                    .height_range(72.0..=180.0)
                    .resizable(true)
                    .frame(side(ctx))
                    .show(ctx, |ui| self.filmstrip(ui));
                TopBottomPanel::bottom("controls")
                    .frame(side(ctx))
                    .show(ctx, |ui| self.toolbar(ui));
                if self.left && (ctx.screen_rect().width() >= 980. || !self.right) {
                    SidePanel::left("sources")
                        .default_width(222.)
                        .width_range(180.0..=360.0)
                        .frame(side(ctx))
                        .show(ctx, |ui| {
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| self.left_panel(ui));
                        });
                }
                if self.right {
                    SidePanel::right("inspector")
                        .default_width(282.)
                        .width_range(232.0..=410.0)
                        .frame(side(ctx))
                        .show(ctx, |ui| {
                            ScrollArea::vertical()
                                .id_salt(self.module as u8)
                                .auto_shrink([false, false])
                                .show(ui, |ui| self.inspector(ui));
                        });
                }
            }
            egui::CentralPanel::default()
                .frame(Frame::new().fill(Color32::from_gray(25)).inner_margin(8))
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
    fn showing_develop_does_not_save_a_spurious_edit() {
        let ctx = Context::default();
        let settings = json!({"exposure":0.1,"contrast":1.08,"shadows":16});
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
