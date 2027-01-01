//! Film controls live alongside single-clip delivery. Never run a project
//! with the external engine unless the operator explicitly selects it.
mod editing;
mod playback;
use super::{action, choice, egui, label, note, search::Tools, theme, Ui};
use kehpt_render::frame_rate::FrameRate;
use serde_json::Value;
use std::path::Path;

const SIZES: [(&str, &str); 4] = [
    ("Landscape", "1920x1080"),
    ("Portrait", "1080x1920"),
    ("Square", "1080x1080"),
    ("720p", "1280x720"),
];
const CODECS: [(&str, &str, &str); 3] = [
    ("H.264", "h264", "mp4"),
    ("HEVC", "hevc", "mp4"),
    ("ProRes", "prores", "mov"),
];

struct Preview {
    texture: egui::TextureHandle,
    title: String,
    samples: Vec<u32>,
    columns: usize,
}

pub struct Film {
    project: String,
    advanced: bool,
    audio: String,
    preview_sound: bool,
    size: usize,
    seconds: u32,
    fps: FrameRate,
    dissolve: u32,
    zoom: u32,
    cover: bool,
    stars: u8,
    codec: usize,
    frame: u32,
    frames: u32,
    spans: Vec<[u32; 3]>,
    revision: String,
    project_rate: Option<FrameRate>,
    draft: Option<editing::Draft>,
    range: Option<(u32, u32)>,
    player: Option<playback::Player>,
    preview: Option<Preview>,
    pending: Option<tempfile::TempDir>,
    warning: String,
}
impl Default for Film {
    fn default() -> Self {
        Self {
            project: String::new(),
            advanced: false,
            audio: String::new(),
            preview_sound: false,
            size: 0,
            seconds: 3,
            fps: FrameRate::CINEMA,
            dissolve: 8,
            zoom: 0,
            cover: false,
            stars: 0,
            codec: 0,
            frame: 0,
            frames: 0,
            spans: Vec::new(),
            revision: String::new(),
            project_rate: None,
            draft: None,
            range: None,
            player: None,
            preview: None,
            pending: None,
            warning: String::new(),
        }
    }
}

fn elapsed(rate: FrameRate, frame: u32) -> String {
    let ms = (rate.deadline(frame).as_nanos() + 500_000) / 1_000_000;
    format!("{:02}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000)
}

pub fn summary(v: &Value) -> Option<String> {
    let verb = v["film"].as_str()?;
    if verb == "sheet" {
        return Some(format!(
            "Contact sheet ready   ·   {} frames sampled",
            v["samples"].as_array()?.len()
        ));
    }
    if verb == "still" {
        return Some(format!("Frame {} ready", v["frame"]));
    }
    let lead = match verb {
        "created" => "Film project saved",
        "revised" => "Film revision saved",
        "rendered" => "Movie saved",
        _ => "Project checked",
    };
    let rate = v["rate"].as_str()?;
    let fps = rate
        .parse::<FrameRate>()
        .map_or_else(|_| rate.to_owned(), FrameRate::label);
    let mut message = format!("{lead}   ·   {} frames at {fps} fps", v["frames"]);
    if let Some(n) = v["clips"].as_u64() {
        message.push_str(&format!("   ·   {n} clips"));
    }
    if let Some(path) = v["output"].as_str().or_else(|| v["project"].as_str()) {
        message.push_str(&format!("\n{path}"));
    }
    Some(message)
}

impl Film {
    fn open(&mut self, path: String) {
        self.player = None;
        self.project = path;
        self.frame = 0;
        self.frames = 0;
        self.spans.clear();
        self.revision.clear();
        self.project_rate = None;
        self.draft = None;
        self.range = None;
        self.audio.clear();
        self.preview_sound = false;
        self.preview = None;
        self.pending = None;
        self.warning.clear();
    }
    pub fn finish(&mut self, ctx: &egui::Context, data: Option<&Value>) {
        self.player = None;
        let Some(data) = data else {
            self.preview = None;
            self.pending = None;
            return;
        };
        if let Some(path) = data["project"].as_str() {
            if data["film"] == "revised" {
                let frame = self.draft.as_ref().map_or(0, editing::Draft::start);
                let preview_sound = self.preview_sound;
                let audio = std::mem::take(&mut self.audio);
                self.open(path.into());
                self.frame = frame;
                self.audio = audio;
                self.preview_sound = preview_sound;
            } else {
                self.open(path.into());
            }
        }
        if data["film"] == "rendered" {
            return;
        }
        let previous_length = self.frames;
        self.frames = data["frames"]
            .as_u64()
            .unwrap_or(0)
            .min(u64::from(u32::MAX)) as u32;
        if previous_length != self.frames
            || matches!(
                data["film"].as_str(),
                Some("checked" | "created" | "revised")
            )
        {
            self.range = None;
            self.spans = serde_json::from_value(data["spans"].clone()).unwrap_or_default();
            self.spans.retain(|&[a, b, _]| a < b && b <= self.frames);
            self.spans.sort_unstable();
            self.revision = data["revision"].as_str().unwrap_or_default().to_owned();
            self.project_rate = data["rate"].as_str().and_then(|v| v.parse().ok());
        }
        self.frame = self.frame.min(self.frames.saturating_sub(1));
        self.preview = None;
        if let Some(job) = self.pending.take() {
            let file = job.path().join("frame.png");
            let preview = (|| {
                let mut reader = image::ImageReader::open(&file).ok()?;
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(7680);
                limits.max_image_height = Some(7680);
                limits.max_alloc = Some(256 << 20);
                reader.limits(limits);
                let im = reader.decode().ok()?.thumbnail(1440, 1080).into_rgb8();
                let image =
                    egui::ColorImage::from_rgb([im.width() as usize, im.height() as usize], &im);
                Some(ctx.load_texture("Film preview", image, Default::default()))
            })();
            self.preview = preview.map(|texture| Preview {
                texture,
                title: if data["film"] == "sheet" {
                    "Contact sheet   ·   Select a frame to preview".into()
                } else {
                    format!("Preview   ·   Frame {}", self.frame)
                },
                samples: serde_json::from_value(data["samples"].clone()).unwrap_or_default(),
                columns: data["cols"].as_u64().unwrap_or(1).clamp(1, 4) as usize,
            });
            if self.preview.is_none() {
                self.warning = "Couldn’t read the preview frame.".into();
            }
        }
    }
    pub fn has_preview(&self) -> bool {
        self.preview.is_some() || self.player.is_some()
    }
    pub fn stage(&mut self, ui: &mut Ui, compact: bool) {
        let Some(preview) = &self.preview else {
            let mut size = ui.available_size();
            if compact {
                size.y = 260.;
            }
            ui.allocate_ui_with_layout(
                size,
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.spinner();
                },
            );
            return;
        };
        label(ui, &preview.title);
        let mut size = ui.available_size();
        if compact {
            size.y = 260.;
        }
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter().rect_filled(rect, 8, theme::panel(ui));
        let texture = &preview.texture;
        let scale = (size.x / texture.size_vec2().x).min(size.y / texture.size_vec2().y);
        let image = egui::Rect::from_center_size(rect.center(), texture.size_vec2() * scale);
        egui::Image::new(texture).paint_at(ui, image);
        if preview.samples.is_empty() {
            return;
        }
        let cols = preview.columns;
        let rows = preview.samples.len().div_ceil(cols);
        let tile = egui::vec2(image.width() / cols as f32, image.height() / rows as f32);
        for (i, &at) in preview.samples.iter().enumerate() {
            let pos =
                image.min + egui::vec2((i % cols) as f32 * tile.x, (i / cols) as f32 * tile.y);
            let bounds = egui::Rect::from_min_size(pos, tile);
            let resp = ui
                .interact(
                    bounds,
                    ui.id().with(("film-frame", at)),
                    egui::Sense::click(),
                )
                .on_hover_text(format!("Frame {at}"));
            if resp.clicked() {
                self.frame = at;
            }
            if self.frame == at || resp.hovered() || resp.has_focus() {
                ui.painter().rect_stroke(
                    bounds,
                    0.,
                    (2., ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    fn preview_job(&mut self, sheet: bool) -> Option<Vec<String>> {
        let job = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(e) => {
                self.warning = e.to_string();
                return None;
            }
        };
        let mut args = self.job(if sheet { "sheet" } else { "still" });
        args.push(job.path().join("frame.png").display().to_string());
        if !sheet {
            args.extend(["--at".into(), self.frame.to_string()]);
        }
        self.pending = Some(job);
        Some(args)
    }

    fn chart(
        ui: &mut Ui,
        spans: &[[u32; 3]],
        frames: u32,
        frame: &mut u32,
        mut selection: Option<&mut usize>,
    ) {
        // Compact real track numbers onto non-overlapping display lanes.
        let mut ends = [0; 4];
        let mut blocks = Vec::with_capacity(spans.len());
        let mut ordered: Vec<_> = spans.iter().copied().enumerate().collect();
        if selection.is_some() {
            ordered.sort_unstable_by_key(|pair| pair.1);
        }
        for (i, [start, end, track]) in ordered {
            if let Some(lane) = ends.iter().position(|&until| until <= start) {
                ends[lane] = end;
                blocks.push((i, lane, start, end, track));
            }
        }
        let rows = ends.iter().filter(|&&t| t > 0).count();
        let (area, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), rows as f32 * 26.),
            egui::Sense::click_and_drag(),
        );
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|_| selection.is_none())
        {
            let at = (pos.x - area.left()) / area.width().max(1.) * frames as f32;
            *frame = (at as u32).min(frames - 1);
        }
        let x = |frame: u32| area.left() + area.width() * frame as f32 / frames as f32;
        let mut active = vec![];
        for (i, lane, start, end, track) in blocks {
            let top = area.top() + lane as f32 * 26.;
            let block =
                egui::Rect::from_min_max(egui::pos2(x(start), top), egui::pos2(x(end), top + 24.));
            let selected = if let Some(index) = selection.as_deref_mut() {
                if response
                    .interact_pointer_pos()
                    .is_some_and(|p| block.contains(p))
                {
                    *index = i;
                }
                *index == i
            } else {
                (start..end).contains(frame)
            };
            if selected {
                active.push(format!("Shot {} · Track {track}", i + 1));
            }
            let color = if selected {
                theme::accent_bg(ui)
            } else {
                ui.visuals().widgets.inactive.bg_fill
            };
            ui.painter().rect_filled(
                block.shrink2(egui::vec2((block.width() / 4.).min(1.), 0.)),
                3,
                color,
            );
            if block.width() > 32. {
                ui.painter().text(
                    block.center(),
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    theme::bold(12.),
                    if selected {
                        egui::Color32::WHITE
                    } else {
                        ui.visuals().text_color()
                    },
                );
            }
        }
        let px = x(*frame);
        ui.painter()
            .vline(px, area.y_range(), (3., ui.visuals().text_color()));
        ui.painter()
            .vline(px, area.y_range(), (1., ui.visuals().panel_fill));
        if selection.is_some() {
            return;
        }
        if active.is_empty() {
            note(ui, "Gap");
        } else {
            note(ui, active.join("   /   "));
        }
    }

    fn timeline(&mut self, ui: &mut Ui) {
        if self.spans.is_empty() {
            return;
        }
        label(ui, "Timeline");
        Self::chart(ui, &self.spans, self.frames, &mut self.frame, None);
        let before = self
            .spans
            .iter()
            .rev()
            .find(|s| s[0] < self.frame)
            .map(|s| s[0]);
        let after = self.spans.iter().find(|s| s[0] > self.frame).map(|s| s[0]);
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Previous Shot", before.is_some(), false) {
                self.frame = before.unwrap_or(0);
            }
            if action(ui, "Next Shot", after.is_some(), false) {
                self.frame = after.unwrap_or(0);
            }
            if !self.advanced
                && !self.revision.is_empty()
                && self.project_rate.is_some()
                && ui.button("Edit Shots…").clicked()
            {
                self.player = None;
                self.preview = None;
                self.draft = Some(editing::Draft::new(&self.spans, self.frame));
            }
        });
    }

    fn range_controls(&mut self, ui: &mut Ui) {
        let (first, last) = self.range.unwrap_or((0, self.frames - 1));
        note(
            ui,
            format!("Frames {first}–{last}   ·   {} frames", last - first + 1),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Set Start").clicked() {
                self.range = Some((self.frame, self.frame.max(last)));
            }
            if ui.button("Set End").clicked() {
                self.range = Some((self.frame.min(first), self.frame));
            }
            if action(ui, "Full Film", self.range.is_some(), false) {
                self.range = None;
            }
        });
    }

    fn range_args(&self) -> Vec<String> {
        // Include the selected end frame. Both engines take exclusive ends.
        if let Some((first, last)) = self.range {
            vec![
                "--from".into(),
                first.to_string(),
                "--to".into(),
                (last + 1).to_string(),
            ]
        } else {
            Vec::new()
        }
    }

    fn timing(&self) -> Vec<String> {
        vec![
            "--size".into(),
            SIZES[self.size].1.into(),
            "--fps".into(),
            self.fps.to_string(),
            "--seconds".into(),
            self.seconds.to_string(),
        ]
    }
    fn job(&self, name: &str) -> Vec<String> {
        let mut args = vec!["film".into(), name.into(), self.project.clone()];
        if self.advanced {
            args.push("--bloodshot".into());
        }
        args
    }
    pub fn controls(&mut self, ui: &mut Ui, shoot: &str, tools: &mut Tools) -> Option<Vec<String>> {
        let mut launch = None;
        if !self.warning.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.warning);
        }
        if self.draft.is_some() {
            return self.edit_controls(ui, tools);
        }
        ui.horizontal_wrapped(|ui| {
            if !self.project.is_empty() && ui.button("New Film").clicked() {
                self.open(String::new());
                self.advanced = false;
            }
            if ui.button("Open Film…").clicked() {
                self.player = None;
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Bloodshot project", &["json"])
                    .pick_file()
                {
                    self.open(file.display().to_string());
                    self.advanced = false;
                }
            }
        });
        if self.project.is_empty() {
            note(ui, "Create an editable Bloodshot timeline from keepers in capture order. Saved edits are included.");
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                label(ui, "Canvas");
                ui.horizontal_wrapped(|ui| {
                    for (i, (name, _)) in SIZES.iter().enumerate() {
                        if choice(ui, name, self.size == i) {
                            self.size = i;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Frame rate");
                    egui::ComboBox::from_id_salt("film-rate")
                        .selected_text(format!("{} fps", self.fps.label()))
                        .show_ui(ui, |ui| {
                            for fps in FrameRate::OPTIONS {
                                ui.selectable_value(
                                    &mut self.fps,
                                    fps,
                                    format!("{} fps", fps.label()),
                                );
                            }
                        });
                });
                ui.add(egui::Slider::new(&mut self.seconds, 1..=15).text("Seconds per shot"));
                let limit = self.fps.whole_frames(self.seconds) / 2;
                self.dissolve = self.dissolve.min(limit);
                ui.add(egui::Slider::new(&mut self.dissolve, 0..=limit).text("Dissolve frames"));
                ui.add(
                    egui::Slider::new(&mut self.zoom, 0..=30)
                        .suffix("%")
                        .text("Push in"),
                );
                theme::check(ui, &mut self.cover, "Crop to fill the canvas");
                theme::stars(ui, &mut self.stars);
            });
            if shoot.is_empty() {
                note(ui, "Open a culled shoot to use your keepers.");
            }
            if action(ui, "Create Film Folder…", !shoot.is_empty(), true) {
                if let Some(out) = rfd::FileDialog::new()
                    .set_title("Choose a new folder outside the shoot")
                    .set_file_name("Film")
                    .save_file()
                {
                    let mut args = vec![
                        "film".into(),
                        "create".into(),
                        shoot.into(),
                        out.display().to_string(),
                        "--min-stars".into(),
                        self.stars.to_string(),
                        "--dissolve".into(),
                        self.dissolve.to_string(),
                        "--zoom".into(),
                        self.zoom.to_string(),
                    ];
                    args.extend(self.timing());
                    if self.cover {
                        args.push("--cover".into());
                    }
                    self.advanced = false;
                    launch = Some(args);
                }
            }
            ui.collapsing("Cut existing media with Bloodshot", |ui| {
                note(ui, "The installed Bloodshot CLI links trusted files in selection order. Only canvas, frame rate and still duration apply.");
                if !ui.button("Choose Media…").clicked() {
                    return;
                }
                let Some(files) = rfd::FileDialog::new().pick_files().filter(|f| !f.is_empty()) else {
                    return;
                };
                if let Some(out) = rfd::FileDialog::new().set_file_name("timeline.json").save_file() {
                    let mut args = vec!["film".into(), "assemble".into(), out.display().to_string()];
                    args.extend(self.timing());
                    args.extend(files.iter().map(|p| p.display().to_string()));
                    self.advanced = true;
                    launch = Some(args);
                }
            });
        } else {
            ui.add(egui::Label::new(&self.project).truncate())
                .on_hover_text(&self.project);
            if theme::check(
                ui,
                &mut self.advanced,
                "Use Bloodshot for advanced timelines",
            )
            .changed()
            {
                self.player = None;
                self.frames = 0;
                self.preview = None;
                self.audio.clear();
            }
            if self.advanced {
                note(ui, "Only open trusted projects. Bloodshot reads linked media and handles project effects and sound.");
            }
            if ui.button("Check Project").clicked() {
                self.frames = 0;
                launch = Some(self.job("check"));
            }
            if self.frames == 0 {
                note(ui, "Check the project to load its frame range.");
            } else {
                let previous = self.frame;
                self.timeline(ui);
                if self.draft.is_some() {
                    return None;
                }
                ui.add(egui::Slider::new(&mut self.frame, 0..=self.frames - 1).text("Frame"));
                if let Some(rate) = self.project_rate {
                    note(
                        ui,
                        format!(
                            "{} / {}   ·   {} fps",
                            elapsed(rate, self.frame),
                            elapsed(rate, self.frames),
                            rate.label()
                        ),
                    );
                }
                if self.frame != previous {
                    self.player = None;
                }
                ui.horizontal_wrapped(|ui| {
                    if !self.advanced {
                        self.transport(ui, tools);
                    }
                    if ui.button("Preview Frame").clicked() {
                        launch = self.preview_job(false);
                    }
                    if !self.advanced && ui.button("Contact Sheet").clicked() {
                        launch = self.preview_job(true);
                    }
                });
                ui.separator();
                label(ui, "Movie");
                let range = self.range;
                self.range_controls(ui);
                if self.range != range {
                    self.player = None;
                }
                ui.horizontal_wrapped(|ui| {
                    for (i, (name, _, _)) in CODECS.iter().enumerate() {
                        if choice(ui, name, self.codec == i) {
                            self.codec = i;
                        }
                    }
                });
                if !self.advanced {
                    if ui.button("Add Recording…").clicked() {
                        self.player = None;
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("Recording", &["wav", "flac", "aiff", "mp3"])
                            .pick_file()
                        {
                            self.audio = file.display().to_string();
                            self.preview_sound = false;
                        }
                    }
                    if !self.audio.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                Path::new(&self.audio)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy(),
                            );
                            if ui.button("Remove").clicked() {
                                self.player = None;
                                self.preview_sound = false;
                                self.audio.clear();
                            }
                        });
                    }
                    note(ui, "FFmpeg trims or pads the recording from frame zero. Preview sound also needs FFplay. Muting the preview keeps the recording in your movie.");
                }
                if action(ui, "Render Movie…", true, true) {
                    self.player = None;
                    let (_, codec, ext) = CODECS[self.codec];
                    if let Some(out) = rfd::FileDialog::new()
                        .set_file_name(format!("Film.{ext}"))
                        .save_file()
                    {
                        let mut args = self.job("render");
                        args.extend([out.display().to_string(), "--codec".into(), codec.into()]);
                        args.extend(self.range_args());
                        if !self.advanced && !self.audio.is_empty() {
                            args.extend(["--audio".into(), self.audio.clone()]);
                        }
                        launch = Some(args);
                    }
                }
            }
        }
        ui.collapsing("Film tools", |ui| tools.film(ui));
        if launch.is_some() {
            self.player = None;
            self.warning.clear();
        }
        launch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn photo_projects_start_local_and_new_films_reset_recordings_and_frame_selection() {
        let ctx = egui::Context::default();
        let mut film = Film::default();
        let created =
            json!({"film":"created","project":"first.json","frames":40,"rate":"24","clips":2});
        film.finish(&ctx, Some(&created));
        assert_eq!(film.job("check"), ["film", "check", "first.json"]);
        assert_eq!(film.frames, 40);
        assert!(summary(&created).unwrap().contains("40 frames at 24 fps"));
        film.frame = 36;
        film.audio = "a.wav".to_owned();
        film.finish(&ctx, Some(&json!({"film":"checked","frames":12})));
        assert_eq!(film.frame, 11);
        film.open("second.json".into());
        assert_eq!((film.frames, film.frame), (0, 0));
        assert!(film.audio.is_empty());
        film.advanced = true;
        assert_eq!(
            film.job("still"),
            ["film", "still", "second.json", "--bloodshot"]
        );
    }

    #[test]
    fn camera_rate_selection_and_reopening_use_the_same_clock() {
        let mut film = Film {
            fps: "29.97".parse().unwrap(),
            ..Default::default()
        };
        assert_eq!(film.timing()[3], "30000/1001");
        let data =
            json!({"film":"checked","rate":"30000/1001","frames":30000,"spans":[[0,30000,0]]});
        film.finish(&egui::Context::default(), Some(&data));
        assert_eq!(film.project_rate, Some(film.fps));
        assert!(summary(&data).unwrap().contains("29.97 fps"));
        assert_eq!(elapsed(film.fps, 30), "00:01.001");
        assert_eq!(elapsed(film.fps, film.frames), "16:41.000");
    }

    #[test]
    fn timeline_uses_inclusive_end_and_resets_after_rechecking() {
        let ctx = egui::Context::default();
        let mut film = Film::default();
        let checked = json!({"film":"checked","frames":40,"spans":[[16,40,1],[0,24,0]]});
        film.finish(&ctx, Some(&checked));
        assert_eq!(film.spans, [[0, 24, 0], [16, 40, 1]]);
        film.range = Some((39, 39));
        assert_eq!(film.range_args(), ["--from", "39", "--to", "40"]);
        film.finish(&ctx, Some(&json!({"film":"still","frames":40})));
        assert_eq!(film.spans.len(), 2);
        assert_eq!(film.range, Some((39, 39)));
        film.finish(&ctx, Some(&checked));
        assert!(film.range_args().is_empty());
    }

    #[test]
    fn selecting_a_sheet_tile_seeks_the_next_preview() {
        for (width, compact) in [(360., true), (920., false)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            let mut film = Film::default();
            film.open("cut.json".into());
            let args = film.preview_job(true).unwrap();
            assert_eq!(args[1], "sheet");
            image::RgbImage::new(320, 160).save(&args[3]).unwrap();
            film.finish(
                &ctx,
                Some(&json!({"film":"sheet","samples":[0,39],"cols":2,"frames":40})),
            );
            assert!(film.has_preview());
            assert!(!Path::new(&args[3]).exists());
            let pos = egui::pos2(width * 0.65, 160.);
            for event in [None, Some(true), Some(false)] {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 320.),
                    )),
                    ..Default::default()
                };
                input.events.push(egui::Event::PointerMoved(pos));
                if let Some(pressed) = event {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| film.stage(ui, compact));
                });
            }
            assert_eq!(film.frame, 39);
            assert_eq!(film.preview_job(false).unwrap()[4..], ["--at", "39"]);
            film.finish(&ctx, None);
            assert!(!film.has_preview());
        }
    }
}
