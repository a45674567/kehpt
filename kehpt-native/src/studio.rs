//! Private, replaceable preview jobs. Final renders use the normal job monitor.
mod alignment;
mod reopen;
use super::{
    action, choice, egui, label, note,
    search::Tools,
    theme::{self, bold},
    Ui,
};
use std::{
    fs, io,
    path::Path,
    process::{Child, Stdio},
    time::{Duration, Instant},
};

const MODES: [(&str, &str); 8] = [
    ("develop", "Develop"),
    ("denoise", "Denoise"),
    ("enhance", "Enhance"),
    ("upscale", "2× size"),
    ("fusion", "Fusion"),
    ("hdr", "HDR"),
    ("focus", "Focus stack"),
    ("panorama", "Panorama"),
];

struct Render {
    child: Child,
    dir: tempfile::TempDir,
    before: bool,
}
impl Drop for Render {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Keep the fit result and its selected pair together during a detail check.
// Any edit or input change invalidates both via refresh().
struct Fit {
    original: Option<egui::TextureHandle>,
    merged: egui::TextureHandle,
    alignment: Option<alignment::Review>,
}

#[derive(Default)]
pub struct Studio {
    pub open: bool,
    inputs: Vec<String>,
    review: Option<reopen::Review>,
    alignment: Option<alignment::Review>,
    fit: Option<Fit>,
    expected: Vec<String>,
    mode: usize,
    ev: String,
    exposure: f32,
    detail: f32,
    point: Option<[f32; 2]>,
    large_patch: bool,
    picking: bool,
    neutral: Option<[f32; 2]>,
    strength: Option<u8>,
    zoom: bool,
    gpu: bool,
    float: bool,
    tripod: bool,
    before: Option<egui::TextureHandle>,
    after: Option<egui::TextureHandle>,
    due: Option<Instant>,
    pending: Option<Render>,
    error: String,
}

impl Studio {
    pub fn choose(&mut self, files: Vec<String>) {
        if files.is_empty() {
            return;
        }
        if files.len() > 1 && !self.many() {
            self.mode = 4;
        }
        self.review = None;
        self.expected.clear();
        self.inputs = files;
        self.tripod = false;
        self.neutral = None;
        self.picking = false;
        self.point = None;
        self.ev.clear();
        self.refresh(true);
    }
    pub fn pause(&mut self) {
        self.review = None;
        self.pending = None;
        self.due = None;
    }
    fn many(&self) -> bool {
        self.mode >= 4
    }
    fn ai(&self) -> bool {
        matches!(self.mode, 1..=3)
    }
    fn ready(&self) -> bool {
        if self.many() {
            (2..=32).contains(&self.inputs.len())
        } else {
            self.inputs.len() == 1
        }
    }
    fn refresh(&mut self, source: bool) {
        self.pending = None;
        self.after = None;
        self.alignment = None;
        self.fit = None;
        if source {
            self.before = None;
        }
        self.error.clear();
        self.due = self
            .ready()
            .then(|| Instant::now() + Duration::from_millis(300));
    }
    fn args(&self, output: String, preview: bool, before: bool) -> Vec<String> {
        let mode = if before {
            "develop"
        } else {
            MODES[self.mode].0
        };
        let mut args = vec!["studio".to_owned(), mode.into(), "--output".into(), output];
        if !before {
            args.extend([
                format!("--exposure={}", self.exposure),
                format!("--detail={}", self.detail),
            ]);
            if !self.many() {
                if let Some([x, y]) = self.neutral {
                    args.push(format!("--neutral={x},{y}"));
                }
            }
            if self.ai() {
                args.push(format!(
                    "--strength={}",
                    f32::from(self.strength.unwrap_or(100)) / 100.
                ));
            }
            if self.tripod && matches!(mode, "hdr" | "fusion" | "focus") {
                args.push("--assume-aligned".into());
            }
            if !preview && !self.expected.is_empty() {
                args.push(format!("--expect-sources={}", self.expected.join(",")));
            }
            if self.gpu {
                args.push("--gpu".into());
            }
            if self.float {
                args.push("--float".into());
            }
            if matches!(mode, "hdr" | "fusion") && !self.ev.trim().is_empty() {
                args.push(format!("--ev={}", self.ev.replace(' ', "")));
            }
        }
        if preview {
            args.push("--preview".into());
            if let Some([x, y]) = self.point {
                args.push(format!("--patch={x},{y}"));
                if self.large_patch {
                    args.push("--patch-size=384".into());
                }
            }
        }
        args.push("--".into());
        args.extend(
            self.inputs
                .iter()
                .take(if before { 1 } else { 32 })
                .cloned(),
        );
        args
    }
    fn needs_original(&self) -> bool {
        // Frame 1 has no corresponding crop in an arbitrary panorama. Never
        // compare a merge detail to a different part of an unaligned source.
        self.before.is_none() && !(self.many() && self.point.is_some())
    }
    fn start(&self, tools: &Tools, before: bool) -> io::Result<Render> {
        let dir = tempfile::tempdir()?;
        let args = self.args(
            dir.path().join("proof.png").display().to_string(),
            true,
            before,
        );
        let child = tools
            .command(&args)?
            .args(args)
            .stdout(if self.many() && !before && self.point.is_none() {
                Stdio::from(fs::File::create(dir.path().join("report.json"))?)
            } else {
                Stdio::null()
            })
            .stderr(fs::File::create(dir.path().join("error"))?)
            .spawn()?;
        Ok(Render { dir, child, before })
    }
    fn update(&mut self, ctx: &egui::Context, tools: &Tools) -> Result<(), String> {
        if let Some(due) = self.due {
            if due > Instant::now() {
                ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
                return Ok(());
            }
            self.due = None;
            if self.ai() && self.point.is_none() && self.before.is_some() {
                return Ok(());
            }
            self.pending = Some(
                self.start(tools, self.needs_original())
                    .map_err(|e| e.to_string())?,
            );
        }
        let Some(mut task) = self.pending.take() else {
            return Ok(());
        };
        ctx.request_repaint_after(Duration::from_millis(100));
        let Some(status) = task.child.try_wait().map_err(|e| e.to_string())? else {
            self.pending = Some(task);
            return Ok(());
        };
        if !status.success() {
            let detail = fs::read_to_string(task.dir.path().join("error")).unwrap_or_default();
            return Err(if detail.is_empty() {
                format!("Preview stopped ({status})")
            } else {
                detail.chars().take(500).collect()
            });
        }
        let png = image::open(task.dir.path().join("proof.png"))
            .map_err(|e| e.to_string())?
            .into_rgb8();
        let pixels =
            egui::ColorImage::from_rgb([png.width() as usize, png.height() as usize], png.as_raw());
        let texture = ctx.load_texture("Studio", pixels, egui::TextureOptions::LINEAR);
        if task.before {
            self.before = Some(texture);
            if !self.ai() || self.point.is_some() {
                self.pending = Some(self.start(tools, false).map_err(|e| e.to_string())?);
            }
        } else {
            if self.many() && self.point.is_none() {
                self.alignment =
                    fs::read(task.dir.path().join("report.json"))
                        .ok()
                        .and_then(|bytes| {
                            alignment::Review::read(
                                &bytes,
                                texture.size(),
                                MODES[self.mode].0,
                                self.inputs.len(),
                            )
                        });
            }
            self.after = Some(texture);
        }
        Ok(())
    }
    fn inspect(&mut self, at: [f32; 2]) {
        if self.picking {
            self.picking = false;
            self.neutral = Some(at);
            if !self.ai() {
                self.refresh(false);
                return;
            }
        }
        let fit = if self.many() && self.point.is_none() {
            self.after.take().map(|merged| Fit {
                original: self.before.take(),
                merged,
                alignment: self.alignment.take(),
            })
        } else {
            self.fit.take()
        };
        self.point = Some(at);
        self.refresh(true);
        self.fit = fit;
    }

    fn fit_photo(&mut self) {
        self.point = None;
        if let Some(fit) = self.fit.take() {
            self.pending = None;
            self.due = None;
            self.error.clear();
            self.before = fit.original;
            self.after = Some(fit.merged);
            self.alignment = fit.alignment;
        } else {
            self.refresh(true);
        }
    }

    pub fn stage(&mut self, ui: &mut Ui) {
        if let Some(review) = &self.review {
            review.stage(ui);
            return;
        }
        let width = ui.available_width();
        let height = if ui.available_height().is_finite() {
            let footer = match &self.alignment {
                Some(view) if view.visible => {
                    if width < 410. {
                        146.
                    } else {
                        106.
                    }
                }
                Some(_) => 84.,
                None => 54.,
            };
            (ui.available_height() - footer).clamp(180., 910.)
        } else {
            (width * 0.7).min(370.)
        };
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
        let p = ui.painter();
        p.rect_filled(
            rect,
            9.,
            if self.before.is_some() || self.after.is_some() {
                egui::Color32::from_gray(22)
            } else {
                theme::panel(ui)
            },
        );
        let comparing = !self.picking
            && self.before.is_some()
            && self.after.is_some()
            && if self.many() {
                response.dragged()
            } else {
                response.is_pointer_button_down_on()
            };
        let preview = if comparing {
            self.before.as_ref()
        } else {
            self.after.as_ref().or(self.before.as_ref())
        };
        if let Some(texture) = preview {
            let native = texture.size_vec2();
            let scale = (rect.width() / native.x).min(rect.height() / native.y);
            let scale = if self.point.is_some() && !self.zoom {
                let multiplier = if comparing && self.mode == 3 { 2.0 } else { 1. };
                scale.min(multiplier / ui.ctx().pixels_per_point())
            } else {
                scale
            };
            let display = egui::Rect::from_center_size(rect.center(), native * scale);
            p.image(
                texture.id(),
                display,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
            if !comparing {
                if let Some(view) = &self.alignment {
                    view.paint(p, display);
                }
            }
            if comparing || !self.alignment.as_ref().is_some_and(|a| a.visible) {
                let mark = if comparing || self.after.is_none() {
                    if self.many() {
                        "Frame 1"
                    } else {
                        "Original"
                    }
                } else if self.point.is_some() {
                    "Detail"
                } else {
                    "Preview"
                };
                let tag = egui::Rect::from_min_size(
                    rect.left_top() + egui::vec2(12., 12.),
                    egui::vec2(84., 26.),
                );
                p.rect_filled(tag, 5., egui::Color32::from_black_alpha(192));
                p.text(
                    tag.center(),
                    egui::Align2::CENTER_CENTER,
                    mark,
                    bold(11.),
                    egui::Color32::WHITE,
                );
            }
            if response
                .hover_pos()
                .is_some_and(|pos| display.contains(pos))
            {
                if self.picking {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                } else if self.many() && self.point.is_none() && self.after.is_some() && !comparing
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
                }
            }
            if self.point.is_none() && !self.many() && !comparing && self.error.is_empty() {
                if let Some([x, y]) = self.neutral {
                    let target = display.min + display.size() * egui::vec2(x, y) / 100.;
                    p.circle_stroke(target, 7., egui::Stroke::new(3_f32, egui::Color32::BLACK));
                    p.circle_stroke(target, 7., egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
                }
            }
            if (!self.many() || self.after.is_some())
                && self.point.is_none()
                && response.clicked()
                && !response.long_touched()
            {
                if let Some(at) = response
                    .interact_pointer_pos()
                    .filter(|p| display.contains(*p))
                {
                    let v = (at - display.min) / display.size() * 100.;
                    let target = self
                        .alignment
                        .as_ref()
                        .and_then(|view| view.target(display, at))
                        .unwrap_or([v.x, v.y]);
                    self.inspect(target);
                }
            }
        } else {
            let mid = rect.center();
            if self.inputs.is_empty() {
                theme::symbol(p, 1, mid - egui::vec2(0., 36.), theme::sub(ui));
                p.text(
                    mid + egui::vec2(0., 30.),
                    egui::Align2::CENTER_CENTER,
                    "RAW, TIFF or JPEG",
                    bold(12.),
                    theme::sub(ui),
                );
            }
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if self.inputs.is_empty() {
                    "Drop photos here"
                } else if !self.ready() {
                    "Check the frame count"
                } else if self.many() && self.point.is_some() && self.pending.is_some() {
                    "Merging at full resolution…"
                } else if self.pending.is_some() {
                    "Reading originals…"
                } else {
                    "Studio"
                },
                bold(19.),
                theme::sub(ui),
            );
        }
        if let Some(view) = &mut self.alignment {
            if let Some(at) = view.controls(ui) {
                self.inspect(at);
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if self.point.is_some() && choice(ui, "Fill view", self.zoom) {
                self.zoom = !self.zoom;
            }
            if let Some(at) = self.point {
                if choice(ui, "Larger area", self.large_patch) {
                    self.large_patch = !self.large_patch;
                    self.inspect(at);
                }
                if ui.button("Fit photo").clicked() {
                    self.fit_photo();
                }
            }
            if self.pending.is_some() {
                ui.spinner();
                ui.label("Rendering preview…");
            } else if self.picking {
                note(ui, "Click a neutral grey area to set white balance.");
            } else if self.after.is_some() && self.many() {
                if self.point.is_none() {
                    note(
                        ui,
                        "Alignment report unavailable. Click to inspect full resolution.",
                    );
                }
            } else if self.after.is_some() {
                note(ui, "Hold the image to see the original.");
            }
            if !self.picking && !self.many() && self.point.is_none() && self.before.is_some() {
                note(ui, "Click a detail to inspect it at 100%.");
            }
        });
    }
    pub fn controls(&mut self, ui: &mut Ui, shoot: &str, tools: &mut Tools) -> Option<Vec<String>> {
        let mut job = None;
        if ui.button("‹  Back to Review").clicked() {
            self.open = false;
            self.pause();
            return None;
        }
        ui.add_space(8.);
        if self.reopen_controls(ui) {
            return None;
        }
        label(ui, "One photo");
        let old = self.mode;
        for (start, end) in [(0, 4), (4, 8)] {
            if start == 4 {
                label(ui, "Combine frames");
            }
            ui.horizontal_wrapped(|ui| {
                for (idx, (_, title)) in MODES.iter().enumerate().take(end).skip(start) {
                    if choice(ui, title, self.mode == idx) {
                        self.mode = idx;
                    }
                }
            });
        }
        if self.mode != old {
            self.expected.clear();
            self.tripod = false;
            self.picking = false;
            self.point = None;
            self.refresh(true);
        }
        note(ui,match self.mode{
            0=>"Develop a RAW, JPEG or TIFF in linear light.",
            1=>"SwinIR reduces colour noise at the original dimensions.",
            2=>"Real-ESRGAN restores texture at the original dimensions.",
            3=>"Double width and height with Real-ESRGAN. Choose a photo up to 48 MP.",
            4=>"Blend exposures into one balanced photo. Use a steady sequence.",
            5=>"Merge a bracket into a linear master. A 16-bit copy rolls off highlights.",
            6=>"Combine different focus distances. The first frame sets the framing.",
            _=>"Choose a horizontal or vertical sweep in order. Overlap textured areas by at least 20%. Avoid rotation and parallax."
        });
        ui.add_space(6.);
        if action(
            ui,
            if self.many() {
                "Choose sequence…"
            } else {
                "Choose photo…"
            },
            true,
            self.inputs.is_empty(),
        ) {
            let mut dialog = rfd::FileDialog::new();
            if Path::new(shoot).is_dir() {
                dialog = dialog.set_directory(shoot);
            }
            let selection = if self.many() {
                dialog.pick_files()
            } else {
                dialog.pick_file().map(|p| vec![p])
            };
            if let Some(paths) = selection {
                self.choose(paths.iter().map(|p| p.display().to_string()).collect());
            }
        }
        if !self.expected.is_empty() {
            note(ui, "Kehpt checks the matched originals again on export. Changing the sequence starts a new merge.");
        }
        if !self.inputs.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("originals")
                .max_height(102.)
                .show(ui, |ui| {
                    let mut change = None;
                    for (i, path) in self.inputs.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("{:02}", i + 1));
                            ui.label(theme::short(theme::basename(path), 32))
                                .on_hover_text(path);
                            if i > 0 && ui.small_button("Move up").clicked() {
                                change = Some((i, true));
                            }
                            if ui.small_button("Remove").clicked() {
                                change = Some((i, false));
                            }
                        });
                    }
                    if let Some((i, up)) = change {
                        if up {
                            self.inputs.swap(i, i - 1);
                        } else {
                            self.inputs.remove(i);
                        }
                        self.neutral = None;
                        self.point = None;
                        self.picking = false;
                        self.expected.clear();
                        self.ev.clear();
                        self.refresh(true);
                    }
                });
            if !self.ready() {
                note(
                    ui,
                    if self.many() {
                        "Choose 2–32 matching frames."
                    } else {
                        "Choose one frame."
                    },
                );
            }
        }
        if matches!(self.mode, 4..=6)
            && super::theme::check(ui, &mut self.tripod, "Fixed tripod · skip alignment").changed()
        {
            self.refresh(false);
        }
        if matches!(self.mode, 4 | 5) {
            label(ui, "Exposure stops in order");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.ev)
                        .hint_text("Auto   ·   or enter -2, 0, 2")
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                self.refresh(false);
            }
        }
        ui.spacing_mut().slider_width = (ui.available_width() - 175.).clamp(92., 345.);
        if self.ai() {
            if ui
                .add(
                    egui::Slider::new(self.strength.get_or_insert(100), 0..=100)
                        .text("AI strength")
                        .suffix("%"),
                )
                .changed()
            {
                self.refresh(false);
            }
            tools.choose_onnx(ui);
            note(ui,"AI may invent detail. Click a point in the original to test it first. Large photos can take hours on CPU.");
            if ui
                .button("Install both AI models · 60 MB")
                .on_hover_text(
                    "Download SwinIR and Real-ESRGAN from Hugging Face and verify both files.",
                )
                .clicked()
            {
                self.pending = None;
                self.due = None;
                return Some(vec!["setup".into(), "--enhance".into()]);
            }
        }
        ui.add_space(6.);
        if !self.many() && self.ready() {
            label(ui, "White balance");
            if self.picking && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.picking = false;
            }
            ui.horizontal_wrapped(|ui| {
                if choice(ui, "As shot", !self.picking && self.neutral.is_none()) {
                    self.neutral = None;
                    self.picking = false;
                    self.refresh(false);
                }
                let picker_label = if self.picking {
                    "Cancel picker"
                } else if self.neutral.is_some() {
                    "Pick again"
                } else {
                    "Pick grey"
                };
                if choice(ui, picker_label, self.picking) {
                    self.picking = !self.picking;
                    if self.point.take().is_some() {
                        self.refresh(true);
                    }
                }
                if self.picking && ui.button("Use centre").clicked() {
                    self.inspect([50., 50.]);
                }
            });
            if let Some([x, y]) = self
                .neutral
                .filter(|_| !self.picking && self.error.is_empty())
            {
                note(ui, format!("Sampled at {x:.1}% across, {y:.1}% down."));
            }
        }
        label(ui, "Finish");
        let mut changed = ui
            .add(
                egui::Slider::new(&mut self.exposure, -8.0..=8.0)
                    // Reopened CLI settings may fall between slider steps.
                    .clamping(egui::SliderClamping::Edits)
                    .text("Exposure")
                    .suffix(" EV")
                    .step_by(0.05),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut self.detail, 0.0..=1.0)
                    .clamping(egui::SliderClamping::Edits)
                    .text("Detail")
                    .step_by(0.01),
            )
            .changed();
        changed |= crate::theme::check(
            ui,
            &mut self.gpu,
            "GPU finishing  ·  colour, detail and highlights",
        )
        .changed();
        if changed {
            self.refresh(false);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Refresh preview").clicked() {
                self.refresh(true);
            }
            if !self.picking
                && self.point.is_none()
                && self.ready()
                && ui.button("Inspect centre").on_hover_text(if self.many() {
                    "Merge the full sequence and show detail at the centre. This can take as long as export."
                } else { "Check detail at the centre of the photo" }).clicked()
            {
                self.inspect([50., 50.]);
            }
            if self.pending.is_some() && ui.button("Stop preview").clicked() {
                self.pending = None;
                self.due = None;
            }
        });
        if let Err(err) = self.update(ui.ctx(), tools) {
            self.error = err;
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            if choice(ui, "16-bit sRGB", !self.float) {
                self.float = false;
            }
            if choice(ui, "32-bit linear", self.float) {
                self.float = true;
            }
        });
        if self.mode == 5 && self.float {
            note(
                ui,
                "The display preview compresses highlights. The float TIFF preserves them.",
            );
        }
        if action(
            ui,
            "Save new TIFF…",
            self.ready() && !self.picking && (self.many() || self.error.is_empty()),
            true,
        ) {
            let stem = Path::new(&self.inputs[0])
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            if let Some(file) = rfd::FileDialog::new()
                .add_filter("TIFF", &["tif", "tiff"])
                .set_file_name(format!("{stem}-{}.tif", MODES[self.mode].0))
                .save_file()
            {
                self.pending = None;
                self.due = None;
                job = Some(self.args(file.display().to_string(), false, false));
            }
        }
        note(ui, "Originals stay untouched. Choose a new filename.");
        job
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merge_detail_uses_all_frames_and_preserves_fit_until_an_edit() {
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "fit",
            egui::ColorImage::new([2, 2], egui::Color32::BLACK),
            Default::default(),
        );
        let mut s = Studio {
            mode: 7,
            inputs: vec!["a.tif".into(), "b.tif".into()],
            before: Some(texture.clone()),
            after: Some(texture.clone()),
            ..Default::default()
        };
        s.inspect([30., 70.]);
        assert!(!s.needs_original());
        assert!(s.before.is_none() && s.after.is_none());
        let preview = s.args("test.png".into(), true, false);
        assert!(preview.contains(&"--patch=30,70".into()));
        assert_eq!(&preview[preview.len() - 2..], s.inputs.as_slice());
        let export = s.args("result.tif".into(), false, false);
        assert!(!export
            .iter()
            .any(|v| v.starts_with("--patch") || v == "--preview"));
        s.fit_photo();
        assert_eq!(s.after.as_ref().unwrap().id(), texture.id());
        assert!(s.due.is_none() && s.before.is_some());
        s.inspect([50., 50.]);
        s.refresh(false);
        s.fit_photo();
        assert!(s.after.is_none() && s.due.is_some());
    }

    #[test]
    fn grey_point_adjusts_the_full_photo_and_resets_on_replacement() {
        let mut studio = Studio::default();
        studio.choose(vec!["a.tif".into()]);
        studio.picking = true;
        studio.inspect([20., 70.]);
        assert_eq!(studio.neutral, Some([20., 70.]));
        assert!(!studio.picking && studio.point.is_none());
        studio.choose(vec!["b.tif".into()]);
        assert_eq!(studio.neutral, None);
    }
    #[test]
    fn detail_region_is_only_applied_to_preview() {
        let s = Studio {
            mode: 3,
            point: Some([30., 80.]),
            neutral: Some([10., 25.]),
            strength: Some(65),
            large_patch: true,
            inputs: vec!["/photo.jpg".to_string()],
            ..Default::default()
        };
        let preview = s.args("preview.png".into(), true, false);
        assert!(preview.contains(&"--patch=30,80".into()));
        assert!(preview.contains(&"--patch-size=384".into()));
        let original = s.args("preview.png".into(), true, true);
        assert_eq!(original[1], "develop");
        assert!(original.contains(&"--patch-size=384".into()));
        assert!(!original
            .iter()
            .any(|v| v.starts_with("--strength") || v.starts_with("--neutral")));
        let export = s.args("full.tif".into(), false, false);
        assert_eq!(export[1], "upscale");
        for arg in ["--neutral=10,25", "--strength=0.65"] {
            assert!(export.iter().any(|v| v == arg) && preview.iter().any(|v| v == arg));
        }
        assert!(!export
            .iter()
            .any(|p| p.starts_with("--patch") || p == "--preview"));
    }
}
