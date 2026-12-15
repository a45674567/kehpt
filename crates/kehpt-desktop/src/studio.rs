//! Private, replaceable preview jobs. Final renders use the normal job monitor.
use super::{
    action, choice, egui,
    horizon::{self, bold, MINT},
    label, note,
    search::Tools,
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

#[derive(Default)]
pub struct Studio {
    pub open: bool,
    inputs: Vec<String>,
    mode: usize,
    ev: String,
    exposure: f32,
    detail: f32,
    point: Option<[f32; 2]>,
    zoom: bool,
    gpu: bool,
    float: bool,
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
        self.inputs = files;
        self.point = None;
        self.ev.clear();
        self.refresh(true);
    }
    pub fn pause(&mut self) {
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
            if let Some([x, y]) = self.point.filter(|_| !self.many()) {
                args.push(format!("--patch={x},{y}"));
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
            .stdout(Stdio::null())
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
                self.start(tools, self.before.is_none())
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
            self.after = Some(texture);
        }
        Ok(())
    }
    pub fn stage(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let height = if ui.available_height().is_finite() {
            (ui.available_height() - 54.).clamp(180., 910.)
        } else {
            (width * 0.7).min(370.)
        };
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
        let p = ui.painter();
        p.rect_filled(rect, 9., egui::Color32::from_rgb(14, 15, 16));
        let comparing = response.is_pointer_button_down_on() && self.after.is_some();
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
            let mark = if comparing || self.after.is_none() {
                "ORIGINAL"
            } else if self.point.is_some() {
                "DETAIL"
            } else {
                "PREVIEW"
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
                MINT,
            );
            if !self.many()
                && self.point.is_none()
                && response.clicked()
                && !response.long_touched()
            {
                if let Some(at) = response
                    .interact_pointer_pos()
                    .filter(|p| display.contains(*p))
                {
                    let v = (at - display.min) / display.size() * 100.;
                    self.point = Some([v.x, v.y]);
                    self.refresh(true);
                }
            }
        } else {
            let mid = rect.center();
            if self.inputs.is_empty() {
                let pos = mid - egui::vec2(0., 55.);
                for (i, offset) in [(-1., -5.), (1., -5.), (0., 5.)] {
                    let card = egui::Rect::from_center_size(
                        pos + egui::vec2(i * 24., offset),
                        egui::vec2(64., 47.),
                    );
                    p.rect_filled(
                        card,
                        6.,
                        if i == 0. {
                            horizon::LINE
                        } else {
                            horizon::RAISED
                        },
                    );
                    p.rect_stroke(
                        card,
                        6.,
                        egui::Stroke::new(1_f32, horizon::SUB),
                        egui::StrokeKind::Inside,
                    );
                }
                p.circle_filled(pos + egui::vec2(12., 0.), 5., super::ACCENT);
                p.line_segment(
                    [pos + egui::vec2(-23., 14.), pos + egui::vec2(23., 14.)],
                    egui::Stroke::new(1_f32, super::ACCENT),
                );
                p.text(
                    mid + egui::vec2(0., 30.),
                    egui::Align2::CENTER_CENTER,
                    "RAW   /   TIFF   /   JPEG",
                    bold(12.),
                    horizon::SUB,
                );
            }
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if self.inputs.is_empty() {
                    "Drop photos here"
                } else if !self.ready() {
                    "Check the frame count"
                } else if self.pending.is_some() {
                    "Reading originals…"
                } else {
                    "Studio"
                },
                bold(19.),
                horizon::SUB,
            );
        }
        ui.horizontal_wrapped(|ui| {
            if self.point.is_some() && choice(ui, "Fill view", self.zoom) {
                self.zoom = !self.zoom;
            }
            if self.point.is_some() && ui.button("Fit photo").clicked() {
                self.point = None;
                self.refresh(true);
            }
            if self.pending.is_some() {
                ui.spinner();
                ui.label("Rendering preview…");
            } else if self.after.is_some() {
                note(ui, "Hold the image to see the original.");
            }
            if !self.many() && self.point.is_none() && self.before.is_some() {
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
            _=>"Add a level horizontal sequence in order with at least 20% textured overlap. Avoid rotation and parallax."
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
        if !self.inputs.is_empty() {
            egui::ScrollArea::vertical()
                .id_salt("originals")
                .max_height(102.)
                .show(ui, |ui| {
                    let mut change = None;
                    for (i, path) in self.inputs.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(format!("{:02}", i + 1));
                            ui.label(horizon::short(horizon::basename(path), 32))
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
        if self.ai() {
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
        label(ui, "Finish");
        ui.spacing_mut().slider_width = (ui.available_width() - 175.).clamp(92., 345.);
        let mut changed = ui
            .add(
                egui::Slider::new(&mut self.exposure, -4.0..=4.0)
                    .text("Exposure")
                    .suffix(" EV")
                    .step_by(0.05),
            )
            .changed();
        changed |= ui
            .add(
                egui::Slider::new(&mut self.detail, 0.0..=1.0)
                    .text("Detail")
                    .step_by(0.01),
            )
            .changed();
        changed |= ui
            .checkbox(
                &mut self.gpu,
                "GPU finishing  ·  exposure, detail and highlights",
            )
            .changed();
        if changed {
            self.refresh(false);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Refresh preview").clicked() {
                self.refresh(true);
            }
            if self.ai()
                && self.point.is_none()
                && self.ready()
                && ui.button("Inspect centre").clicked()
            {
                self.point = Some([50., 50.]);
                self.refresh(true);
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
        if action(ui, "Save new TIFF…", self.ready(), true) {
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
    fn detail_region_is_only_applied_to_preview() {
        let s = Studio {
            mode: 3,
            point: Some([30., 80.]),
            inputs: vec!["/photo.jpg".to_string()],
            ..Default::default()
        };
        let preview = s.args("preview.png".into(), true, false);
        assert!(preview.contains(&"--patch=30,80".into()));
        assert_eq!(s.args("preview.png".into(), true, true)[1], "develop");
        let export = s.args("full.tif".into(), false, false);
        assert_eq!(export[1], "upscale");
        assert!(!export
            .iter()
            .any(|p| p.starts_with("--patch") || p == "--preview"));
    }
}
