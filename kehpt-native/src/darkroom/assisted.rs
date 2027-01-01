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
    target: u8,
    originals: usize,
    rows: HashMap<usize, Value>,
    groups: HashMap<i64, usize>,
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
    pub(super) fn in_group(&self, i: usize, group: i64) -> bool {
        self.rows.get(&i).is_some_and(|v| v["group"] == group)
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
        None
    }
    pub(super) fn explain(&self, ui: &mut Ui, i: usize) -> Option<i64> {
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
        let n = *self.groups.get(&group)?;
        (n > 1 && ui.button(format!("Survey burst  ·  {n}")).clicked()).then_some(group)
    }
}
impl Room {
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
                "Rank without flags or ratings and see which of your keepers would be missed.",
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
        let mut groups = HashMap::new();
        let Some(entries) = result["analysis"].as_array_mut() else {
            self.fault = "Missing analysis results".into();
            return;
        };
        let count = entries.len();
        for v in entries {
            if let Some(i) = first.remove(string(v, "path")) {
                if self.photos[i]["stamp"] == v["stamp"] {
                    if let Some(g) = v["group"].as_i64() {
                        *groups.entry(g).or_default() += 1;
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
        a.groups = groups;
        self.message = format!(
            "{} suggested  ·  {} for a second look",
            a.suggested, a.second
        );
        if self.module == Module::Cull || matches!(self.source, Source::Burst(_)) {
            self.source = if a.suggested > 0 {
                Source::Suggested
            } else if a.second > 0 {
                Source::SecondLook
            } else {
                Source::All
            };
            self.query.clear();
            self.min_star = 0;
        }
        self.filter();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
