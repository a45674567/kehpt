//! Project-local adjustment transfers. A review freezes a source snapshot
//! and the filtered list. Only one destination enters autosave at a time.
use super::*;
use egui::{vec2, Button};

const LINEAR: usize = 3;
const FILM: usize = 16;
const GROUPS: [&str; 18] = [
    "Profile",
    "Exposure",
    "Tone",
    "Linear colour",
    "Colour",
    "Mixer",
    "Curves",
    "Vignette",
    "Grain",
    "Regions",
    "B&W mix",
    "Presence",
    "Colour grading",
    "Sharpening",
    "Noise reduction",
    "Calibration",
    "Film negative",
    "Lens distortion",
];
type Groups = [bool; GROUPS.len()];

// Allow only global Develop controls. In particular, never transfer a mask
// asset reference, a spot repair, a face treatment or a version identity.
fn group(key: &str) -> Option<usize> {
    Some(match key {
        "look" => 0,
        "distortion" => 17,
        "exposure" => 1,
        "contrast" | "shadows" | "highlights" | "whites" | "blacks" => 2,
        "curve_shadows" | "darks" | "lights" | "curve_highlights" | "shadow_split"
        | "midtone_split" | "highlight_split" => 9,
        "linear" => LINEAR,
        "saturation" | "vibrance" => 4,
        "texture" | "clarity" | "dehaze" => 11,
        _ if kehpt_render::sharpen::KEYS.contains(&key) => 13,
        _ if kehpt_render::noise::CONTROLS.iter().any(|c| c.0 == key) => 14,
        _ if kehpt_render::grading::controls().any(|field| field.key == key) => 12,
        "point_curves" | "enable_curves" => 6,
        "enable_mixer" => 5,
        "enable_bw" => 10,
        "enable_regions" => 9,
        "enable_sharpen" => 13,
        "enable_noise" => 14,
        "enable_grading" => 12,
        "enable_calibration" => 15,
        _ if kehpt_render::calibration::CONTROLS
            .iter()
            .any(|c| c.0 == key) =>
        {
            15
        }
        "enable_presence" => 11,
        "enable_vignette" => 7,
        "enable_grain" => 8,
        "vignette" | "midpoint" | "feather" | "roundness" | "protect" => 7,
        "grain" | "grain_size" | "roughness" => 8,
        _ => match key.split_once('_')? {
            (
                component @ ("hue" | "saturation" | "luminance" | "bw"),
                "red" | "orange" | "yellow" | "green" | "aqua" | "blue" | "purple" | "magenta",
            ) => {
                if component == "bw" {
                    10
                } else {
                    5
                }
            }
            _ => return None,
        },
    })
}

fn same(a: &Value, b: &Value) -> bool {
    a == b || (a.is_number() && a.as_f64() == b.as_f64())
}

#[derive(Clone)]
struct SourceEdit {
    index: usize,
    title: String,
    values: serde_json::Map<String, Value>,
    defaults: Value,
}

impl SourceEdit {
    fn capture(index: usize, row: &Value, defaults: &Value) -> Self {
        let values = row["settings"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| group(k).is_some() && !same(v, &defaults[k]))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Self {
            index,
            title: format!("{}  ·  {}", string(row, "path"), string(row, "name")),
            values,
            defaults: defaults.clone(),
        }
    }

    fn edited(&self) -> Groups {
        let mut edited = [false; GROUPS.len()];
        for g in self.values.keys().filter_map(|k| group(k)) {
            edited[g] = true;
        }
        if let Some(linear) = self.values.get("linear").and_then(Value::as_object) {
            if linear.contains_key("negative") {
                edited[FILM] = true;
                // A base-only sample should not reset each frame's balance.
                edited[LINEAR] = linear.len() > 1;
            }
        }
        edited
    }

    fn apply(&self, settings: &Value, groups: Groups) -> Value {
        let selected = |key: &str| group(key).is_some_and(|g| groups[g]);
        let mut result = settings.clone();
        if let Some(values) = result.as_object_mut() {
            // Sparse recipes omit neutral values. Reset the entire checked
            // group, including controls absent from the source.
            values.retain(|key, old| {
                !selected(key) || same(old, &self.defaults[key]) || self.values.contains_key(key)
            });
            for (key, value) in &self.values {
                if selected(key) && !same(value, &settings[key]) {
                    values.insert(key.clone(), value.clone());
                }
            }
        }
        // Film conversion runs inside Linear colour but can be synced
        // independently of each frame's white balance and roll-off.
        if groups[FILM] || groups[LINEAR] {
            let film = if groups[FILM] {
                self.values.get("linear").and_then(|v| v.get("negative"))
            } else {
                settings["linear"].get("negative")
            };
            if let Some(negative) = film {
                result["linear"]["negative"] = negative.clone();
            } else if let Some(linear) = result.get_mut("linear").and_then(Value::as_object_mut) {
                linear.remove("negative");
            }
        }
        result
    }
}

struct Destination {
    index: usize,
    checked: bool,
}

struct Review {
    source: SourceEdit,
    groups: Groups,
    edited: Groups,
    targets: Vec<Destination>,
    focus: usize,
    pictures: pictures::Cache,
}

struct Batch {
    source: SourceEdit,
    groups: Groups,
    queue: VecDeque<usize>,
    total: usize,
    saved: usize,
    unchanged: usize,
    current: Option<usize>,
    stop: bool,
}

#[derive(Default)]
pub(super) struct State {
    copied: Option<SourceEdit>,
    review: Option<Review>,
    batch: Option<Batch>,
}

impl State {
    pub(super) fn running(&self) -> bool {
        self.batch.is_some()
    }
    pub(super) fn open(&self) -> bool {
        self.review.is_some() || self.running()
    }
}

impl Room {
    fn can_copy(&self) -> bool {
        self.module == Module::Develop
            && !self.before
            && !self.visible.is_empty()
            && !self.copy_incomplete()
            && self
                .photos
                .get(self.active)
                .is_some_and(|p| p["legacy"] != true)
    }

    pub(super) fn copy_settings(&mut self) {
        if !self.can_copy() {
            return;
        }
        let source = SourceEdit::capture(
            self.active,
            &self.photos[self.active],
            &self.info["defaults"],
        );
        self.message = format!(
            "Copied settings from {}",
            base(string(&self.photos[self.active], "path"))
        );
        self.sync.copied = Some(source);
    }

    pub(super) fn review_settings(&mut self, paste: bool) {
        if !self.can_copy() || !self.ready() {
            return;
        }
        let source = if paste {
            let Some(copy) = self.sync.copied.clone() else {
                return;
            };
            copy
        } else {
            SourceEdit::capture(
                self.active,
                &self.photos[self.active],
                &self.info["defaults"],
            )
        };
        let edited = source.edited();
        let mut targets = Vec::new();
        let mut focus = 0;
        for &i in &self.visible {
            if i == source.index || self.photos[i]["legacy"] == true || self.photos[i]["flag"] == -1
            {
                continue;
            }
            let checked = paste && i == self.active;
            if checked {
                focus = targets.len();
            }
            targets.push(Destination { index: i, checked });
        }
        self.sync.review = Some(Review {
            source,
            groups: edited,
            edited,
            targets,
            focus,
            pictures: Default::default(),
        });
        self.detail = Default::default();
    }

    pub(super) fn sync_buttons(&mut self, ui: &mut Ui) {
        let enabled = self.can_copy();
        if ui
            .add_enabled(enabled, Button::new("Copy"))
            .on_hover_text("Copy global settings for this project  ·  Shift+C")
            .clicked()
        {
            self.copy_settings();
        }
        let review = enabled && self.ready();
        if ui
            .add_enabled(review && self.sync.copied.is_some(), Button::new("Paste…"))
            .on_hover_text("Review copied settings on this version  ·  Shift+V")
            .clicked()
        {
            self.review_settings(true);
        }
        if ui
            .add_enabled(review, Button::new("Sync…"))
            .on_hover_text("Choose versions to receive settings from this photo")
            .clicked()
        {
            self.review_settings(false);
        }
    }

    // Resume only after Save has returned successfully. On a conflict or
    // write error leave the affected item to normal recovery and stop here.
    pub(super) fn advance_sync(&mut self, ctx: &Context) {
        if self.job.is_some() {
            return;
        }
        let Some(mut batch) = self.sync.batch.take() else {
            return;
        };
        if self.blocked {
            if let Some(i) = batch.current {
                self.select(i);
            }
            self.message = format!(
                "Sync stopped  ·  {} saved  ·  {} left untouched",
                batch.saved,
                batch.queue.len()
            );
            return;
        }
        if batch.current.take().is_some() {
            batch.saved += 1;
        }
        while !batch.stop {
            let Some(i) = batch.queue.pop_front() else {
                break;
            };
            let prior = &self.photos[i]["settings"];
            let next = batch.source.apply(prior, batch.groups);
            if *prior == next {
                batch.unchanged += 1;
                // Yield to the Stop button even on a long run of matching versions.
                if batch.unchanged.is_multiple_of(128) && !batch.queue.is_empty() {
                    self.sync.batch = Some(batch);
                    ctx.request_repaint();
                    return;
                }
                continue;
            }
            self.last_change = None;
            self.adjust_version(i, next);
            self.last_change = None;
            batch.current = Some(i);
            self.sync.batch = Some(batch);
            ctx.request_repaint();
            return;
        }
        let outcome = if batch.queue.is_empty() {
            "Sync complete"
        } else {
            "Sync stopped"
        };
        self.message = format!(
            "{outcome}  ·  {} saved  ·  {} unchanged  ·  {} remaining",
            batch.saved,
            batch.unchanged,
            batch.queue.len()
        );
    }

    pub(super) fn sync_panel(&mut self, ctx: &Context) {
        if let Some(batch) = &mut self.sync.batch {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add_space((ui.available_height() * 0.32).max(10.));
                ui.vertical_centered(|ui| {
                    ui.heading("Saving adjustments");
                    if let Some(i) = batch.current {
                        ui.label(string(&self.photos[i], "path"));
                    }
                    let done = batch.saved + batch.unchanged;
                    ui.add_space(12.);
                    ui.add(
                        egui::ProgressBar::new(done as f32 / batch.total as f32)
                            .desired_width(ui.available_width().min(460.))
                            .text(format!("{done} of {}", batch.total)),
                    );
                    ui.add_space(12.);
                    if batch.stop {
                        ui.label("Finishing the current version…");
                    } else if ui.button("Stop after this version").clicked()
                        || ctx.input(|i| i.key_pressed(Key::Escape))
                    {
                        batch.stop = true;
                    }
                    ui.weak("Completed versions keep their edits and history.");
                });
            });
            return;
        }
        let Some(review) = self.sync.review.as_mut() else {
            return;
        };
        let (cancel, apply) = review.show(ctx, &self.root, &self.photos);
        if cancel {
            self.sync.review = None;
        } else if apply {
            let review = self.sync.review.take().unwrap();
            self.sync.batch = Some(review.into_batch());
            ctx.request_repaint();
        }
    }
}

impl Review {
    fn into_batch(self) -> Batch {
        let queue: VecDeque<_> = self
            .targets
            .iter()
            .filter(|v| v.checked)
            .map(|v| v.index)
            .collect();
        Batch {
            source: self.source,
            groups: self.groups,
            total: queue.len(),
            queue,
            saved: 0,
            unchanged: 0,
            current: None,
            stop: false,
        }
    }

    fn show(&mut self, ctx: &Context, root: &str, photos: &[Value]) -> (bool, bool) {
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut apply = false;
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(14);
        egui::TopBottomPanel::top("sync_header")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    cancel |= ui.button("Back").clicked();
                    ui.heading("Sync settings");
                    ui.label("From");
                    ui.strong(&self.source.title);
                });
            });
        let selected = self.targets.iter().filter(|t| t.checked).count();
        egui::TopBottomPanel::bottom("sync_footer")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding = vec2(12., 7.);
                    let label = match selected {
                        0 => "Apply settings".into(),
                        1 => "Apply to 1 version".into(),
                        n => format!("Apply to {n} versions"),
                    };
                    apply = theme::action(
                        ui,
                        &label,
                        selected > 0 && self.groups.contains(&true),
                        true,
                    );
                    ui.label("Saves beside each photo. Earlier adjustments stay in History.");
                });
            });
        if self.targets.is_empty() {
            egui::CentralPanel::default().show(ctx,|ui|{
                ui.centered_and_justified(|ui| {
                    ui.label("No other editable versions here. Check your filters or choose another photo.")
                });
            });
            return (cancel, false);
        }
        let width = (ctx.screen_rect().width() * 0.28).clamp(185., 336.);
        egui::SidePanel::left("sync_targets")
            .exact_width(width)
            .resizable(false)
            .frame(frame)
            .show(ctx, |ui| {
                ui.heading("Destinations");
                ui.label(format!("{} of {} selected", selected, self.targets.len()));
                ui.horizontal_wrapped(|ui| {
                    for (name, which) in [("All visible", 2), ("Picks", 1), ("Clear", 0)] {
                        if ui.button(name).clicked() {
                            for row in &mut self.targets {
                                row.checked =
                                    which == 2 || (which == 1 && photos[row.index]["flag"] == 1);
                            }
                        }
                    }
                });
                ui.weak("Source, rejects and classic edits excluded.");
                ui.separator();
                ui.spacing_mut().item_spacing.y = 4.;
                egui::ScrollArea::vertical().show_rows(ui, 38., self.targets.len(), |ui, range| {
                    for n in range {
                        let target = &mut self.targets[n];
                        let row = &photos[target.index];
                        let path = string(row, "path");
                        ui.push_id(n, |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.horizontal(|ui| {
                                let check = ui
                                    .checkbox(&mut target.checked, "")
                                    .on_hover_text(format!("Include {path}"));
                                if check.changed() {
                                    self.focus = n;
                                }
                                let title = format!("{}  ·  {}", base(path), string(row, "name"));
                                let response = ui
                                    .add_sized(
                                        [ui.available_width(), 38.],
                                        egui::SelectableLabel::new(n == self.focus, title),
                                    )
                                    .on_hover_text(format!(
                                        "{path}  ·  {}\n{}",
                                        string(row, "name"),
                                        conflict::decision_summary(row)
                                    ));
                                if response.clicked() {
                                    self.focus = n;
                                }
                            });
                        });
                    }
                });
            });
        let i = self.targets[self.focus].index;
        let destination = &photos[i];
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let top = ui.next_widget_position().y;
                ui.spacing_mut().item_spacing.y = 6.;
                ui.horizontal_wrapped(|ui| {
                    ui.heading("Adjustments");
                    if ui.button("Edited only").clicked() {
                        self.groups = self.edited;
                    }
                    if ui.button("None").clicked() {
                        self.groups.fill(false);
                    }
                });
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui| {
                    for (index, title) in GROUPS.iter().enumerate() {
                        let text = if self.edited[index] {
                            title.to_string()
                        } else {
                            format!("{title} (reset)")
                        };
                        ui.checkbox(&mut self.groups[index], text);
                    }
                });
                ui.add_space(6.);
                ui.label(concat!(
                    "Checked groups replace all their controls, including defaults. ",
                    "Linear colour includes white balance and roll-off. Film negative copies the base and conversion separately."
                ));
                ui.weak("Each version keeps its masks, repairs, ratings and flags.");
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.targets[self.focus].checked, "Include");
                    ui.strong(string(destination, "path"));
                    ui.label(string(destination, "name"));
                    ui.weak(conflict::decision_summary(destination));
                });
                let next = self.source.apply(&destination["settings"], self.groups);
                let changed = destination["settings"] != next;
                let after = json!({
                    "settings":next,
                    "path":destination["path"],
                    "source":destination["source"]
                });
                let remaining = ui.clip_rect().height() - (ui.next_widget_position().y - top);
                let height = (remaining - 44.).clamp(142., 800.);
                ui.columns(2, |columns| {
                    for (slot, row) in [destination, &after].into_iter().enumerate() {
                        let ui = &mut columns[slot];
                        ui.label(if slot == 0 {
                            "Current"
                        } else if changed {
                            "After sync"
                        } else {
                            "No change"
                        });
                        self.pictures
                            .comparison_preview(ui, root, i * 2 + slot, row, height);
                    }
                });
            });
        });
        (cancel, apply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        Room {
            module: Module::Develop,
            visible: vec![0, 1, 2, 3, 4],
            info: json!({"defaults":{"exposure":0.0,"contrast":1.0,"shadows":0}}),
            photos: vec![
                json!({"path":"A.raw","name":"Original","settings":{"exposure":1.5,"contrast":1}}),
                json!({"path":"B.raw","name":"Original","star":4,"flag":1,"settings":{"shadows":20}}),
                json!({"path":"C.raw","flag":-1,"settings":{}}),
                json!({"path":"D.raw","legacy":true,"settings":{}}),
                json!({"path":"A.raw","name":"Alternate","settings":{}}),
                json!({"path":"Hidden.raw","settings":{}}),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn film_and_balance_transfer_independently() {
        let base = json!({"base":[0.8,0.5,0.2],"gamma":0.72,"range":5.5});
        let film = SourceEdit::capture(
            0,
            &json!({"settings":{"linear":{"negative":base}}}),
            &json!({}),
        );
        let plain = SourceEdit::capture(0, &json!({"settings":{"linear":{"tint":-5}}}), &json!({}));
        let combined = json!({"linear":{"tint":-5,"negative":base}});
        let mut chosen = [false; GROUPS.len()];
        chosen[FILM] = true;
        assert_eq!(film.edited(), chosen);
        assert_eq!(film.apply(&json!({"linear":{"tint":-5}}), chosen), combined);
        assert_eq!(
            film.apply(&json!({}), chosen),
            json!({"linear":{"negative":base}})
        );
        assert_eq!(
            plain.apply(&combined, chosen),
            json!({"linear":{"tint":-5}})
        );
        assert_eq!(
            plain.apply(&json!({"linear":{"negative":base}}), plain.edited()),
            combined
        );
        assert_eq!(
            film.apply(&json!({"linear":{"warmth":12}}), plain.edited()),
            json!({"linear":{}})
        );
    }

    #[test]
    fn distortion_sync_never_reframes_or_replaces_local_tools() {
        let source = SourceEdit::capture(
            0,
            &json!({"settings":{"distortion":32,"rotation":[1,0],"crop":[0.,0.,0.5,1.]}}),
            &json!({}),
        );
        let target =
            json!({"rotation":[3,200,true],"crop":[0.1,0.1,0.9,0.9],"spots":[{"radius":0.05}]});
        let mut expected = target.clone();
        expected["distortion"] = json!(32);
        let groups = source.edited();
        assert_eq!(groups.iter().filter(|&&on| on).count(), 1);
        assert_eq!(source.apply(&target, groups), expected);
        let reset = SourceEdit::capture(0, &json!({"settings":{}}), &json!({}));
        assert_eq!(reset.apply(&expected, groups), target);
    }

    #[test]
    fn switches_follow_their_group_and_legacy_sources_reenable_controls() {
        let mut defaults = json!({});
        for panel in kehpt_render::panels::ALL {
            defaults[panel.key] = json!(true);
        }
        for (key, sample) in [
            ("enable_sharpen", "sharpen"),
            ("enable_noise", "noise_luma"),
            ("enable_calibration", "calibration_tint"),
            ("enable_mixer", "hue_blue"),
            ("enable_grading", "grade_balance"),
            ("enable_bw", "bw_red"),
            ("enable_regions", "lights"),
            ("enable_curves", "point_curves"),
            ("enable_presence", "texture"),
            ("enable_vignette", "midpoint"),
            ("enable_grain", "grain_size"),
        ] {
            let source = SourceEdit::capture(0, &json!({"settings":{(key):false}}), &defaults);
            let mut groups = [false; GROUPS.len()];
            groups[group(sample).unwrap()] = true;
            assert_eq!(source.edited(), groups);
            let next = source.apply(&json!({"exposure":1}), groups);
            assert_eq!(next, json!({"exposure":1,(key):false}));
            let legacy = SourceEdit::capture(0, &json!({"settings":{}}), &defaults);
            assert_eq!(legacy.apply(&next, groups), json!({"exposure":1}));
        }
    }

    #[test]
    fn mixer_sync_preserves_each_photos_point_colour_samples() {
        let mask = |rgb: [u8; 3]| {
            json!({"shape":"colour","feather":55,"invert":false,"exposure":0.,"saturation":0,
                "point_colour":{"version":1,"samples":[rgb],"exclude":[],"hue":30,
                "saturation":40,"luminance":30,"feather":50,"shift":[0,0,-45]}})
        };
        let source = SourceEdit::capture(
            0,
            &json!({"settings":{"gradients":[mask([24, 65, 131])],
                "enable_mixer":false,"luminance_blue":-37,"hue_red":4}}),
            &json!({"enable_mixer":true}),
        );
        let target =
            json!({"gradients":[mask([89, 115, 211])],"vibrance":21,"bw_blue":9,"hue_blue":11});
        let mut groups = [false; GROUPS.len()];
        groups[group("hue_blue").unwrap()] = true;
        assert_eq!(source.edited(), groups);
        assert_eq!(
            source.apply(&target, groups),
            json!({"gradients":target["gradients"],"vibrance":21,"bw_blue":9,
                "enable_mixer":false,"luminance_blue":-37,"hue_red":4})
        );
    }

    #[test]
    fn sync_primaries_without_changing_the_mixer() {
        let source = SourceEdit::capture(
            0,
            &json!({"settings":{"calibration_red_hue":27,"calibration_blue_sat":32,
            "enable_calibration":false,"calibration_unknown":23,"hue_red":-40}}),
            &json!({}),
        );
        let mut groups = [false; GROUPS.len()];
        groups[group("calibration_tint").unwrap()] = true;
        assert_eq!(
            source.apply(&json!({"hue_red":20,"calibration_green_sat":14}), groups),
            json!({"hue_red":20,"calibration_red_hue":27,"calibration_blue_sat":32,"enable_calibration":false})
        );
    }

    #[test]
    fn transfer_whole_groups_without_copying_local_treatments() {
        let source = SourceEdit::capture(
            0,
            &json!({"settings":{
                "noise_color":80,"noise_luma":52,"noise_luma_detail":36,"noise_unknown":16,"distortion":38,
                "gradients":[{"mask":"a"}],"spots":[1],"soften":0.8,"custom":"future","sharpen":82,"sharpen_radius":1.4,
                "exposure":1.2,"look":"mono","shadows":15,"whites":32,"blacks":-21,"darks":-17,"curve_shadows":20,"shadow_split":12,"linear":{"warmth":30,"negative":{"base":[0.8,0.5,0.2]}},
                "grade_global_hue":24,"grade_global_sat":15,"grade_balance":-40,"grade_unknown":20,"calibration_tint":12,"texture":32,"dehaze":27,"hue_red":4,"bw_red":-27,"saturation":0.9,"point_curves":{"red":[]},"grain":2,"vignette":-15
            }}),
            &json!({}),
        );
        let mut groups = source.edited();
        assert!(groups.iter().all(|&g| g));
        let mut mix_only = [false; GROUPS.len()];
        mix_only[10] = true;
        assert_eq!(
            source.apply(&json!({"look":"warm","bw_blue":15,"hue_red":7}), mix_only),
            json!({"look":"warm","bw_red":-27,"hue_red":7})
        );
        let mut presence_only = [false; GROUPS.len()];
        presence_only[11] = true;
        assert_eq!(
            source.apply(
                &json!({"texture":-40,"clarity":8,"dehaze":-52,"contrast":1.5,"grain":9}),
                presence_only
            ),
            json!({"texture":32,"dehaze":27,"contrast":1.5,"grain":9})
        );
        let mut sharpen_only = [false; GROUPS.len()];
        sharpen_only[13] = true;
        assert_eq!(
            source.apply(
                &json!({"sharpen_detail":41,"sharpen_masking":70,"texture":18,"clarity":-5}),
                sharpen_only
            ),
            json!({"sharpen":82,"sharpen_radius":1.4,"texture":18,"clarity":-5})
        );
        let mut noise_only = [false; GROUPS.len()];
        noise_only[14] = true;
        assert_eq!(
            source.apply(
                &json!({"noise_color_detail":20,"noise_luma_contrast":90,"sharpen":92}),
                noise_only
            ),
            json!({"noise_color":80,"noise_luma":52,"noise_luma_detail":36,"sharpen":92})
        );
        let mut grade_only = [false; GROUPS.len()];
        grade_only[12] = true;
        assert_eq!(
            source.apply(
                &json!({"grade_shadow_sat":50,"grade_blending":35,"contrast":0.9,"bw_red":41}),
                grade_only
            ),
            json!({"grade_global_hue":24,"grade_global_sat":15,"grade_balance":-40,"contrast":0.9,"bw_red":41})
        );
        groups[6] = false;
        groups[9] = false;
        let basic = source.apply(&json!({"curve_highlights":10}), groups);
        assert_eq!(basic["shadows"], 15);
        assert_eq!(basic["curve_highlights"], 10);
        assert!(basic.get("curve_shadows").is_none());
        groups[9] = true;
        let dest = json!({"gradients":[{"mask":"b"}],"spots":[2],"soften":0.2,
            "contrast":1.2,"hue_green":3,"point_curves":{"blue":[]},"grain_size":20});
        let next = source.apply(&dest, groups);
        assert_eq!(
            next,
            json!({"gradients":[{"mask":"b"}],"spots":[2],"soften":0.2,
            "noise_color":80,"noise_luma":52,"noise_luma_detail":36,"distortion":38,
            "sharpen":82,"sharpen_radius":1.4,"point_curves":{"blue":[]},"exposure":1.2,"look":"mono","shadows":15,"whites":32,"blacks":-21,"darks":-17,"curve_shadows":20,"shadow_split":12,
            "linear":{"warmth":30,"negative":{"base":[0.8,0.5,0.2]}},"calibration_tint":12,"grade_global_hue":24,"grade_global_sat":15,"grade_balance":-40,"texture":32,"dehaze":27,"hue_red":4,"bw_red":-27,"saturation":0.9,"grain":2,"vignette":-15})
        );
        let reset = SourceEdit::capture(0, &json!({"settings":{}}), &json!({}));
        assert_eq!(
            reset.apply(&next, groups),
            json!({"gradients":[{"mask":"b"}],
            "spots":[2],"soften":0.2,"point_curves":{"blue":[]}})
        );
    }

    #[test]
    fn paste_holds_a_snapshot_and_only_preselects_the_active_eligible_version() {
        let mut r = room();
        r.copy_settings();
        r.photos[0]["settings"]["exposure"] = json!(-1.);
        r.select(1);
        r.review_settings(true);
        let review = r.sync.review.take().unwrap();
        assert_eq!(review.source.values["exposure"], 1.5);
        assert_eq!(
            review
                .targets
                .iter()
                .map(|v| (v.index, v.checked))
                .collect::<Vec<_>>(),
            [(1, true), (4, false)]
        );
        assert_eq!(review.groups.iter().filter(|&&g| g).count(), 1);
        assert_eq!(review.into_batch().queue, [1]);
        r.select(2);
        r.review_settings(true);
        assert!(r.sync.review.take().unwrap().into_batch().queue.is_empty());
        r.pending.push_back(2);
        r.review_settings(false);
        assert!(!r.sync.open());
    }

    fn batch() -> Room {
        let mut r = room();
        r.review_settings(false);
        let mut review = r.sync.review.take().unwrap();
        for target in &mut review.targets {
            assert!(!target.checked);
            target.checked = true;
        }
        r.sync.batch = Some(review.into_batch());
        r
    }

    #[test]
    fn stop_keeps_one_undoable_save_and_leaves_the_rest_untouched() {
        let ctx = Context::default();
        let mut r = batch();
        let initial = r.photos.clone();
        r.advance_sync(&ctx);
        assert_eq!(r.pending, [1]);
        assert_eq!(r.active, 0);
        assert!(!r.ready());
        assert_eq!(
            r.photos[1]["settings"],
            json!({"exposure":1.5,"shadows":20})
        );
        assert_eq!(r.photos[1]["star"], 4);
        assert_eq!(r.photos[1]["flag"], 1);
        r.pending.pop_front();
        r.sync.batch.as_mut().unwrap().stop = true;
        r.advance_sync(&ctx);
        assert!(r.ready());
        assert!(r.message.contains("1 saved"));
        r.select(1);
        r.undo(false);
        assert_eq!(r.photos, initial);
    }

    #[test]
    fn conflict_hands_only_the_current_version_to_recovery() {
        let ctx = Context::default();
        let mut r = batch();
        r.advance_sync(&ctx);
        r.pending.pop_front();
        r.review_save(1, json!({"conflict":"revision","disk":r.photos[1]}));
        r.advance_sync(&ctx);
        assert!(r.conflict.is_some() && !r.sync.open() && !r.ready());
        assert_eq!(r.active, 1);
        assert_eq!(r.pending, [1]);
        assert_eq!(r.photos[4]["settings"], json!({}));
        assert!(r.message.contains("1 left untouched"));
    }

    #[test]
    fn unchanged_versions_do_not_enter_the_save_queue() {
        let ctx = Context::default();
        let mut r = batch();
        r.photos[1]["settings"]["exposure"] = json!(1.5);
        // The source also has an explicit neutral contrast. It must not create a change.
        r.sync.batch.as_mut().unwrap().groups[2] = true;
        r.photos[1]["settings"]["shadows"] = json!(0.0);
        r.advance_sync(&ctx);
        assert_eq!(r.pending.pop_front(), Some(4));
        r.advance_sync(&ctx);
        assert!(r.ready());
        assert!(r.message.contains("1 saved  ·  1 unchanged"));
        assert_eq!(r.changes.len(), 1);
    }

    #[test]
    fn keyboard_review_and_cancel_are_read_only_in_both_themes() {
        for (size, light) in [(vec2(640., 480.), true), (vec2(1260., 800.), false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            let mut r = room();
            let initial = r.photos.clone();
            let frame = |r: &mut Room, key, modifiers| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        events: vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        }],
                        ..Default::default()
                    },
                    |ctx| {
                        if r.sync.open() {
                            r.show(ctx, false);
                        } else {
                            r.shortcuts(ctx);
                        }
                    },
                )
            };
            frame(&mut r, Key::C, egui::Modifiers::SHIFT);
            r.select(1);
            frame(&mut r, Key::V, egui::Modifiers::SHIFT);
            assert!(r.sync.open());
            assert!(!frame(&mut r, Key::P, egui::Modifiers::NONE)
                .shapes
                .is_empty());
            frame(&mut r, Key::Escape, egui::Modifiers::NONE);
            assert!(!r.sync.open());
            assert_eq!(r.photos, initial);
            assert!(r.pending.is_empty());
        }
    }
}
