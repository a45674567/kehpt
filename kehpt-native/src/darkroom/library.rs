//! Sources, collections, versions, presets and the photo inspector.
use super::*;
use egui::vec2;
use icons::Icon;
use panels::surfaces;
const SOURCE_HEIGHT: f32 = 28.;

pub(super) fn skipped_settings(row: &Value) -> String {
    row["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn review_options(ui: &mut Ui, skipped_only: &mut bool, row: Option<&Value>) -> egui::Response {
    let toggle = ui.checkbox(skipped_only, "Only incomplete edits");
    ui.weak("Search by setting or version name.");
    if let Some(row) = row {
        ui.strong(string(row, "status"));
        if let Some(items) = row["skipped"].as_array().filter(|items| !items.is_empty()) {
            let first = items[0].as_str().unwrap_or_default();
            let count = items.len() - 1;
            let label = if count == 0 {
                format!("Skipped {first}")
            } else {
                format!("Skipped {first} and {count} more")
            };
            ui.add(egui::Label::new(label).truncate())
                .on_hover_ui(|ui| {
                    ui.label(skipped_settings(row));
                });
        }
    }
    toggle
}

fn matches_preset(row: &Value, terms: &[&str]) -> bool {
    if terms.is_empty() {
        return true;
    }
    let fields = ["name", "group", "filename"].map(|key| string(row, key).to_lowercase());
    terms
        .iter()
        .all(|term| fields.iter().any(|s| s.contains(term)))
}

// The engine sorts by group, title and file. Number duplicate titles
// before filtering so narrowing a search never renumbers the choices.
fn preset_list<'a>(ui: &mut Ui, items: &'a [Value], query: &mut String) -> Option<&'a Value> {
    let search = query.to_lowercase();
    let terms = library_index::terms(&search);
    let mut selection = None;
    let mut last = None;
    for same in items.chunk_by(|a, b| a["name"] == b["name"] && a["group"] == b["group"]) {
        for (index, row) in same.iter().enumerate() {
            if !matches_preset(row, &terms) {
                continue;
            }
            let group = string(row, "group");
            if last != Some(group) {
                last = Some(group);
                ui.add_space(4.);
                ui.strong(group);
            }
            let name = string(row, "name");
            let file = string(row, "filename");
            let mut title = if same.len() > 1 {
                format!("{} · {name}", index + 1)
            } else {
                name.to_owned()
            };
            if let Some(amount) = row["settings"]["distortion"].as_i64() {
                if amount == 0 {
                    title.push_str("\nReset lens distortion");
                } else {
                    title.push_str(&format!("\nLens distortion {amount:+}"));
                }
            }
            let skipped = skipped_settings(row);
            if !skipped.is_empty() {
                title.push_str("  ·  Partial");
            }
            if same.len() > 1 && !file.is_empty() {
                title.push('\n');
                title.push_str(file);
            }
            if ui
                .selectable_label(false, title)
                .on_hover_ui(|ui| {
                    if !file.is_empty() {
                        ui.strong(file);
                    }
                    if skipped.is_empty() {
                        ui.label("Uses Kehpt rendering");
                    } else {
                        ui.label(format!("Skipped {skipped}"));
                    }
                })
                .clicked()
            {
                selection = Some(row);
            }
        }
    }
    if items.is_empty() {
        ui.weak("Installed Lightroom presets will appear here.");
    } else if last.is_none() {
        ui.weak("No matching presets");
        if ui.button("Clear search").clicked() {
            query.clear();
        }
    }
    selection
}

fn unavailable(project: &Value) -> usize {
    project["missingCount"]
        .as_u64()
        .and_then(|n| n.try_into().ok())
        .unwrap_or_else(|| project["missing"].as_array().map_or(0, Vec::len))
}

// Both lists share the sidebar scroll area with the project actions. Reserve
// the full height and widget IDs, but shape text only around the viewport.
fn source_rows(ui: &mut Ui, items: &[Value], mut draw: impl FnMut(&mut Ui, &str)) {
    let pitch = SOURCE_HEIGHT + ui.spacing().item_spacing.y;
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    let first = (((clip.top() - top) / pitch) as usize)
        .saturating_sub(1)
        .min(items.len());
    let end = (((clip.bottom() - top) / pitch).ceil() as usize)
        .saturating_add(1)
        .clamp(first, items.len());
    let skip = |ui: &mut Ui, count: usize| {
        ui.add_space(pitch * count as f32);
        ui.skip_ahead_auto_ids(count);
    };
    skip(ui, first);
    for item in &items[first..end] {
        if let Some(name) = item.as_str() {
            draw(ui, name);
        } else {
            skip(ui, 1);
        }
    }
    skip(ui, items.len() - end);
}

pub(super) fn source_row(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    selected: bool,
    count: Option<usize>,
) -> bool {
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), SOURCE_HEIGHT),
        egui::Sense::click(),
    );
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
impl Room {
    pub(super) fn left_panel(&mut self, ui: &mut Ui) {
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
            ui.add_enabled_ui(!running, |ui| {
                self.assist_controls(ui);
                self.burst_controls(ui);
            });
            if running {
                ui.label("Rating resumes when analysis ends.");
            }
        }
        ui.spacing_mut().item_spacing.y = 2.;
        ui.spacing_mut().interact_size.y = 28.;
        let project = &self.info["project"];
        let missing = unavailable(project);
        let offline = val(&self.info, "offlineReferences");
        if self.linked_project() {
            ui.strong("Linked originals");
            if offline > 0 {
                ui.label(crate::canvas::quantity(
                    offline as usize,
                    "offline original",
                ));
                ui.weak("Reconnect the drive and reload. If it moved, refresh from Lightroom.");
                if !self.copy_incomplete()
                    && theme::action(ui, "Reload project", self.ready(), false)
                {
                    self.open(ui.ctx(), self.root.clone());
                    return;
                }
            } else {
                ui.weak("Back up source drives separately.");
            }
            ui.add_space(6.);
        }
        if self.copy_incomplete() && !self.photos.is_empty() {
            ui.strong("Lightroom migration incomplete");
            self.resume_button(ui);
            ui.add_space(8.);
        } else if (missing > 0 || offline > 0)
            && !self.copy_incomplete()
            && project["catalog"].is_string()
        {
            if missing > 0 {
                ui.strong(crate::canvas::quantity(missing, "unavailable original"));
            }
            let review =
                missing > 0 && theme::action(ui, "Review missing originals…", self.ready(), false);
            if theme::action(ui, "Refresh from Lightroom…", self.ready(), false) {
                self.migration = Migration::existing(project, &self.root, false);
            }
            if review {
                self.start(
                    ui.ctx(),
                    Task::Missing,
                    vec!["missing".into(), self.root.clone()],
                    None,
                );
            }
            ui.add_space(8.);
        }
        let mut next = self.assisted.queues(ui, &self.source);
        section(ui, "My photos");
        if offline > 0
            && source_row(
                ui,
                Icon::Folder,
                "Offline photos",
                self.source == Source::Offline,
                None,
            )
        {
            next = Some(Source::Offline);
        }
        let mut skipped_only = matches!(self.source, Source::Review { skipped_only: true });
        for (source, icon, title) in [
            (Source::All, Icon::GridPhoto, "All photos"),
            (Source::Picked, Icon::FlagPick, "Picks"),
            (Source::Rejected, Icon::FlagReject, "Rejected"),
            (
                Source::Review { skipped_only },
                Icon::Info,
                "Check imported edits",
            ),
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
        if self.reviewing() {
            self.stack_controls(ui);
        }
        if self.source == Source::Rejected
            && !self.visible.is_empty()
            && ui
                .add_enabled(self.ready(), egui::Button::new("Review rejects…"))
                .on_disabled_hover_text("Wait for edits to finish saving.")
                .on_hover_text(
                    "Preview the filtered versions and choose which reject flags to clear.",
                )
                .clicked()
        {
            self.rejects = Some(rejects::Review::new(self));
        }
        if matches!(self.source, Source::Review { .. }) {
            let row = (!self.visible.is_empty()).then(|| &self.photos[self.active]);
            if review_options(ui, &mut skipped_only, row).changed() {
                next = Some(Source::Review { skipped_only });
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
                source_rows(ui, items, |ui, s| {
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
                });
            }
        }
        if let Some(source) = next {
            if matches!(source, Source::Copies(_) | Source::Variations(_)) {
                self.review_set(source);
            } else {
                self.source = source;
                self.filter()
            }
        }
        ui.add_space(18.);
        ui.separator();
        section(ui, "Project");
        self.import_check_button(ui);
        if theme::action(ui, "Archive Project…", self.ready(), false) {
            self.choose_archive(ui.ctx(), false);
        }
        if !self.linked_project()
            && self.info["classic_database"] == true
            && theme::action(ui, "Review Classic Picks…", self.ready(), false)
        {
            self.scan_decisions(ui.ctx());
        }
        let count = val(&self.info, "orphaned");
        if count > 0 {
            ui.label(if count == 1 {
                "1 edit file has no original".into()
            } else {
                format!("{count} edit files have no original")
            });
            if !self.linked_project() && theme::action(ui, "Reconnect Edits…", self.ready(), false)
            {
                self.scan_edits(ui.ctx());
            }
        }
        let damaged = val(&self.info, "damaged");
        if damaged > 0 {
            ui.colored_label(
                ui.visuals().error_fg_color,
                if damaged == 1 {
                    "1 unreadable edit file".into()
                } else {
                    format!("{damaged} unreadable edit files")
                },
            );
            if self.linked_project() {
                ui.weak("Check your project backup for the missing edits.");
            } else if theme::action(ui, "Restore Edits…", self.ready(), false) {
                self.scan_backups(ui.ctx());
            }
        }
        if let Some(w) = self.info["warnings"].as_array().filter(|a| !a.is_empty()) {
            let title = if w.len() == 1 {
                "1 notice".into()
            } else {
                format!("{} notices", w.len())
            };
            ui.collapsing(title, |ui| {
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
                self.filters = Filters::default();
                self.query.clear();
                self.filter();
                self.select(i)
            }
            if theme::action(ui, "+  New version", editable && self.ready(), false) {
                let mut v = self.photos[self.active].clone();
                // Persist the starting version first, even in a previously untouched folder.
                if v["source"].is_null() || v["from_classic"] == true {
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
            preset_review::button(ui, &self.info["presetReview"], &mut self.preset_review);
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
                    .hint_text("Name, group or file")
                    .desired_width(f32::INFINITY),
            );
            let items = self.info["presets"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            if let Some(preset) = preset_list(ui, items, &mut self.preset_filter) {
                let mut settings = self.photos[self.active]["settings"].clone();
                colour::apply_preset(&mut settings, &preset["settings"]);
                self.adjust(settings);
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
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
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
                let mask = if mode == Module::Develop && self.view == View::Loupe && !self.before {
                    self.local
                        .scope_mask(i, &self.photos[i]["settings"])
                        .map(|index| (self.root.as_str(), index))
                } else {
                    None
                };
                self.pictures.scope(
                    ui,
                    i,
                    self.colour.preview_row(i, &self.photos[i]),
                    self.original_view(i),
                    self.view == View::Grid,
                    mask,
                );
            }
            if mode == Module::Develop {
                self.clipping_control(ui);
                self.pin_controls(ui);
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
                if let Some(a) = v["skipped"].as_array().filter(|a| !a.is_empty()) {
                    ui.strong("Skipped during import");
                    for p in a {
                        ui.label(p.as_str().unwrap_or_default());
                    }
                }
            });
        }
        if mode != Module::Develop {
            ui.separator();
        }
        if matches!(mode, Module::Cull | Module::Library) {
            if self
                .assisted
                .variations
                .panel(ui, i, &self.photos, &self.source, self.view)
            {
                self.review_set(Source::Variations(None));
                return;
            }
            if let Some(source) = self.assisted.copy_panel(ui, i, &self.source) {
                self.review_set(source);
                return;
            }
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
                    if let Some(group) =
                        self.assisted
                            .explain(ui, i, &self.source, self.reference.is_some())
                    {
                        self.review_set(Source::Burst(group));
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
                if string(v, "time").is_empty() {
                    if let Some(time) = self.order.time(i) {
                        ui.weak("Capture time");
                        ui.label(time).on_hover_text("Camera dates with a time zone are shown in UTC. Other dates use the camera clock.");
                    }
                }
                if let Some(time) = self.order.aligned(i) {
                    ui.weak("Aligned time · this session");
                    ui.label(time);
                }
                if let Some(words) = v["keywords"].as_array().filter(|v| !v.is_empty()) {
                    section(ui, "Keywords");
                    for w in words {
                        ui.label(w.as_str().unwrap_or_default());
                    }
                }
                if let Some(stack) = v["stack"].as_i64() {
                    let members = self.index.stacks.members(stack);
                    if let Ok(pos) = stacks::find(&self.photos, members, i) {
                        ui.label(format!(
                            "Stack {stack}  ·  {} of {}",
                            pos + 1,
                            members.len()
                        ));
                    }
                    if self.reviewing()
                        && !matches!(self.source, Source::Stack(_))
                        && ui
                            .button("Open stack")
                            .on_hover_text("S   Show the stack in Lightroom order")
                            .clicked()
                    {
                        self.open_stack(stack, i);
                        return;
                    }
                }
                ui.weak(string(v, "path"));
                ui.separator();
                section(ui, "Culling");
                ui.checkbox(&mut self.auto, "Advance after rating");
                self.reference_controls(ui);
                ui.weak("P   Pick      X   Reject      U   Clear");
                ui.weak("1–5   Rate      6–9   Label");
                if theme::action(ui, "Develop   D", true, true) {
                    self.select_module(Module::Develop)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_search_spans_group_filename_and_title_and_keeps_duplicates_selectable() {
        let items = [
            json!({"name":"First Dance","group":"Côte","filename":"A.lrtemplate","settings":{"exposure":1}}),
            json!({"name":"First Dance","group":"Côte","filename":"B.lrtemplate","settings":{"exposure":-1,"distortion":-28}}),
        ];
        assert!(matches_preset(
            &items[1],
            &library_index::terms("côte b.lrtemplate \"first dance\"")
        ));
        assert!(!matches_preset(
            &items[1],
            &library_index::terms("\"côte first\"")
        ));
        assert!(!matches_preset(&items[0], &["b.lrtemplate"]));
        for (width, light) in [(196., true), (320., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, !light);
            let mut query = "CÔTE B.LRTEMPLATE".to_owned();
            let mut chosen = None;
            for key in [Some(Key::Tab), None, Some(Key::Enter)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 360.),
                    )),
                    ..Default::default()
                };
                if let Some(key) = key {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        if let Some(row) = preset_list(ui, &items, &mut query) {
                            chosen = Some(row);
                        }
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
            }
            assert_eq!(chosen, Some(&items[1]));
        }
    }

    #[test]
    fn offline_count_handles_legacy_lists_and_compact_projects() {
        assert_eq!(unavailable(&Value::Null), 0);
        assert_eq!(unavailable(&json!({"missing":["a.jpg","b.dng"]})), 2);
        assert_eq!(unavailable(&json!({"missingCount":99_999})), 99_999);
    }

    #[test]
    fn incomplete_filter_fits_the_sidebar_and_accepts_keyboard_input() {
        let row = json!({"status":"Partially converted","skipped":["LongImportedSetting".repeat(10),"Texture"]});
        for (width, light) in [(196., true), (320., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, !light);
            let mut checked = false;
            for press in [false, true] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 360.),
                    )),
                    ..Default::default()
                };
                if press {
                    input.events.push(egui::Event::Key {
                        key: Key::Space,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        let toggle = review_options(ui, &mut checked, Some(&row));
                        if !press {
                            toggle.request_focus();
                        }
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
                assert_eq!(checked, press);
            }
        }
    }

    #[test]
    fn scrolling_sources_keeps_project_actions_and_row_ids_stable() {
        let ctx = Context::default();
        let items: Vec<_> = (0..1000).map(|i| json!(format!("Album {i}"))).collect();
        let mut last = None;
        let mut middle = None;
        for first in [0, 497, 500, 995, 1002] {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    let top = ui.cursor().top();
                    let y = top + first as f32 * 30.;
                    ui.set_clip_rect(egui::Rect::from_min_size(
                        egui::pos2(0., y),
                        vec2(240., 180.),
                    ));
                    let mut drawn = Vec::new();
                    source_rows(ui, &items, |ui, name| {
                        if name == "Album 500" {
                            let id = ui.next_auto_id();
                            assert_eq!(*middle.get_or_insert(id), id);
                        }
                        drawn.push(name.to_owned());
                        source_row(ui, Icon::Folder, name, false, None);
                    });
                    assert!(drawn.len() <= 8);
                    if first < 1000 {
                        assert!(drawn.contains(&format!("Album {first}")));
                    } else {
                        assert!(drawn.is_empty());
                    }
                    assert_eq!(ui.cursor().top() - top, 30_000.);
                    let id = ui.next_auto_id();
                    assert_eq!(*last.get_or_insert(id), id);
                });
            });
        }
        assert!(middle.is_some());
    }
}
