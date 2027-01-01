//! Replay a cull with decisions hidden. A report is read-only and detached
//! from the normal suggestion queues, selection and autosave.
mod targets;
use super::*;
use std::collections::HashMap;

const GROUPS: [&str; 5] = [
    "Missed by both",
    "Second Look only",
    "Shortlisted",
    "On shortlist",
    "Second Look only",
];

pub(super) struct Check {
    summary: Value,
    comparing: Option<usize>,
    frames: Vec<Value>,
    versions: Vec<usize>,
    winners: HashMap<i64, usize>,
    groups: [Vec<usize>; 5],
    group: usize,
    focus: usize,
    pictures: pictures::Cache,
}

impl Check {
    fn new(mut summary: Value, photos: &[Value]) -> Option<Self> {
        let mut by_key: HashMap<_, _> = photos
            .iter()
            .enumerate()
            .map(|(i, p)| ((string(p, "path"), string(p, "id")), i))
            .collect();
        let mut frames = std::mem::take(summary["frames"].as_array_mut()?);
        let mut groups: [Vec<usize>; 5] = Default::default();
        let mut winners = HashMap::new();
        let mut versions = Vec::with_capacity(frames.len());
        for (n, frame) in frames.iter().enumerate() {
            let path = frame["path"].as_str()?;
            versions.push(*by_key.get(&(path, frame["version"].as_str()?))?);
            for pair in frame["versions"].as_array()? {
                let index = by_key.remove(&(path, pair[0].as_str()?))?;
                if photos[index]["stamp"] != frame["stamp"] || photos[index]["revision"] != pair[1]
                {
                    return None;
                }
            }
            let selected = frame["suggested"] == true;
            let extra = !selected && frame["hint"].is_object();
            if selected {
                if let Some(g) = frame["group"].as_i64() {
                    winners.insert(g, n);
                }
            }
            let bucket = match string(frame, "reference") {
                "keep" if selected => 2,
                "keep" if extra => 1,
                "keep" => 0,
                "reject" if selected => 3,
                "reject" if extra => 4,
                _ => continue,
            };
            groups[bucket].push(n);
        }
        if !by_key.is_empty() {
            return None;
        }
        for frame in &mut frames {
            frame.as_object_mut()?.remove("versions");
        }
        let group = groups.iter().position(|g| !g.is_empty())?;
        Some(Self {
            summary,
            comparing: None,
            frames,
            versions,
            winners,
            groups,
            group,
            focus: 0,
            pictures: Default::default(),
        })
    }

    fn list(&mut self, ui: &mut Ui) {
        let before = self.group;
        for (i, name) in GROUPS.iter().enumerate() {
            if i == 0 {
                section(ui, "Saved keepers");
            }
            if i == 3 {
                section(ui, "Saved rejects");
            }
            let count = self.groups[i].len();
            if ui
                .add_enabled(
                    count > 0,
                    egui::SelectableLabel::new(self.group == i, format!("{name}  ·  {count}")),
                )
                .clicked()
            {
                self.group = i;
                self.focus = 0;
            }
        }
        ui.separator();
        let rows = &self.groups[self.group];
        let old = self.focus;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.focus > 0, egui::Button::new("Previous"))
                .clicked()
                || ui.input(|i| i.key_pressed(Key::ArrowLeft))
            {
                self.focus = self.focus.saturating_sub(1);
            }
            if ui
                .add_enabled(self.focus + 1 < rows.len(), egui::Button::new("Next"))
                .clicked()
                || ui.input(|i| i.key_pressed(Key::ArrowRight))
            {
                self.focus = (self.focus + 1).min(rows.len() - 1);
            }
        });
        ui.label(format!("{} of {}", self.focus + 1, rows.len()));
        let height = ui.available_height().clamp(120., 1200.);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("saved_pick_files")
            .max_height(height);
        if before != self.group || old != self.focus {
            let pos = self.focus as f32 * (30. + ui.spacing().item_spacing.y);
            scroll = scroll.vertical_scroll_offset((pos - height * 0.5).max(0.));
        }
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        scroll.show_rows(ui, 30., rows.len(), |ui, range| {
            for i in range {
                let path = string(&self.frames[rows[i]], "path");
                let item = egui::SelectableLabel::new(self.focus == i, base(path));
                if ui
                    .add_sized([ui.available_width(), 30.], item)
                    .on_hover_text(path)
                    .clicked()
                {
                    self.focus = i;
                }
            }
        });
    }

    fn show(&mut self, ctx: &Context, root: &str, photos: &[Value]) -> bool {
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(12);
        let stats = &self.summary;
        let total = &stats["originals"];
        let shortlist = &stats["shortlist"];
        let extra = &stats["extra"];
        egui::TopBottomPanel::top("pick_check_title")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    close |= ui.button("Back").clicked();
                    ui.heading("Saved picks");
                    let mut genre = string(stats, "genre").to_owned();
                    if let Some(first) = genre.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    let count = val(total, "total");
                    ui.label(format!(
                        "{genre}  ·  {}% target  ·  {count} {}",
                        stats["target"].as_f64().unwrap_or_default(),
                        if count == 1 { "original" } else { "originals" }
                    ));
                    if let Some(rows) = stats["targets"].as_array().filter(|r| r.len() > 1) {
                        if ui.button("Compare targets…").clicked() {
                            self.comparing =
                                rows.iter().position(|row| row["target"] == stats["target"]);
                        }
                    }
                    if stats["custom_weights"] == true {
                        ui.label("Custom project weights");
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let kept = val(total, "kept");
                    let found = val(shortlist, "kept");
                    let covered = found + val(extra, "kept");
                    ui.strong(format!("Shortlist  {found} of {kept} saved"));
                    ui.separator();
                    ui.label(format!("With Second Look  {covered} of {kept}"));
                    ui.separator();
                    let missed = val(stats, "missed");
                    if missed == 0 {
                        ui.colored_label(theme::success(ui), "All keepers found");
                    } else {
                        ui.strong(format!("{missed} still missed"));
                    }
                });
            });
        egui::TopBottomPanel::bottom("pick_check_notes")
            .frame(frame)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} shortlisted  ·  {} extra to review  ·  {} rejected  ·  {} without a decision",
                    val(shortlist, "total"),
                    val(extra, "total"),
                    val(total, "rejected"),
                    val(total, "unlabelled")
                ));
                ui.label("Scored without flags or stars. Each original counts once.");
            });
        let width = (ctx.screen_rect().width() * 0.24).clamp(192., 300.);
        egui::SidePanel::left("pick_check_groups")
            .resizable(false)
            .exact_width(width)
            .frame(frame)
            .show(ctx, |ui| {
                if ui.available_height() < 330. {
                    egui::ScrollArea::vertical().show(ui, |ui| self.list(ui));
                } else {
                    self.list(ui);
                }
            });
        let n = self.groups[self.group][self.focus];
        let candidate = &self.frames[n];
        let alternative = candidate["group"]
            .as_i64()
            .and_then(|g| self.winners.get(&g))
            .copied()
            .filter(|_| candidate["reason"] == "duplicate-inferior");
        egui::CentralPanel::default().show(ctx, |ui| {
            let height = (ui.available_height() - 154.).clamp(134., 800.);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading(GROUPS[self.group]);
                let mut pair = vec![n];
                pair.extend(alternative);
                ui.columns(pair.len(), |cols| {
                    for (slot, index) in pair.into_iter().enumerate() {
                        let ui = &mut cols[slot];
                        let row = &photos[self.versions[index]];
                        let analysis = &self.frames[index];
                        let title = if slot == 1 {
                            "Burst selection"
                        } else if self.group < 3 {
                            "Saved keeper"
                        } else {
                            "Saved reject"
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(title);
                            ui.label(string(row, "name"));
                            ui.label(conflict::decision_summary(row));
                        });
                        self.pictures.comparison_preview(
                            ui,
                            root,
                            index,
                            &json!({"path":row["path"],"source":row["source"],"settings":{}}),
                            height,
                        );
                        ui.label(string(row, "path"));
                        let score = |key: &str| analysis[key].as_f64().unwrap_or_default() * 100.;
                        ui.label(format!(
                            "Focus {:.0}  ·  Exposure {:.0}",
                            score("sharpness"),
                            score("exposure")
                        ));
                    }
                });
                if let Some(detail) = candidate["hint"]["detail"].as_str() {
                    ui.label(detail);
                } else {
                    let reason = match string(candidate, "reason") {
                        "duplicate-inferior" if alternative.is_some() => {
                            "A different frame from this burst made the shortlist."
                        }
                        "duplicate-inferior" => "Another frame ranked higher in this burst.",
                        "exposure bracket" => "Kept with the exposure bracket.",
                        _ if candidate["suggested"] == true => {
                            "Included in the shortlist at this target."
                        }
                        _ => "This frame fell below the shortlist cutoff.",
                    };
                    ui.label(reason);
                }
                ui.weak("Previews show the originals without Develop adjustments.");
            });
        });
        close
    }
}

impl Room {
    pub(super) fn receive_pick_check(&mut self, report: Value) {
        if self.pending.is_empty() {
            self.pick_check = Check::new(report, &self.photos);
            if self.pick_check.is_some() {
                return;
            }
        }
        self.fault =
            "Photos or saved decisions changed. Reopen the project and check again.".into();
    }
    fn target_action(&mut self, action: targets::Action) {
        let Some(review) = &mut self.pick_check else {
            return;
        };
        match action {
            targets::Action::Back => review.comparing = None,
            targets::Action::Use(rate) => {
                self.assisted.target = rate;
                self.message =
                    format!("Target set to {rate}%. Choose Suggest picks to update the queues.");
                self.pick_check = None;
            }
            targets::Action::Stay => (),
        }
    }

    pub(super) fn pick_check_panel(&mut self, ctx: &Context) {
        let Some(review) = self.pick_check.as_mut() else {
            return;
        };
        if let Some(index) = &mut review.comparing {
            let action = targets::show(ctx, &review.summary, index);
            self.target_action(action);
        } else if review.show(ctx, &self.root, &self.photos) {
            self.pick_check = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Room, Value) {
        let mut photos = vec![];
        let mut frames = vec![];
        let labels = [
            ("keep", false, false),
            ("keep", false, true),
            ("keep", true, true),
            ("reject", true, true),
            ("reject", false, true),
            ("unlabelled", true, false),
            ("keep", false, false),
        ];
        for (i, (label, selected, hint)) in labels.into_iter().enumerate() {
            let path = format!("day/{i}.jpg");
            let version = if i == 0 { "copy" } else { "master" };
            let mut ids = vec![json!(["master", i])];
            photos
                .push(json!({"path":path,"id":"master","stamp":i,"revision":i,"name":"Original"}));
            if i == 0 {
                ids.push(json!(["copy", 55]));
                photos.push(
                    json!({"path":path,"id":"copy","stamp":i,"revision":55,"name":"Film","flag":1}),
                );
            }
            frames.push(json!({
                "path":path,"version":version,"versions":ids,"stamp":i,"reference":label,
                "suggested":selected,"hint":hint.then(||json!({"detail":"Near cutoff"})),
                "reason":if i==0{"duplicate-inferior"}else{"other"},"group":if i==0{2}else{i},
            }));
        }
        let room = Room {
            photos,
            module: Module::Cull,
            visible: vec![0, 1],
            active: 1,
            ..Default::default()
        };
        (
            room,
            json!({"pick_check":{"genre":"general","target":25,"frames":frames,
            "originals":{"kept":4,"total":7},"shortlist":{"kept":1},"extra":{"kept":1},"missed":2}}),
        )
    }

    #[test]
    fn saved_check_keeps_versions_distinct_and_counts_each_frame_once() {
        let (mut room, report) = sample();
        room.receive_suggestions(report);
        let check = room.pick_check.unwrap();
        assert_eq!(
            check.groups,
            [vec![0, 6], vec![1], vec![2], vec![3], vec![4]]
        );
        assert_eq!(check.versions[0], 1);
        assert_eq!(check.winners[&2], 2);
    }

    #[test]
    fn check_refuses_new_versions_pending_changes_and_stale_decisions() {
        let (mut room, report) = sample();
        room.photos[0]["revision"] = json!(3);
        room.receive_suggestions(report);
        assert!(room.pick_check.is_none() && !room.fault.is_empty());
        let (mut room, report) = sample();
        room.photos.push(json!({"path":"other.jpg","id":"master"}));
        room.receive_suggestions(report);
        assert!(room.pick_check.is_none());
        let (mut room, report) = sample();
        room.pending.push_back(1);
        room.receive_suggestions(report);
        assert!(room.pick_check.is_none());
    }

    #[test]
    fn comparing_targets_preserves_current_frame_queues_and_decisions_until_explicit_use() {
        for (width, light) in [(640., true), (1340., false)] {
            let (mut room, mut report) = sample();
            let photos = room.photos.clone();
            room.assisted.target = 25;
            let rows: Vec<_> = [10, 20, 25, 30, 50, 75, 100]
                .into_iter()
                .map(|target| {
                    json!({
                        "target":target,"shortlist":{"kept":2,"total":3,"rejected":1},
                        "extra":{"kept":1,"total":2,"rejected":0},"missed":1
                    })
                })
                .collect();
            report["pick_check"]["targets"] = json!(rows);
            room.receive_suggestions(report);
            room.pick_check.as_mut().unwrap().comparing = Some(2);
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, !light);
            for (key, expected) in [
                (Key::ArrowDown, Some(3)),
                (Key::X, Some(3)),
                (Key::ArrowUp, Some(2)),
                (Key::ArrowUp, Some(1)),
                (Key::Escape, None),
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 480.),
                    )),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    room.show(ctx, false);
                });
                assert!(!output.shapes.is_empty());
                let check = room.pick_check.as_ref().unwrap();
                assert_eq!(check.comparing, expected);
                assert_eq!(check.focus, 0);
                assert_eq!(room.assisted.target, 25);
            }
            room.pick_check.as_mut().unwrap().comparing = Some(1);
            room.target_action(targets::Action::Use(20));
            assert!(room.pick_check.is_none());
            assert_eq!(room.assisted.target, 20);
            assert_eq!(room.active, 1);
            assert_eq!(room.visible, [0, 1]);
            assert_eq!(room.photos, photos);
            assert!(room.pending.is_empty() && room.job.is_none());
        }
    }

    #[test]
    fn navigating_a_report_never_rates_the_current_photo() {
        for (size, light) in [
            (egui::vec2(640., 480.), true),
            (egui::vec2(1350., 850.), false),
        ] {
            let (mut room, report) = sample();
            let photos = room.photos.clone();
            room.receive_suggestions(report);
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            for (key, focus) in [
                (Key::ArrowRight, 1),
                (Key::X, 1),
                (Key::ArrowLeft, 0),
                (Key::Escape, 0),
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    room.show(ctx, false);
                });
                assert!(!output.shapes.is_empty());
                if key != Key::Escape {
                    assert_eq!(room.pick_check.as_ref().unwrap().focus, focus);
                }
            }
            assert!(room.pick_check.is_none());
            assert_eq!(room.photos, photos);
            assert_eq!(room.active, 1);
            assert!(room.pending.is_empty() && room.changes.is_empty());
        }
    }
}
