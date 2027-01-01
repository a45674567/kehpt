//! A review queue is a snapshot. Only explicit decisions enter sidecars.
use super::*;
use std::collections::HashMap;

const GENRES: [(&str, &str); 7] = [
    ("General", "Balance focus, light and expression."),
    ("Wedding", "Give more weight to eyes and focus."),
    ("Portrait", "Prioritise sharp faces and open eyes."),
    ("Event", "Balance light, focus and expression."),
    ("Sport", "Prioritise sharp action."),
    ("Landscape", "Judge focus and light only."),
    ("Documentary", "Give expressions more weight."),
];

#[derive(Default)]
pub(super) struct Assisted {
    genre: usize,
    pub(super) target: u8,
    originals: usize,
    rows: HashMap<usize, Value>,
    pub(super) bursts: bursts::Index,
    pub(super) variations: variations::Index,
    copies: HashMap<u64, usize>,
    copy_count: usize,
    suggested: usize,
    second: usize,
}

impl Assisted {
    pub(super) fn new(photos: &[Value]) -> Self {
        Self {
            target: 25,
            originals: photos
                .iter()
                .map(|v| string(v, "path"))
                .collect::<std::collections::HashSet<_>>()
                .len(),
            ..Self::default()
        }
    }
    pub(super) fn suggested(&self, i: usize) -> bool {
        self.rows.get(&i).is_some_and(|v| v["suggested"] == true)
    }
    pub(super) fn second(&self, i: usize) -> bool {
        self.rows.get(&i).is_some_and(|v| v["hint"].is_object())
    }
    pub(super) fn group(&self, i: usize) -> Option<i64> {
        self.rows.get(&i)?["group"].as_i64()
    }
    fn copies_of(&self, i: usize) -> Option<(u64, usize)> {
        let id = self.rows.get(&i)?["copy_set"].as_u64()?;
        Some((id, *self.copies.get(&id)?))
    }
    pub(super) fn in_copies(&self, i: usize, set: Option<u64>) -> bool {
        self.copies_of(i)
            .is_some_and(|(id, _)| set.is_none_or(|s| id == s))
    }
    pub(super) fn copy_panel(&self, ui: &mut Ui, i: usize, source: &Source) -> Option<Source> {
        let (id, n) = self.copies_of(i)?;
        ui.strong(format!("{n} exact copies"));
        ui.add(
            egui::Label::new(string(&self.rows[&i], "path"))
                .wrap()
                .selectable(true),
        );
        ui.weak("Each file keeps its own edits and ratings.");
        let (title, next) = if source == &Source::Copies(Some(id)) {
            ("All exact copies", None)
        } else {
            ("Survey copies", Some(id))
        };
        let clicked = ui.button(title).clicked();
        ui.separator();
        clicked.then_some(Source::Copies(next))
    }
    pub(super) fn queues(&self, ui: &mut Ui, source: &Source) -> Option<Source> {
        if self.rows.is_empty() {
            return None;
        }
        for (s, title, n) in [
            (Source::Suggested, "Suggested picks", self.suggested),
            (Source::SecondLook, "Second Look", self.second),
        ] {
            if ui
                .selectable_label(source == &s, format!("{title}  ·  {n}"))
                .clicked()
            {
                return Some(s);
            }
        }
        if let Some(queue) = self.variations.queue(ui, source) {
            return Some(queue);
        }
        if self.copy_count > 0
            && ui
                .selectable_label(
                    matches!(source, Source::Copies(_)),
                    format!("Exact copies  ·  {}", self.copy_count),
                )
                .on_hover_text("Show all files with byte-identical originals across folders.")
                .clicked()
        {
            return Some(Source::Copies(None));
        }
        None
    }
    pub(super) fn explain(
        &self,
        ui: &mut Ui,
        i: usize,
        source: &Source,
        pinned: bool,
    ) -> Option<i64> {
        let v = self.rows.get(&i)?;
        section(ui, "Analysis");
        let label = if v["protected"] == true {
            "Existing decision"
        } else if self.suggested(i) {
            "Suggested pick"
        } else if v["reason"] == "duplicate-inferior" {
            "Burst alternative"
        } else {
            "Outside shortlist"
        };
        ui.colored_label(accent(ui), RichText::new(label).strong());
        for (key, title) in [("sharpness", "Focus"), ("exposure", "Exposure")] {
            let score = v[key].as_f64().unwrap_or_default().clamp(0., 1.);
            ui.horizontal(|ui| {
                ui.add_sized([68., 18.], egui::Label::new(title));
                ui.add(
                    egui::ProgressBar::new(score as f32)
                        .desired_width((ui.available_width() - 40.).max(45.))
                        .desired_height(5.)
                        .fill(accent(ui)),
                );
                ui.monospace(format!("{:>3.0}", score * 100.));
            });
        }
        if let Some(hint) = v["hint"].as_object() {
            ui.strong(hint["label"].as_str().unwrap_or_default());
            ui.label(hint["detail"].as_str().unwrap_or_default());
        } else if v["reason"] == "exposure bracket" {
            ui.label("Part of an exposure bracket.");
        }
        let group = v["group"].as_i64()?;
        let n = self.bursts.members(group).len();
        let action = if pinned { "Compare" } else { "Survey" };
        (n > 1
            && source != &Source::Burst(group)
            && ui.button(format!("{action} burst  ·  {n}")).clicked())
        .then_some(group)
    }
}
impl Room {
    pub(super) fn review_set(&mut self, source: Source) {
        if matches!(source, Source::Burst(_)) {
            self.enter_bursts();
        } else if matches!(source, Source::Variations(_)) {
            self.view = View::Compare;
            self.before = false;
        } else if source == Source::Copies(None) {
            self.view = View::Grid;
        } else {
            self.view = View::Survey;
        }
        self.source = source;
        self.query.clear();
        self.filters = Filters::default();
        self.filter();
    }
    pub(super) fn assist_controls(&mut self, ui: &mut Ui) {
        section(ui, "Assisted cull");
        let prefs = &mut self.assisted;
        egui::ComboBox::from_id_salt("genre")
            .width(ui.available_width())
            .selected_text(GENRES[prefs.genre].0)
            .show_ui(ui, |ui| {
                for (i, (name, _)) in GENRES.iter().enumerate() {
                    ui.selectable_value(&mut prefs.genre, i, *name);
                }
            });
        ui.weak(GENRES[prefs.genre].1);
        ui.add_space(3.);
        ui.strong("Target keep rate");
        ui.spacing_mut().slider_width = (ui.available_width() - 58.).max(70.);
        ui.add(egui::Slider::new(&mut prefs.target, 1..=100).suffix("%"));
        let n = prefs.originals;
        let target = (n * usize::from(prefs.target) / 100).max(1).min(n);
        ui.label(format!("About {target} of {n} originals"));
        ui.weak("Includes picks and rated photos. Flags and stars stay as you set them.");
        let ready = n > 0 && self.ready();
        let suggest = theme::action(ui, "Suggest picks", ready, true);
        let check = ui
            .add_enabled(ready, egui::Button::new("Check saved picks…"))
            .on_hover_text(
                "Compare keep rates and see which saved keepers would be missed. Flags and ratings are hidden during ranking.",
            )
            .clicked();
        if suggest || check {
            let mut args = vec![
                "suggest".into(),
                self.root.clone(),
                "--genre".into(),
                GENRES[self.assisted.genre].0.to_lowercase(),
                "--target".into(),
                self.assisted.target.to_string(),
            ];
            if check {
                args.push("--check-picks".into());
            }
            self.start(ui.ctx(), Task::Suggest, args, None);
        }
        ui.separator();
    }
    pub(super) fn receive_suggestions(&mut self, mut result: Value) {
        if result["pick_check"].is_object() {
            self.receive_pick_check(result["pick_check"].take());
            return;
        }
        let mut first = HashMap::new();
        for (i, v) in self.photos.iter().enumerate() {
            first.entry(string(v, "path")).or_insert(i);
        }
        let mut rows = HashMap::new();
        let mut copies = HashMap::<u64, usize>::new();
        let Some(entries) = result["analysis"].as_array_mut() else {
            self.fault = "Missing analysis results".into();
            return;
        };
        let count = entries.len();
        for v in entries {
            if let Some(i) = first.remove(string(v, "path")) {
                if self.photos[i]["stamp"] == v["stamp"] {
                    if let Some(id) = v["copy_set"].as_u64() {
                        *copies.entry(id).or_default() += 1;
                    }
                    rows.insert(i, v.take());
                }
            }
        }
        if !first.is_empty() || rows.len() != count {
            self.fault = "Photos changed during analysis. Reopen the project and try again.".into();
            return;
        }
        let a = &mut self.assisted;
        a.suggested = rows.values().filter(|v| v["suggested"] == true).count();
        a.second = rows.values().filter(|v| v["hint"].is_object()).count();
        a.rows = rows;
        a.bursts = bursts::Index::new(&a.rows);
        a.variations = variations::Index::new(&a.rows);
        copies.retain(|_, n| *n > 1);
        a.copy_count = copies.values().sum();
        a.copies = copies;
        self.message = format!(
            "{} suggested  ·  {} for a second look",
            a.suggested, a.second
        );
        if self.module == Module::Cull
            || matches!(
                self.source,
                Source::Burst(_) | Source::Copies(_) | Source::Variations(_)
            )
        {
            self.source = if a.suggested > 0 {
                Source::Suggested
            } else if a.second > 0 {
                Source::SecondLook
            } else {
                Source::All
            };
            self.query.clear();
            self.filters = Filters::default();
        }
        self.filter();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_surveys_span_folders_exclude_versions_and_refresh_with_analysis() {
        let mut room = Room {
            module: Module::Cull,
            photos: vec![
                json!({"path":"a/01.jpg","stamp":1,"star":5}),
                json!({"path":"a/01.jpg","stamp":1,"name":"Mono"}),
                json!({"path":"a/02.jpg","stamp":2}),
                json!({"path":"b/01.jpg","stamp":3,"flag":-1}),
                json!({"path":"b/02.jpg","stamp":4}),
                json!({"path":"c.jpg","stamp":5}),
            ],
            ..Default::default()
        };
        let original = room.photos.clone();
        let mut result = json!({"analysis":[
            {"path":"b/01.jpg","stamp":3,"copy_set":1,"group":7},
            {"path":"a/01.jpg","stamp":1,"copy_set":1,"group":3},
            {"path":"b/02.jpg","stamp":4,"copy_set":2,"group":7},
            {"path":"a/02.jpg","stamp":2,"copy_set":2,"group":3},
            {"path":"c.jpg","stamp":5,"group":7}
        ]});
        room.receive_suggestions(result.clone());
        assert_eq!(room.assisted.copy_count, 4);
        room.review_set(Source::Copies(None));
        assert_eq!(room.visible, [0, 2, 3, 4]);
        assert!(room.view == View::Grid);
        room.active = 3;
        room.filters = Filters::at_least(5);
        room.query = "b/".into();
        room.review_set(Source::Copies(Some(1)));
        assert_eq!(room.visible, [0, 3]);
        assert_eq!(room.active, 3);
        assert!(room.view == View::Survey);
        for row in result["analysis"].as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("copy_set");
        }
        room.receive_suggestions(result);
        assert_eq!(room.assisted.copy_count, 0);
        assert_eq!(room.visible.len(), 6);
        assert_eq!(original, room.photos);
        assert!(room.pending.is_empty());
    }
    #[test]
    fn suggestions_bind_to_the_first_version_without_saving_and_reject_stale_results() {
        let mut room = Room {
            module: Module::Cull,
            photos: vec![
                json!({"path":"a","stamp":1}),
                json!({"path":"a","stamp":1,"name":"Copy"}),
                json!({"path":"b","stamp":2}),
            ],
            ..Default::default()
        };
        room.assisted = Assisted::new(&room.photos);
        assert_eq!(room.assisted.originals, 2);
        let original = room.photos.clone();
        let mut scores = json!({"analysis":[{"path":"b","stamp":2,"hint":{},"group":8},{"path":"a","stamp":1,"suggested":true,"group":8}]});
        room.receive_suggestions(scores.clone());
        assert_eq!(room.visible, [0]);
        room.source = Source::SecondLook;
        room.filter();
        assert_eq!(room.visible, [2]);
        room.source = Source::Burst(8);
        room.filter();
        assert_eq!(room.visible, [0, 2]);
        assert_eq!(original, room.photos);
        assert!(room.pending.is_empty());
        scores["analysis"][0]["stamp"] = json!(3);
        room.receive_suggestions(scores);
        assert!(!room.fault.is_empty());
    }
}
