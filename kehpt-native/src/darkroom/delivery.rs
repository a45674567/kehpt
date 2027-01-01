mod history;
mod queue;
use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Single,
    Jpegs,
    Proof,
    Returns,
}

impl Mode {
    fn supports_resume(self) -> bool {
        self != Self::Single
    }
}

#[derive(Default)]
pub(super) struct Delivery {
    mode: Mode,
    queue: queue::Queue,
    history: history::History,
    picks: bool,
    output: String,
    title: String,
    favourites: String,
    edge: u32,
    pub(super) plan: Value,
    pub(super) review: Option<proof_review::Review>,
    generation: u64,
    checked_locations: Option<String>,
    pub(super) finished: Value,
}

impl Delivery {
    pub(super) fn can_resume(&self) -> bool {
        self.queue.enabled || self.queue.selected.is_some()
    }
    pub(super) fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.plan = Value::Null;
        self.review = None;
        self.checked_locations = None;
    }
    pub(super) fn checked(&mut self, generation: u64, plan: Value) {
        if generation == self.generation {
            if let Some(job) = &mut self.queue.selected {
                // The shared queue can hold a gallery and a plain JPEG batch
                // with the same destination. Show only the verified settings.
                if plan["plan"] != job["plan"] {
                    self.plan = Value::Null;
                    return;
                }
                job["client_return"] = json!(plan["gallery"].is_string());
                for field in ["cached", "count", "edge", "proof_title", "output"] {
                    job[field] = plan[field].clone();
                }
            }
            self.plan = plan;
        }
    }
    fn locations_checked(&self) -> bool {
        self.plan["moved"].as_array().is_none_or(Vec::is_empty)
            || self
                .checked_locations
                .as_deref()
                .is_some_and(|id| self.plan["review"] == id)
    }

    fn locations(&mut self, ui: &mut Ui) {
        let Some(moved) = self.plan["moved"].as_array().filter(|m| !m.is_empty()) else {
            return;
        };
        ui.separator();
        let title = if moved.len() == 1 {
            "1 photo moved".to_owned()
        } else {
            format!("{} photos moved", moved.len())
        };
        ui.strong(title);
        ui.label("Original contents verified. Check the new paths before exporting.");
        egui::ScrollArea::vertical()
            .id_salt("moved_favourites")
            .max_height(156.)
            .show_rows(ui, 46., moved.len(), |ui, range| {
                for i in range {
                    let entry = &moved[i];
                    ui.allocate_ui(egui::vec2(ui.available_width(), 46.), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        for (label, key) in [("From", "from"), ("To", "to")] {
                            let path = string(entry, key);
                            let line = format!("{label}  ·  {path}");
                            let text = if key == "to" {
                                RichText::new(line).strong()
                            } else {
                                RichText::new(line)
                            };
                            ui.add(egui::Label::new(text).truncate())
                                .on_hover_text(path);
                        }
                    });
                }
            });
        let mut checked = self.locations_checked();
        if ui
            .checkbox(&mut checked, "I checked the new paths")
            .changed()
        {
            self.checked_locations = checked.then(|| string(&self.plan, "review").to_owned());
        }
    }

    fn args(&self, root: &str, write: bool) -> Vec<String> {
        let mut a = vec!["deliver".into(), root.into()];
        if let Some(job) = &self.queue.selected {
            a.extend([
                string(job, "output").into(),
                "--resume".into(),
                string(job, "plan").into(),
            ]);
        } else {
            a.push(self.output.clone());
            if self.mode == Mode::Returns {
                a.extend(["--favourites".into(), self.favourites.clone()]);
            } else {
                a.push("--selection".into());
                if self.mode == Mode::Proof {
                    a.extend(["--proof".into(), self.title.trim().into()]);
                }
            }
            if self.mode.supports_resume() && self.queue.enabled {
                a.push("--resumable".into());
            }
            if self.edge != 0 {
                a.extend(["--edge".into(), self.edge.to_string()]);
            }
        }
        if write {
            a.extend([
                "--write".into(),
                "--expect".into(),
                string(&self.plan, "plan").into(),
            ]);
        }
        a
    }
    fn controls(&mut self, ui: &mut Ui) {
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Single, "Single"),
                (Mode::Jpegs, "Batch"),
                (Mode::Proof, "Proof"),
                (Mode::Returns, "Returns"),
            ] {
                if ui.selectable_value(&mut self.mode, mode, label).changed() {
                    self.queue = Default::default();
                    self.edge = if mode == Mode::Proof { 2048 } else { 0 };
                    self.output.clear();
                    self.finished = Value::Null;
                    changed = true;
                }
            }
        });
        if self.queue.browsing() || self.finished["written"] == true {
            return;
        }
        match self.mode {
            Mode::Single => {}
            Mode::Returns => {
                section(ui, "Client favourites");
                ui.label("Load the list your client saved from a Kehpt proof gallery. Library filters are ignored.");
                if ui.button("Load saved list…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Saved favourites", &["json"])
                        .pick_file()
                    {
                        self.favourites = path.display().to_string();
                        changed = true;
                    }
                }
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.favourites)
                            .hint_text("Or paste the saved list path")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();
            }
            _ => {
                if self.mode == Mode::Proof {
                    section(ui, "Gallery title");
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.title)
                                .hint_text("Client proofs")
                                .char_limit(120)
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                }
                section(ui, "Include");
                ui.horizontal_wrapped(|ui| {
                    changed |= ui
                        .selectable_value(&mut self.picks, false, "In view")
                        .changed();
                    changed |= ui
                        .selectable_value(&mut self.picks, true, "Picks in view")
                        .changed();
                });
            }
        }
        if self.mode != Mode::Single {
            section(ui, "JPEG size");
            ui.horizontal_wrapped(|ui| {
                for (edge, name) in [(0, "Full"), (1600, "1600"), (2048, "2048"), (3840, "3840")] {
                    if self.mode == Mode::Proof && edge == 0 {
                        continue;
                    }
                    changed |= ui
                        .selectable_value(&mut self.edge, edge, name)
                        .on_hover_text("Maximum long edge in pixels")
                        .changed();
                }
            });
        }
        if self.mode.supports_resume() {
            changed |= self.queue.option(ui);
            if self.mode == Mode::Returns && self.queue.enabled {
                ui.weak("Resume uses this list and your reviewed edits. Start a new delivery for a revised list.");
            }
        }
        if changed {
            self.invalidate();
        }
    }
}

impl Room {
    fn batch_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.visible.iter().copied().filter(|&i| {
            let flag = val(&self.photos[i], "flag");
            flag >= 0 && (!self.delivery.picks || flag == 1)
        })
    }
    pub(super) fn match_returns(&mut self) -> Option<Vec<usize>> {
        let rows = self.delivery.plan["returned"].as_array()?;
        let by_key: BTreeMap<_, _> = self
            .photos
            .iter()
            .enumerate()
            .map(|(i, row)| ((string(row, "path"), string(row, "id")), i))
            .collect();
        let mut client = Vec::with_capacity(rows.len());
        for row in rows {
            let found = by_key
                .get(&(string(row, "path"), string(row, "id")))
                .copied()
                .filter(|i| {
                    let shown = &self.photos[*i];
                    row["revision"] == shown["revision"] && row["stamp"] == shown["stamp"]
                });
            let Some(index) = found else {
                self.fault =
                    "An edit changed on disk. Reload the folder to review the client selection."
                        .into();
                self.delivery.invalidate();
                return None;
            };
            client.push(index);
        }
        Some(client)
    }
    fn show_returned(&mut self) {
        let Some(client) = self.match_returns() else {
            return;
        };
        self.client = client.into_iter().collect();
        self.source = Source::Client;
        self.query.clear();
        self.min_star = 0;
        let approved = self.delivery.plan.take();
        let locations = self.delivery.checked_locations.take();
        self.filter();
        self.delivery.plan = approved;
        self.delivery.checked_locations = locations;
        self.view = View::Grid;
        self.before = false;
    }
    pub(super) fn start_batch(&mut self, ctx: &Context, write: bool, choices: Option<Vec<usize>>) {
        if write && !self.delivery.locations_checked() {
            return;
        }
        let mut args = self.delivery.args(&self.root, write);
        let data = if self.delivery.queue.selected.is_some() {
            None
        } else if self.delivery.mode == Mode::Returns {
            let selected = choices.unwrap_or_else(|| proof_review::approved(&self.delivery.plan));
            // Bind even a switch back to all current edits to the previous review.
            if !selected.is_empty()
                || self.delivery.plan["proofed"].as_u64().unwrap_or_default() > 0
            {
                args.push("--proof-choices".into());
                Some(json!({"review": self.delivery.plan["review"], "proofed": selected}))
            } else {
                None
            }
        } else {
            Some(Value::Array(
                self.batch_indices()
                    .map(|i| {
                        let row = &self.photos[i];
                        json!({
                            "path":row["path"],"id":row["id"],"source":row["source"],
                            "revision":row["revision"],"stamp":row["stamp"]
                        })
                    })
                    .collect(),
            ))
        };
        let task = if write {
            Task::Deliver
        } else {
            Task::CheckBatch(self.delivery.generation)
        };
        self.delivery.plan = Value::Null;
        self.delivery.finished = Value::Null;
        self.start(ctx, task, args, data);
    }
    pub(super) fn delivery_panel(&mut self, ui: &mut Ui) {
        let ready = self.ready();
        ui.spacing_mut().button_padding = egui::vec2(7., 5.);
        ui.spacing_mut().item_spacing = egui::vec2(4., 5.);
        if self.delivery.history.open() {
            self.history_panel(ui, ready);
            return;
        }
        ui.add_enabled_ui(ready, |ui| self.delivery.controls(ui));
        match self.delivery.mode {
            Mode::Single => {
                section(ui, "Current version");
                ui.label("Full-size JPEG   ·   sRGB");
                let active = !self.visible.is_empty() && self.photos[self.active]["legacy"] != true;
                if !active {
                    ui.weak("Select an editable version in the library.");
                }
                if theme::action(ui, "Export JPEG…", ready && active, true) {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_file_name("Select.jpg")
                        .add_filter("JPEG", &["jpg", "jpeg"])
                        .save_file()
                    {
                        self.start(
                            ui.ctx(),
                            Task::Export,
                            vec!["export".into(), self.root.clone(), p.display().to_string()],
                            Some(self.photos[self.active].clone()),
                        );
                    }
                }
            }
            _ => self.batch_panel(ui, ready),
        }
        if let Some(detail) = self.delivery.finished["history_warning"].as_str() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Export complete. Kehpt could not save the history record.",
            )
            .on_hover_text(detail);
        }
        ui.separator();
        if theme::action(ui, "Delivery history…", ready, false) {
            self.fetch_history(ui.ctx(), None);
        }
        if theme::action(ui, "Classic delivery…", ready, false) {
            self.tools_page = Some(2)
        }
    }
    fn batch_panel(&mut self, ui: &mut Ui, ready: bool) {
        let returns = self.delivery.mode == Mode::Returns;
        let proof = self.delivery.mode == Mode::Proof;
        let d = &mut self.delivery;
        if d.finished["written"] == true {
            ui.separator();
            ui.strong(format!("{} JPEGs verified", d.finished["count"]));
            ui.label(string(&d.finished, "output"));
            if val(&d.finished, "reused") > 0 {
                ui.label(format!(
                    "{} reused from the saved batch",
                    d.finished["reused"]
                ));
            }
            if d.finished["cleanup_pending"] == true {
                ui.label("Delivery complete. Discard the extra local copy under Saved batches.");
            }
            if let Some(title) = d.finished["proof_title"].as_str() {
                ui.strong(title);
                ui.label("Share the gallery folder. Your client can open index.html, select favourites and choose Save List.");
            }
            if ui.button("New delivery").clicked() {
                d.finished = Value::Null;
                d.queue = Default::default();
                d.output.clear();
            }
            return;
        }
        if d.mode.supports_resume() && self.saved_batches(ui, ready) {
            return;
        }
        let valid = if returns {
            !self.delivery.favourites.trim().is_empty()
        } else {
            let count = self.batch_indices().count();
            ui.label(format!("{count} versions   ·   Rejects excluded"));
            count > 0 && (!proof || !self.delivery.title.trim().is_empty())
        };
        let d = &mut self.delivery;
        section(ui, "Destination");
        ui.weak("Choose a new folder outside this project.");
        ui.add_enabled_ui(ready, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Choose…").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .set_title("New delivery folder")
                        .set_file_name(if proof { "Proofs" } else { "Selects" })
                        .save_file()
                    {
                        d.output = p.display().to_string();
                        d.invalidate();
                    }
                }
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut d.output)
                            .hint_text("New folder path")
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    d.invalidate();
                }
            });
        });
        let checked = d.plan["plan"].is_string();
        if checked && returns && ui.button("Show client favourites").clicked() {
            self.show_returned();
            return;
        }
        let mut label = "Check delivery".to_string();
        if checked {
            d.locations(ui);
            let count = val(&d.plan, "count");
            let changed = d.plan["changed"].as_array().map_or(0, Vec::len);
            ui.separator();
            if changed > 0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{changed} of {count} edits changed since proofing."),
                );
                if ui.button("Compare changed edits…").clicked() {
                    self.open_proof_review();
                    return;
                }
                let proofed = val(&d.plan, "proofed");
                if proofed > 0 {
                    ui.label(format!("{proofed} proofed  ·  {} current", count - proofed));
                    label = format!("Export {count} reviewed JPEGs");
                } else {
                    label = format!("Use current edits for {count}");
                }
            } else if val(&d.plan, "cached") > 0 {
                ui.label(format!("{} saved JPEGs to verify", d.plan["cached"]));
                label = if proof {
                    format!("Resume {count} proofs")
                } else {
                    format!("Resume {count} JPEGs")
                };
            } else if proof {
                label = format!("Create {count} proofs");
            } else {
                label = format!("Export {count} JPEGs");
            }
        }
        if theme::action(
            ui,
            &label,
            ready && valid && !d.output.trim().is_empty() && d.locations_checked(),
            true,
        ) {
            self.start_batch(ui.ctx(), checked, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_view_matches_the_exact_copy_without_changing_ratings() {
        let rows = json!([{"path":"a.jpg","id":"original","star":3},{"path":"a.jpg","id":"copy","star":2}]);
        let mut room = Room {
            photos: rows.as_array().unwrap().clone(),
            min_star: 5,
            ..Default::default()
        };
        room.delivery.plan = json!({"returned":[rows[1]],"plan":"approved"});
        room.show_returned();
        assert_eq!(room.visible, [1]);
        assert_eq!(room.active, 1);
        assert_eq!(room.delivery.plan["plan"], "approved");
        assert_eq!(room.photos, rows.as_array().unwrap().clone());
        room.delivery.plan = json!({"returned":[{"id":"missing"}],"plan":"invalid"});
        room.show_returned();
        assert!(room.delivery.plan.is_null());
        assert!(!room.fault.is_empty());
    }
    #[test]
    fn path_confirmation_is_bound_to_the_verified_return_list() {
        let mut room = Room::default();
        let checked =
            json!({"plan":"one","review":"paths-1","moved":[{"from":"a.jpg","to":"b.jpg"}]});
        room.delivery.checked(0, checked.clone());
        assert!(!room.delivery.locations_checked());
        room.start_batch(&Context::default(), true, None);
        assert!(room.job.is_none());
        room.delivery.checked_locations = Some("paths-1".to_string());
        assert!(room.delivery.locations_checked());
        // A different choice of settings for these same files is safe.
        room.delivery.plan["plan"] = json!("two");
        assert!(room.delivery.locations_checked());
        room.delivery.plan["review"] = json!("paths-2");
        assert!(!room.delivery.locations_checked());
        room.delivery.invalidate();
        room.delivery.checked(1, checked);
        assert!(!room.delivery.locations_checked());
        room.delivery.checked(1, json!({"moved":[]}));
        assert!(room.delivery.locations_checked());
    }
    #[test]
    fn long_moved_paths_fit_compact_and_wide_inspectors() {
        let long = "A very long folder name/".repeat(14);
        let mut delivery = Delivery {
            plan: json!({
                "review":"paths", "moved":(0..1000).map(|i| json!({
                    "from":format!("{long}Photo-{i}.jpg"), "to":format!("Portraits/{long}{i}.jpg")
                })).collect::<Vec<_>>()
            }),
            ..Default::default()
        };
        for (width, light) in [(208., true), (364., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 480.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    delivery.locations(ui);
                    assert!(ui.min_rect().width() <= available + 1.);
                });
            });
            assert!(!output.shapes.is_empty() && output.shapes.len() < 200);
            assert!(!delivery.locations_checked());
        }
    }
    #[test]
    fn only_visible_non_rejected_versions_enter_a_batch() {
        let mut room = Room {
            photos: vec![
                json!({"flag":0}),
                json!({"flag":-1}),
                json!({"flag":1}),
                json!({"flag":1}),
            ],
            visible: vec![2, 0, 1],
            ..Default::default()
        };
        assert_eq!(room.batch_indices().collect::<Vec<_>>(), [2, 0]);
        room.delivery.picks = true;
        assert_eq!(room.batch_indices().collect::<Vec<_>>(), [2]);
        let generation = room.delivery.generation;
        room.filter();
        room.delivery.checked(generation, json!({"plan":"stale"}));
        assert_eq!(room.delivery.plan, Value::Null);
    }
}
