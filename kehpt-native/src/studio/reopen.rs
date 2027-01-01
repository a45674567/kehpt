//! Reopen a saved merge in two read-only steps. Only selected paths from the
//! native picker may enter Studio. The engine returns a permutation of them.
use super::*;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize, PartialEq)]
struct Saved {
    mode: String,
    source_sha256: Vec<String>,
    ev: Vec<f32>,
    detail: f32,
    exposure: f32,
    assume_aligned: bool,
    float: bool,
    width: u32,
    height: u32,
    gpu: bool,
    registration: Vec<serde_json::Value>,
    #[serde(default)]
    input_order: Vec<usize>,
}

impl Saved {
    fn mode(&self) -> Result<usize, String> {
        MODES
            .iter()
            .position(|m| m.0 == self.mode)
            .filter(|i| *i >= 4)
            .ok_or_else(|| "Unsupported merge type".to_string())
    }
    fn describe(&self, ui: &mut Ui) {
        let count = self.source_sha256.len();
        let Ok(index) = self.mode() else { return };
        let title = MODES[index].1;
        ui.strong(format!("{title}  ·  {count} frames"));
        note(
            ui,
            format!(
                "{} × {}  ·  {}",
                self.width,
                self.height,
                if self.float {
                    "32-bit linear"
                } else {
                    "16-bit sRGB"
                }
            ),
        );
        note(
            ui,
            format!(
                "Exposure {:+.2} EV  ·  Detail {:.2}",
                self.exposure, self.detail
            ),
        );
        if self.assume_aligned {
            note(ui, "Fixed tripod · Alignment skipped");
        }
        if !self.ev.is_empty() {
            note(ui, format!("Stops in order  {}", stops(&self.ev)));
        }
        if self.gpu {
            note(
                ui,
                "Previously finished on the GPU. Check your local GPU setting before saving.",
            );
        }
        let flagged = self
            .registration
            .iter()
            .filter(|row| row["warning"].is_string())
            .count();
        if flagged > 0 {
            note(
                ui,
                format!("Frames to check for movement or poor alignment · {flagged}"),
            );
        }
    }
}

fn stops(ev: &[f32]) -> String {
    ev.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Default)]
pub(super) struct Review {
    tiff: PathBuf,
    pending: Option<Render>,
    saved: Option<Saved>,
    selected: Vec<String>,
    ordered: Vec<String>,
    error: String,
}

impl Review {
    fn start(&mut self, files: Vec<PathBuf>) -> io::Result<()> {
        self.ordered.clear();
        self.error.clear();
        self.selected = files
            .into_iter()
            .map(|p| {
                p.into_os_string()
                    .into_string()
                    .map_err(|_| io::Error::other("Choose a photo with a Unicode filename"))
            })
            .collect::<io::Result<Vec<_>>>()?;
        let dir = tempfile::tempdir()?;
        let child = crate::engine()?
            .args(["merge-recipe", "--"])
            .arg(&self.tiff)
            .args(&self.selected)
            .stdout(fs::File::create(dir.path().join("result"))?)
            .stderr(fs::File::create(dir.path().join("error"))?)
            .spawn()?;
        self.pending = Some(Render {
            child,
            dir,
            before: false,
        });
        Ok(())
    }

    fn poll(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let Some(mut job) = self.pending.take() else {
            return Ok(());
        };
        let Some(status) = job.child.try_wait().map_err(|e| e.to_string())? else {
            self.pending = Some(job);
            ctx.request_repaint_after(Duration::from_millis(100));
            return Ok(());
        };
        ctx.request_repaint();
        if !status.success() {
            let message = fs::read_to_string(job.dir.path().join("error")).unwrap_or_default();
            return Err(if message.trim().is_empty() {
                "Could not read this merge".into()
            } else {
                message
                    .trim()
                    .trim_start_matches("Error: ")
                    .chars()
                    .take(400)
                    .collect()
            });
        }
        let file = fs::File::open(job.dir.path().join("result")).map_err(|e| e.to_string())?;
        let result = serde_json::from_reader(file).map_err(|_| "Incomplete merge information")?;
        self.accept(result)
    }

    fn accept(&mut self, mut next: Saved) -> Result<(), String> {
        next.mode()?;
        let order = std::mem::take(&mut next.input_order);
        let n = next.source_sha256.len();
        if !(2..=32).contains(&n) {
            return Err("Invalid frame count".into());
        }
        let Some(saved) = &self.saved else {
            self.saved = Some(next);
            return Ok(());
        };
        self.ordered.clear();
        if saved != &next {
            return Err("The TIFF has changed. Reopen it before matching the originals.".into());
        }
        let mut sorted = order.clone();
        sorted.sort_unstable();
        if self.selected.len() != n || !sorted.into_iter().eq(1..=n) {
            return Err("The original frames could not be matched".into());
        }
        self.ordered = order
            .into_iter()
            .map(|i| self.selected[i - 1].clone())
            .collect();
        Ok(())
    }

    pub(super) fn stage(&self, ui: &mut Ui) {
        let Some(saved) = &self.saved else {
            ui.vertical_centered(|ui| {
                ui.add_space(56.);
                ui.heading("Reopen a saved merge");
                note(
                    ui,
                    "Check the saved TIFF and match its originals to start a fresh preview.",
                );
            });
            return;
        };
        ui.heading("Source frames");
        if self.ordered.is_empty() {
            note(ui,"The TIFF keeps a checksum for each original. Select the photos to see their names.");
        } else {
            note(ui, "Matched by content in the saved sequence.");
        }
        ui.add_space(8.);
        egui::ScrollArea::vertical()
            .id_salt("merge-report")
            .max_height(520.)
            .show(ui, |ui| {
                for (i, hash) in saved.source_sha256.iter().enumerate() {
                    let frame = i + 1;
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(format!("{frame:02}"));
                        if let Some(path) = self.ordered.get(i) {
                            ui.strong(theme::short(theme::basename(path), 30))
                                .on_hover_text(path);
                        } else {
                            ui.monospace(hash.chars().take(12).collect::<String>())
                                .on_hover_text(hash);
                        }
                        if let Some(ev) = saved.ev.get(i) {
                            ui.label(format!("{ev:+.2} EV"));
                        }
                    });
                    let check = saved.registration.iter().find(|v| v["frame"] == frame);
                    if let Some(c) = check {
                        if let (Some(x), Some(y), Some(gain)) = (
                            c["output_origin"][0].as_i64(),
                            c["output_origin"][1].as_i64(),
                            c["gain"].as_f64(),
                        ) {
                            note(ui, format!("Position {x}, {y} px  ·  Gain {gain:.3}×"));
                        } else if let Some(scale) = c["breathing"]["delta"].as_f64() {
                            note(ui, format!("Focus breathing  {:+.2}%", 100. * scale));
                        } else if !saved.assume_aligned {
                            if let (Some(dx), Some(dy)) =
                                (c["offset"][0].as_i64(), c["offset"][1].as_i64())
                            {
                                note(ui, format!("Sample offset {dx:+}, {dy:+} px"));
                            }
                        }
                        if c["warning"].is_string() {
                            ui.label("Check alignment and movement");
                        }
                    } else if !saved.registration.is_empty() {
                        note(ui, "Reference frame");
                    }
                }
            });
    }
    fn controls(&mut self, ui: &mut Ui) -> bool {
        if let Err(e) = self.poll(ui.ctx()) {
            self.error = e;
        }
        label(ui, "Reopen merge");
        let name = self.tiff.file_name().unwrap_or_default().to_string_lossy();
        ui.label(theme::short(&name, 32))
            .on_hover_text(self.tiff.display().to_string());
        if let Some(saved) = &self.saved {
            saved.describe(ui);
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        if self.pending.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(if self.saved.is_some() {
                    "Checking originals…"
                } else {
                    "Reading settings…"
                });
            });
        } else if let Some(saved) = &self.saved {
            if self.ordered.is_empty() {
                note(
                    ui,
                    "Choose the unchanged originals in any order. Renamed photos are fine.",
                );
                if action(ui, "Choose originals…", true, true) {
                    let mut dialog = rfd::FileDialog::new().set_title("Choose all original frames");
                    if let Some(parent) = self.tiff.parent() {
                        dialog = dialog.set_directory(parent);
                    }
                    if let Some(files) = dialog.pick_files() {
                        if files.len() != saved.source_sha256.len() {
                            self.error = format!(
                                "Select all {} original photos.",
                                saved.source_sha256.len()
                            );
                        } else if let Err(e) = self.start(files) {
                            self.error = e.to_string();
                        }
                        ui.ctx().request_repaint();
                    }
                }
            } else {
                ui.strong(format!("All {} frames matched", self.ordered.len()));
                note(ui, "Loading replaces the current Studio selection. Kehpt recalculates alignment and saves only to a new TIFF.");
                return action(ui, "Load matched frames", true, true);
            }
        }
        false
    }
}

impl Studio {
    fn load_merge(&mut self, review: Review) {
        let Some(saved) = review.saved else { return };
        if review.ordered.is_empty() {
            return;
        }
        let Ok(mode) = saved.mode() else { return };
        *self = Self {
            open: true,
            inputs: review.ordered,
            mode,
            ev: stops(&saved.ev),
            exposure: saved.exposure,
            detail: saved.detail,
            float: saved.float,
            tripod: saved.assume_aligned,
            gpu: self.gpu,
            expected: saved.source_sha256,
            ..Default::default()
        };
        self.refresh(true);
    }

    pub(super) fn reopen_controls(&mut self, ui: &mut Ui) -> bool {
        if let Some(mut review) = self.review.take() {
            if review.controls(ui) {
                self.load_merge(review);
            } else if !ui.button("Cancel").clicked() {
                self.review = Some(review);
            }
            return true;
        }
        if ui
            .button("Reopen merge…")
            .on_hover_text("Restore a Studio TIFF and match its original photos")
            .clicked()
        {
            if let Some(tiff) = rfd::FileDialog::new()
                .add_filter("Studio TIFF", &["tif", "tiff"])
                .pick_file()
            {
                let mut review = Review {
                    tiff,
                    ..Default::default()
                };
                if let Err(e) = review.start(vec![]) {
                    review.error = e.to_string();
                }
                self.review = Some(review);
                ui.ctx().request_repaint();
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(order: Vec<usize>) -> Saved {
        serde_json::from_value(json!({
            "mode":"hdr", "width":900, "height":600, "source_sha256":["a".repeat(64),"b".repeat(64)],
            "gpu":true,"float":true,"assume_aligned":true,"exposure":5.237,"detail":0.327,"ev":[-2,0],
            "registration":[{"frame":1,"reference_frame":2,"offset":[0,0],"warning":"Check for local motion"}],
            "input_order":order
        })).unwrap()
    }

    #[test]
    fn changed_or_invalid_matches_leave_the_active_selection_alone() {
        let mut studio = Studio::default();
        studio.choose(vec!["existing.jpg".into()]);
        let mut review = Review {
            selected: vec!["one.jpg".into(), "two.jpg".into()],
            ..Default::default()
        };
        review.accept(report(vec![])).unwrap();
        for bad in [vec![1, 1], vec![1], vec![0, 2], vec![2, 3]] {
            assert!(review.accept(report(bad)).is_err());
            assert!(review.ordered.is_empty());
        }
        let mut changed = report(vec![1, 2]);
        changed.exposure = 2.;
        assert!(review.accept(changed).is_err());
        studio.load_merge(review);
        assert_eq!(studio.inputs, ["existing.jpg"]);
    }

    #[test]
    fn matched_merges_restore_order_and_settings_and_guard_the_final_export() {
        for (width, mode) in [(300., egui::Theme::Light), (504., egui::Theme::Dark)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            ctx.set_theme(mode);
            theme::appearance(&ctx, width < 400.);
            let mut review = Review {
                tiff: "output.tif".into(),
                selected: vec!["bright.jpg".into(), "dark.jpg".into()],
                ..Default::default()
            };
            review.accept(report(vec![])).unwrap();
            for matched in [false, true] {
                if matched {
                    review.accept(report(vec![2, 1])).unwrap();
                }
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 840.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            review.stage(ui);
                            assert!(!review.controls(ui));
                            assert!(ui.min_rect().width() <= available + 1.);
                        });
                    },
                );
            }
            let mut studio = Studio::default();
            studio.load_merge(review);
            assert_eq!(studio.inputs, ["dark.jpg", "bright.jpg"]);
            assert!(studio.due.is_some());
            // Showing the finish sliders must not round values between steps.
            studio.due = None;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(studio.controls(ui, "", &mut Tools::default()).is_none());
                });
            });
            let args = studio.args("new.tif".into(), false, false);
            assert_eq!(args[1], "hdr");
            for arg in [
                "--ev=-2,0",
                "--exposure=5.237",
                "--detail=0.327",
                "--assume-aligned",
                "--float",
            ] {
                assert!(args.iter().any(|a| a == arg));
            }
            assert!(!args.contains(&"--gpu".to_owned()));
            assert!(args.contains(&format!(
                "--expect-sources={},{}",
                "a".repeat(64),
                "b".repeat(64)
            )));
            assert!(!studio
                .args("preview.png".into(), true, false)
                .iter()
                .any(|a| a.starts_with("--expect-sources")));
            studio.choose(vec!["replacement.jpg".into()]);
            assert!(studio.expected.is_empty());
        }
    }
}
