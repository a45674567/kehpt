//! Shared colour grades and learned style controls.
use super::*;
pub(super) struct Grade {
    path: String,
    strength: u8,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            path: String::new(),
            strength: 100,
        }
    }
}
impl Grade {
    pub(super) fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose 3D LUT…").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("3D colour LUT", &["cube"])
                    .pick_file()
                {
                    self.path = p.display().to_string();
                }
            }
            if self.path.is_empty() {
                ui.weak("Optional · sRGB .cube");
            } else {
                ui.label(
                    Path::new(&self.path)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
                .on_hover_text(&self.path);
                if ui.button("Clear").clicked() {
                    *self = Self::default();
                }
            }
        });
        if !self.path.is_empty() {
            ui.add(
                egui::Slider::new(&mut self.strength, 0..=100)
                    .text("LUT strength")
                    .suffix("%"),
            );
        }
    }
    pub(super) fn args(&self) -> Vec<String> {
        if self.path.is_empty() {
            Vec::new()
        } else {
            vec![
                "--lut".into(),
                self.path.clone(),
                "--lut-strength".into(),
                self.strength.to_string(),
            ]
        }
    }
}

impl Workspace {
    fn pair_list(ui: &mut Ui, pairs: &mut Vec<(String, String)>) {
        for (i, (before, after)) in pairs.iter().enumerate() {
            let name = |s: &str| {
                Path::new(s)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            ui.label(format!("{}   {} → {}", i + 1, name(before), name(after)))
                .on_hover_text(format!("{before}\n{after}"));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(pairs.len() < 64, egui::Button::new("Add pair…"))
                .clicked()
            {
                if let Some(before) = rfd::FileDialog::new()
                    .set_title("Choose original")
                    .pick_file()
                {
                    if let Some(after) = rfd::FileDialog::new()
                        .set_title("Choose finished version")
                        .pick_file()
                    {
                        pairs.push((before.display().to_string(), after.display().to_string()));
                    }
                }
            }
            if !pairs.is_empty() && ui.button("Remove last pair").clicked() {
                pairs.pop();
            }
        });
    }
    pub(super) fn style_controls(&mut self, ui: &mut Ui) {
        ui.collapsing("Learn a style from examples", |ui| {
            ui.label(
                "Choose the original and the finished version of the same photo for each pair.",
            );
            Self::pair_list(ui, &mut self.examples);
            crate::theme::check(
                ui,
                &mut self.adaptive,
                "Adapt to each photo’s tones (at least two pairs)",
            );
            let enabled = self.examples.len() >= if self.adaptive { 2 } else { 1 };
            if ui
                .add_enabled(enabled, egui::Button::new("Save style…"))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Kehpt style", &["json"])
                    .set_file_name("style.json")
                    .save_file()
                {
                    let path = path.display().to_string();
                    let mut args = vec!["learn-style", path.as_str()];
                    if self.adaptive {
                        args.push("--adaptive");
                    }
                    let examples = self.examples.clone();
                    for (before, after) in &examples {
                        args.extend(["--pair", before, after]);
                    }
                    self.launch(&args, false);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose learned style…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Kehpt style", &["json"])
                    .pick_file()
                {
                    self.style = path.display().to_string();
                    self.edits = false;
                }
            }
            if !self.style.is_empty() {
                ui.label(
                    Path::new(&self.style)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                )
                .on_hover_text(&self.style);
                if ui.button("Clear style").clicked() {
                    self.style.clear();
                }
            }
        });
        if !self.style.is_empty() {
            ui.weak(
                "The learned style applies to every eligible frame. Clear it to use saved edits.",
            );
            ui.collapsing("Test this style on other photos", |ui| {
                ui.label("Add pairs you left out of training. Match the crop and dimensions of each original and finished photo.");
                Self::pair_list(ui,&mut self.test_pairs);
                if self.test_pairs.iter().any(|(source,_)|self.examples.iter().any(|(before,_)|before==source)) {
                    ui.weak("A test photo is also in your training list. This can make the score look better.");
                }
                if ui.add_enabled(!self.test_pairs.is_empty(),egui::Button::new("Measure colour error")).clicked(){
                    let path=self.style.clone();
                    let pairs=self.test_pairs.clone();
                    let mut args=vec!["evaluate-style",&path];
                    for (before,after) in &pairs {
                        args.extend(["--pair",before,after]);
                    }
                    self.launch(&args,false);
                }
            });
        }
    }
}
