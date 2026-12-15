//! Native workspace. All photo and database operations use the bundled Rust engine.
#![cfg_attr(windows, windows_subsystem = "windows")]
use eframe::egui::{self, Color32, RichText, Ui};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

mod horizon;
mod search;
mod strip;
const ACCENT: Color32 = Color32::from_rgb(255, 229, 105);
const INK: Color32 = Color32::from_rgb(19, 20, 21);
const PAGES: [&str; 6] = ["Cull", "Review", "Deliver", "Import", "Library", "Recovery"];

fn engine() -> std::io::Result<Command> {
    let binary =
        std::env::current_exe()?.with_file_name(if cfg!(windows) { "kehpt.exe" } else { "kehpt" });
    let mut command = Command::new(&binary);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    Ok(command)
}

fn style_summary(v: &serde_json::Value) -> Option<String> {
    let (improved, pairs) = (v["improved_pairs"].as_u64()?, v["pairs"].as_u64()?);
    let (original, style) = (v["original_mean"].as_f64()?, v["style_mean"].as_f64()?);
    let mut text=format!("Closer to the reference on {improved} of {pairs} photos. Lower colour error is better.\nMean CIEDE2000   Original {original:.2}   ·   Style {style:.2}");
    if v["adaptive"] == true {
        text.push_str(&format!(
            "   ·   Global only {:.2}",
            v["global_mean"].as_f64()?
        ));
    }
    let worst = v["entries"]
        .as_array()?
        .iter()
        .filter_map(|p| Some((p["pair"].as_u64()?, p["style_mean"].as_f64()?)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((index, error)) = worst.filter(|_| pairs > 1) {
        text.push_str(&format!(
            "\nHighest mean error on pair {index} ({error:.2})."
        ));
    }
    Some(text)
}

fn run(args: &[String], tools: &search::Tools) -> Result<String, String> {
    let output = tools
        .command(args)
        .and_then(|mut cmd| cmd.args(args).output())
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(if detail.trim().is_empty() {
            output.status.to_string()
        } else {
            detail.trim().into()
        });
    }
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    if v["metric"] == "CIEDE2000" {
        return style_summary(&v).ok_or_else(|| "Incomplete colour report".to_owned());
    }
    if let Some(items) = v["verified"].as_array() {
        return Ok(format!(
            "Local model files verified   {}. Choose the required tools before indexing.",
            items.len()
        ));
    }
    let mut summary = Vec::new();
    for (key, label) in [
        ("total_images", "Photos"),
        ("raw_jpeg_pairs", "RAW+JPEG pairs"),
        ("kept", "Kept"),
        ("variation_groups", "Variations separated"),
        ("bracket_sets", "Exposure brackets"),
        ("maybe", "Maybes"),
        ("rejected", "Rejected"),
        ("copied", "Files copied"),
        ("library_verified", "Library files verified"),
        ("backup_verified", "Backup files verified"),
        ("already_present", "Already present"),
        ("rendered", "Rendered"),
        ("tracked_repairs", "Repairs matched"),
        ("unmatched_repairs", "Repairs skipped"),
        ("written", "Sidecars written"),
        ("protected", "Protected"),
        ("skipped", "Skipped"),
        ("files", "Files"),
        ("located", "With GPS"),
        ("faces", "Faces found"),
        ("samples", "Example pairs"),
        ("new", "New photos"),
        ("duplicates", "In library"),
        ("duplicates_in_source", "Repeated on card"),
        ("sidecars", "New sidecars"),
        ("indexed", "Indexed"),
        ("transcribed", "Transcribed"),
        ("cached", "Cached"),
        ("remaining", "Remaining"),
        ("no_audio", "Without audio"),
        ("new_checksums", "First-time checksums"),
    ] {
        if let Some(n) = v[key].as_u64() {
            summary.push(format!("{label}   {n}"));
        }
    }
    let mut text = summary.join("     ·     ");
    if let Some(subtotal) = v["quote"].as_str() {
        text.push_str(&format!("Unpaid quote · {subtotal} subtotal"));
    }
    if let Some(path) = v["profile"].as_str() {
        text.push_str(&format!("\nStyle saved to {path}"));
    }
    if let Some(path) = v["manifest"].as_str() {
        text.push_str(&format!("\nManifest   {path}"));
    }
    if let Some(bytes) = v["bytes"].as_u64().filter(|_| v["dry_run"] == true) {
        text.push_str(&format!(
            "\nPlanned library data   {:.1} MiB (backup excluded)",
            bytes as f64 / 1_048_576.
        ));
    }
    if v["dry_run"] == true {
        text.push_str("\nCheck complete. No changes made.");
    }
    if let Some(path) = v["backup"].as_str() {
        text.push_str(&format!("\nReconnected. Database backup saved at {path}"));
    }
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&output.stdout).into_owned();
    }
    Ok(text)
}

struct Session {
    child: Child,
    messages: Receiver<String>,
    url: Option<String>,
}
impl Session {
    fn start(args: &[String], tools: &search::Tools) -> std::io::Result<Self> {
        let mut child = tools
            .command(args)?
            .args(args)
            .args(["--port", "0", "--no-browser"])
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let stderr = child.stderr.take().unwrap();
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            messages,
            url: None,
        })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn folder(ui: &mut Ui, label: &str, path: &mut String) {
    ui.label(RichText::new(label).strong());
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(path)
                .hint_text("Choose a folder or paste its full path")
                .margin(egui::Margin::symmetric(10, 9))
                .desired_width((ui.available_width() - 110.).max(160.)),
        );
        if ui.button("Browse…").clicked() {
            if let Some(p) = rfd::FileDialog::new().set_title(label).pick_folder() {
                *path = p.display().to_string();
            }
        }
    });
    ui.add_space(10.);
}

fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    action(ui, label, enabled, true)
}

fn action(ui: &mut Ui, label: &str, enabled: bool, emphasis: bool) -> bool {
    let button = if emphasis {
        egui::Button::new(RichText::new(label).color(INK).strong()).fill(ACCENT)
    } else {
        egui::Button::new(label)
    };
    ui.add_enabled(enabled, button.min_size(egui::vec2(165., 40.)))
        .clicked()
}

fn delivery_path(parent: &str, name: &str) -> Option<String> {
    let name = name.trim();
    if parent.is_empty()
        || name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':'])
    {
        return None;
    }
    Some(Path::new(parent).join(name).display().to_string())
}

struct Grade {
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
    fn controls(&mut self, ui: &mut Ui) {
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
    fn args(&self) -> Vec<String> {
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

struct Workspace {
    art: horizon::Artwork,
    strip: strip::Strip,
    page: usize,
    shoot: String,
    editor: String,
    editor_copies: String,
    open_original: bool,
    genre: String,
    percent: u32,
    protect_variations: bool,
    protect_brackets: bool,
    pair_raw_jpeg: bool,
    card: String,
    library: String,
    backup: String,
    dest: String,
    name: String,
    fav: String,
    proof_title: String,
    prices: String,
    share_keywords: bool,
    face_search: bool,
    stars: u8,
    format: usize,
    edits: bool,
    track_repairs: bool,
    repair_reference: i64,
    auto_exposure: bool,
    delivery_grade: Grade,
    style: String,
    camera_icc: String,
    examples: Vec<(String, String)>,
    test_pairs: Vec<(String, String)>,
    adaptive: bool,
    remote: String,
    library_grade: Grade,
    search: search::Search,
    video_grade: Grade,
    video_file: String,
    stabilize: bool,
    volume: String,
    drive: String,
    deep: bool,
    places: bool,
    recover_drive: bool,
    job: Option<Receiver<Result<String, String>>>,
    session: Option<Session>,
    message: String,
    error: bool,
    smoke: bool,
    frames: u32,
}

impl Workspace {
    fn editor_controls(&mut self, ui: &mut Ui) {
        if ui.button("Choose external editor…").clicked() {
            let picker = rfd::FileDialog::new().set_title("Choose a trusted editor application");
            #[cfg(windows)]
            let picker = picker.add_filter("Application", &["exe"]);
            if let Some(program) = picker.pick_file() {
                self.editor = program.display().to_string();
                self.open_original = false;
            }
        }
        if self.editor.is_empty() {
            return;
        }
        ui.label(&self.editor);
        if ui.button("Remove editor").clicked() {
            self.editor.clear();
            self.editor_copies.clear();
            self.open_original = false;
            return;
        }
        ui.checkbox(
            &mut self.open_original,
            "Let the external editor open originals",
        );
        if self.open_original {
            ui.weak("The other application may change the original. Use a backup.");
        } else {
            folder(ui, "JPEG copies outside the shoot", &mut self.editor_copies);
            ui.weak("Each handoff creates a new full-resolution JPEG with saved edits.");
        }
    }
    fn order_controls(&mut self, ui: &mut Ui, shoot: &str) {
        ui.collapsing("Print and digital requests", |ui| {
            ui.weak("Add a price list to invite requests for this gallery. No payment or fulfilment is included.");
            if ui.button("Choose price list JSON…").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Prices", &["json"])
                    .pick_file()
                {
                    self.prices = p.display().to_string();
                }
            }
            if action(ui, "Check returned request…", !shoot.is_empty(), false) {
                let Some(file) = rfd::FileDialog::new()
                    .set_title("Select order request")
                    .add_filter("Request", &["json"])
                    .pick_file() else { return };
                if let Some(out) = rfd::FileDialog::new()
                    .set_title("Save checked quote outside the shoot")
                    .set_file_name("quote.json")
                    .save_file()
                {
                    self.launch(&["quote", shoot, &file.display().to_string(), &out.display().to_string()], false);
                }
            }
        });
        if !self.prices.is_empty() {
            ui.label(format!("Sharing prices from {}", self.prices));
            if ui.button("Remove prices").clicked() {
                self.prices.clear();
            }
        }
    }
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
    fn style_controls(&mut self, ui: &mut Ui) {
        ui.collapsing("Learn a style from examples", |ui| {
            ui.label(
                "Choose the original and the finished version of the same photo for each pair.",
            );
            Self::pair_list(ui, &mut self.examples);
            ui.checkbox(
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

    fn new(ctx: &egui::Context, smoke: bool) -> Self {
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = Color32::from_rgb(20, 21, 22);
        style.visuals.extreme_bg_color = Color32::from_rgb(29, 30, 32);
        style.visuals.override_text_color = Some(Color32::from_rgb(248, 248, 245));
        style.visuals.selection.bg_fill = Color32::from_rgb(73, 65, 25);
        let outline = egui::Stroke::new(1.0_f32, ACCENT);
        style.visuals.selection.stroke = outline;
        style.visuals.hyperlink_color = ACCENT;
        style.visuals.slider_trailing_fill = true;
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(45, 46, 48);
        style.visuals.widgets.hovered.bg_stroke = outline;
        style.visuals.widgets.active.bg_stroke = outline;
        style.visuals.error_fg_color = Color32::from_rgb(255, 171, 148);
        style.spacing.item_spacing = egui::vec2(8., 8.);
        style.spacing.button_padding = egui::vec2(10., 8.);
        style.spacing.interact_size.y = 36.;
        for f in style.text_styles.values_mut() {
            f.size += 1.;
        }
        style.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(7);
        style.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(7);
        style.visuals.widgets.active.corner_radius = egui::CornerRadius::same(7);
        ctx.set_style(style);
        Self {
            art: horizon::Artwork::new(ctx),
            strip: Default::default(),
            page: 0,
            shoot: String::new(),
            editor: String::new(),
            editor_copies: String::new(),
            open_original: false,
            genre: "general".into(),
            percent: 25,
            protect_variations: false,
            protect_brackets: false,
            pair_raw_jpeg: false,
            card: String::new(),
            library: String::new(),
            backup: String::new(),
            dest: String::new(),
            name: "Selects".into(),
            fav: String::new(),
            proof_title: "Proofs".into(),
            prices: String::new(),
            share_keywords: false,
            face_search: false,
            stars: 0,
            format: 0,
            edits: true,
            track_repairs: false,
            repair_reference: 1,
            auto_exposure: false,
            delivery_grade: Grade::default(),
            style: String::new(),
            camera_icc: String::new(),
            examples: Vec::new(),
            test_pairs: Vec::new(),
            adaptive: true,
            remote: String::new(),
            library_grade: Grade::default(),
            search: search::Search::default(),
            video_grade: Grade::default(),
            video_file: String::new(),
            stabilize: false,
            volume: String::new(),
            drive: String::new(),
            deep: false,
            places: false,
            recover_drive: false,
            job: None,
            session: None,
            message: String::new(),
            error: false,
            smoke,
            frames: 0,
        }
    }
    fn launch(&mut self, args: &[&str], server: bool) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        self.message.clear();
        self.error = false;
        if server {
            match Session::start(&args, &self.search.tools) {
                Ok(s) => self.session = Some(s),
                Err(e) => {
                    self.message = e.to_string();
                    self.error = true;
                }
            }
        } else {
            let (tx, rx) = mpsc::channel();
            self.job = Some(rx);
            let tools = self.search.tools.clone();
            std::thread::spawn(move || {
                let _ = tx.send(run(&args, &tools));
            });
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if self.session.is_some() || self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if let Some(job) = &self.job {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            let result = match job.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("The background task stopped unexpectedly.".into()),
            };
            self.error = result.is_err();
            self.message = result.unwrap_or_else(|e| e);
            self.job = None;
            self.strip.invalidate();
        }
        if let Some(s) = &mut self.session {
            for line in s.messages.try_iter() {
                if let Some(url) = line
                    .strip_prefix("Open ")
                    .and_then(|s| s.split_whitespace().next())
                    .filter(|u| u.starts_with("http://127.0.0.1:"))
                {
                    s.url = Some(url.to_string());
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                } else {
                    self.message = line;
                }
            }
            if let Ok(Some(status)) = s.child.try_wait() {
                if self.message.is_empty() {
                    self.message = format!("Browser session ended ({status})");
                }
                self.error = !status.success();
                self.session = None;
            }
        }
    }
    fn controls(&mut self, ui: &mut Ui) {
        let (title, desc) = [
            (
                "Choose a target",
                "Choose how many frames to shortlist. Compare similar shots together.",
            ),
            (
                "Review & edit",
                "Rate frames and adjust photos in your browser. Keep Kehpt open while editing.",
            ),
            (
                "Prepare delivery",
                "Render JPEGs, build a proof gallery or copy selected originals and sidecars.",
            ),
            (
                "Import photos",
                "Copy to dated folders and verify each file with SHA-256. Nothing is erased.",
            ),
            (
                "Media library",
                "Catalogue a drive, then browse its cached previews even when disconnected.",
            ),
            ("Reconnect your files", "Restore links after moving an entire shoot or a catalogued drive. Keep the folder structure and filenames intact."),
        ][self.page];
        ui.add_space(12.);
        ui.label(RichText::new(title).size(36.));
        ui.colored_label(Color32::from_rgb(182, 183, 186), desc);
        ui.add_space(16.);
        if self.page < 2 || (self.page == 2 && self.format != 3) {
            let previous = self.shoot.clone();
            folder(ui, "Shoot folder", &mut self.shoot);
            if self.shoot != previous {
                self.camera_icc.clear();
            }
        }
        let shoot = self.shoot.clone();
        let has = !shoot.is_empty();
        match self.page {
            0 => {
                ui.label(RichText::new("Genre").strong());
                ui.horizontal_wrapped(|ui| {
                    for genre in [
                        "general",
                        "wedding",
                        "portrait",
                        "event",
                        "sport",
                        "landscape",
                        "documentary",
                    ] {
                        let mut label = genre.to_owned();
                        label[..1].make_ascii_uppercase();
                        let chosen = self.genre == genre;
                        if chosen {
                            label.insert_str(0, "     ");
                        }
                        let mut button = egui::Button::new(RichText::new(label).color(if chosen {
                            ACCENT
                        } else {
                            ui.visuals().text_color()
                        }))
                        .fill(ui.visuals().panel_fill)
                        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(65, 66, 68)));
                        if chosen {
                            button = button
                                .stroke(ui.visuals().selection.stroke)
                                .fill(Color32::from_rgb(41, 38, 24));
                        }
                        let response = ui.add(button);
                        if chosen {
                            let p = response.rect.left_center() + egui::vec2(10., 0.);
                            ui.painter().add(egui::Shape::line(
                                vec![p, p + egui::vec2(3., 3.), p + egui::vec2(10., -4.)],
                                egui::Stroke::new(1.5_f32, ACCENT),
                            ));
                        }
                        if response.clicked() {
                            self.genre = genre.into();
                        }
                    }
                });
                ui.add_space(6.);
                egui::Frame::new()
                    .fill(ui.visuals().extreme_bg_color)
                    .inner_margin(16)
                    .corner_radius(10)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Shortlist size").strong());
                        ui.horizontal(|ui| {
                            ui.visuals_mut().override_text_color = Some(ACCENT);
                            ui.style_mut()
                                .text_styles
                                .insert(egui::TextStyle::Button, egui::FontId::proportional(30.));
                            ui.add(
                                egui::DragValue::new(&mut self.percent)
                                    .range(1..=100)
                                    .suffix("%"),
                            );
                        });
                        ui.spacing_mut().slider_width = ui.available_width();
                        ui.visuals_mut().selection.bg_fill = ACCENT;
                        ui.spacing_mut().slider_rail_height = 2.;
                        ui.visuals_mut().widgets.inactive.bg_stroke =
                            egui::Stroke::new(1.5_f32, ACCENT);
                        let slider = ui.add(
                            egui::Slider::new(&mut self.percent, 1..=100)
                                .show_value(false)
                                .handle_shape(egui::style::HandleShape::Rect {
                                    aspect_ratio: 0.22,
                                }),
                        );
                        let rail = slider.rect.shrink(3.);
                        for step in 0..=50 {
                            let x = egui::lerp(rail.x_range(), step as f32 / 50.);
                            let length = if step % 5 == 0 { 9. } else { 5. };
                            let y = rail.center().y;
                            let at = 1. + 99. * step as f32 / 50.;
                            if (at - self.percent as f32).abs() > 1. {
                                let tone = if at < self.percent as f32 {
                                    ACCENT
                                } else {
                                    Color32::from_gray(138)
                                };
                                ui.painter().vline(
                                    x,
                                    y - length..=y + length,
                                    egui::Stroke::new(1.0_f32, tone),
                                );
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.weak("1%");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.weak("All photos");
                                },
                            );
                        });
                    });
                ui.add_space(12.);
                ui.checkbox(&mut self.protect_variations,"Separate creative variations").on_hover_text("Give strong changes in colour, brightness or framing their own shortlist candidate.");
                ui.checkbox(&mut self.protect_brackets,"Keep exposure brackets together").on_hover_text("Keep every detected exposure in a set, even above the target. Manual rejects stay rejected.");
                ui.checkbox(&mut self.pair_raw_jpeg,"Pair RAW + JPEG").on_hover_text("Match identical names in one folder. Review and develop the RAW once. Copy both originals together. Keep this enabled when re-culling.");
                ui.weak("Your ratings and flags take priority over the target.");
                ui.add_space(8.);
                if ui
                    .vertical_centered(|ui| {
                        ui.add_enabled(
                            has,
                            egui::Button::new(RichText::new("Cull shoot").color(INK).strong())
                                .fill(ACCENT)
                                .min_size(egui::vec2(ui.available_width(), 44.)),
                        )
                    })
                    .inner
                    .clicked()
                {
                    let percent = self.percent.to_string();
                    let genre = self.genre.clone();
                    let mut args = vec![
                        "cull",
                        &shoot,
                        "--target",
                        &percent,
                        "--genre",
                        &genre,
                        "--no-export",
                    ];
                    if self.pair_raw_jpeg {
                        args.push("--pair-raw-jpeg");
                    }
                    if self.protect_brackets {
                        args.push("--protect-brackets");
                    }
                    if self.protect_variations {
                        args.push("--protect-variations");
                    }
                    self.launch(&args, false);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(has, egui::Button::new("Show status"))
                        .clicked()
                    {
                        self.launch(&["status", &shoot], false);
                    }
                    ui.weak("Export XMP after review.");
                });
            }
            1 => {
                self.editor_controls(ui);
                let editor = self.editor.clone();
                let copies = self.editor_copies.clone();
                let ready = has && (editor.is_empty() || self.open_original || !copies.is_empty());
                if primary(ui, "Open review & editor", ready) {
                    let mut args = vec!["review", &shoot];
                    if !editor.is_empty() {
                        args.extend(["--editor", &editor]);
                        if !self.open_original {
                            args.extend(["--editor-copies", &copies]);
                        }
                    }
                    self.launch(&args, true);
                }
                ui.add_space(10.);
                ui.separator();
                ui.label("After reviewing, save ratings alongside your photos or train preferences from your decisions.");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(has, egui::Button::new("Write XMP & CSV"))
                        .clicked()
                    {
                        self.launch(&["export", &shoot], false);
                    }
                    if ui
                        .add_enabled(has, egui::Button::new("Train project preferences"))
                        .clicked()
                    {
                        self.launch(&["taste", "train", &shoot, "--project"], false);
                    }
                });
                ui.weak("Existing third-party XMP is protected. Training replaces this project's previous preference model.");
            }
            2 => {
                folder(ui, "Destination parent folder", &mut self.dest);
                ui.horizontal(|ui| {
                    ui.label("Output folder name");
                    ui.text_edit_singleline(&mut self.name);
                });
                ui.horizontal(|ui| {
                    for (i, name) in ["JPEGs", "Proof gallery", "Originals", "Video"]
                        .iter()
                        .enumerate()
                    {
                        ui.selectable_value(&mut self.format, i, *name);
                    }
                });
                if self.format == 3 {
                    if ui.button("Choose SDR video…").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter(
                                "Video",
                                &[
                                    "mp4", "webm", "mov", "avi", "mkv", "mxf", "m4v", "mpg",
                                    "mpeg", "mts", "m2ts", "m2t", "dv",
                                ],
                            )
                            .pick_file()
                        {
                            self.video_file = p.display().to_string();
                        }
                    }
                    ui.label(&self.video_file);
                    ui.checkbox(
                        &mut self.stabilize,
                        "Stabilise motion (two passes with automatic crop)",
                    );
                    self.video_grade.controls(ui);
                    ui.weak("Creates an H.264 MP4 review copy with the first audio track. Requires FFmpeg and FFprobe on PATH, plus libvidstab for stabilisation.");
                    let dest = delivery_path(&self.dest, &self.name);
                    if primary(
                        ui,
                        "Render video",
                        dest.is_some() && !self.video_file.is_empty(),
                    ) {
                        let source = self.video_file.clone();
                        let output = dest.unwrap();
                        let options = self.video_grade.args();
                        let mut args = vec!["video", &source, &output];
                        args.extend(options.iter().map(String::as_str));
                        if self.stabilize {
                            args.push("--stabilize");
                        }
                        self.launch(&args, false);
                    }
                    return;
                }
                ui.add(egui::Slider::new(&mut self.stars, 0..=5).text("Minimum stars"));
                if self.format != 2 {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button("Choose camera ICC…")
                            .on_hover_text(
                                "Optional input profile for linear, white-balanced RAW data",
                            )
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Camera input ICC", &["icc", "icm"])
                                .pick_file()
                            {
                                self.camera_icc = path.display().to_string();
                                self.edits = false;
                                self.track_repairs = false;
                            }
                        }
                        if !self.camera_icc.is_empty() {
                            ui.label(
                                Path::new(&self.camera_icc)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy(),
                            )
                            .on_hover_text(&self.camera_icc);
                            if ui.button("Clear ICC").clicked() {
                                self.camera_icc.clear();
                            }
                        }
                    });
                    if !self.camera_icc.is_empty() {
                        ui.weak("Use RAW files from one camera model. Match the profile to linear, white-balanced camera RGB. Applies to this delivery only and skips saved edits.");
                    }
                    self.style_controls(ui);
                    ui.add_enabled(
                        self.style.is_empty() && self.camera_icc.is_empty(),
                        egui::Checkbox::new(&mut self.edits, "Apply saved edits where available"),
                    );
                    if self.edits {
                        ui.checkbox(&mut self.track_repairs, "Match repairs within a burst");
                        if self.track_repairs {
                            ui.horizontal(|ui| {
                                ui.label("Reference frame ID");
                                ui.add(
                                    egui::DragValue::new(&mut self.repair_reference)
                                        .range(1..=i64::MAX),
                                );
                            });
                            ui.weak("Only unedited keepers in the same burst. Check the results before sharing.");
                        }
                    } else {
                        self.track_repairs = false;
                    }
                    ui.checkbox(
                        &mut self.auto_exposure,
                        if self.edits {
                            "Auto exposure for photos without saved edits"
                        } else {
                            "Auto exposure for every photo"
                        },
                    );
                    self.delivery_grade.controls(ui);
                }
                if self.format == 0 {
                    ui.horizontal(|ui| {
                        if ui.button("Choose favourites JSON…").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("Favourites", &["json"])
                                .pick_file()
                            {
                                self.fav = p.display().to_string();
                            }
                        }
                        if !self.fav.is_empty() && ui.button("Clear").clicked() {
                            self.fav.clear();
                        }
                    });
                    if !self.fav.is_empty() {
                        ui.label(&self.fav);
                    }
                }
                if self.format == 1 {
                    ui.horizontal(|ui| {
                        ui.label("Gallery title");
                        ui.text_edit_singleline(&mut self.proof_title);
                    });
                    self.order_controls(ui, &shoot);
                    ui.checkbox(&mut self.face_search,"Share face filters from People").on_hover_text("Share group membership and face positions for confirmed groups on deep-scanned photos. Names stay private.");
                    ui.checkbox(
                        &mut self.share_keywords,
                        "Share proof keywords with clients",
                    )
                    .on_hover_text(
                        "Include keywords added in Review in this gallery’s HTML and manifest.",
                    );
                }
                let dest = delivery_path(&self.dest, &self.name);
                if primary(ui, "Create delivery", has && dest.is_some()) {
                    let path = dest.clone().unwrap();
                    let stars = self.stars.to_string();
                    let fav = self.fav.clone();
                    let mut args = vec![
                        ["develop", "gallery", "copy-picks"][self.format],
                        &shoot,
                        &path,
                        "--min-stars",
                        &stars,
                    ];
                    let reference = self.repair_reference.to_string();
                    if self.format != 2 && self.edits {
                        args.push("--saved-edits");
                        if self.track_repairs {
                            args.extend(["--track-repairs", &reference]);
                            self.track_repairs = false;
                        }
                    }
                    let camera_icc = self.camera_icc.clone();
                    if self.format != 2 && !camera_icc.is_empty() {
                        args.extend(["--camera-icc", &camera_icc]);
                        self.camera_icc.clear();
                    }
                    let style = self.style.clone();
                    if self.format != 2 && !style.is_empty() {
                        args.extend(["--style", &style]);
                    }
                    let grade = self.delivery_grade.args();
                    if self.format != 2 {
                        if self.auto_exposure {
                            args.push("--auto-exposure");
                        }
                        args.extend(grade.iter().map(String::as_str));
                    }
                    if self.format == 0 && !fav.is_empty() {
                        args.extend(["--favourites", &fav]);
                    }
                    let title = self.proof_title.trim().to_string();
                    let prices = self.prices.clone();
                    if self.format == 1 && !prices.is_empty() {
                        args.extend(["--price-list", &prices]);
                        self.prices.clear();
                    }
                    if self.format == 1 && self.face_search {
                        args.push("--face-search");
                        self.face_search = false;
                    }
                    if self.format == 1 && self.share_keywords {
                        args.push("--share-keywords");
                        self.share_keywords = false;
                    }
                    if self.format == 1 && !title.is_empty() {
                        args.extend(["--title", &title]);
                    }
                    self.launch(&args, false);
                }
                if self.format == 1 {
                    if let Some(folder) =
                        dest.filter(|p| Path::new(p).join("manifest.json").is_file())
                    {
                        if ui.button("Preview proof gallery").clicked() {
                            self.launch(&["proof", &folder], true);
                        }
                        ui.weak("Save the favourites list before ending the browser session.");
                    } else {
                        ui.weak("Create a gallery first, or select an existing gallery by its parent and folder name.");
                    }
                } else {
                    ui.weak("Choose a new output folder outside the shoot.");
                }
            }
            3 => {
                folder(ui, "Card or source", &mut self.card);
                folder(ui, "Photo library", &mut self.library);
                folder(ui, "Backup destination (optional)", &mut self.backup);
                let (card, library, backup) =
                    (self.card.clone(), self.library.clone(), self.backup.clone());
                ui.horizontal(|ui| {
                    for (button, flag) in
                        [("Check import", "--dry-run"), ("Copy & verify", "--yes")]
                    {
                        let ready = !card.is_empty() && !library.is_empty();
                        if action(ui, button, ready, flag == "--yes") {
                            let mut args = vec!["import", &card, &library, flag];
                            if !backup.is_empty() {
                                args.extend(["--backup", &backup]);
                            }
                            self.launch(&args, false);
                        }
                    }
                });
                ui.separator();
                ui.label(RichText::new("Recheck a previous import").strong());
                ui.weak("Choose the current library or backup folder above, then open the import’s summary.json. No card needed. This reads every recorded copy in the chosen folder.");
                ui.horizontal_wrapped(|ui| {
                    for (label, flag, dir) in [
                        ("Verify library…", "--library", &library),
                        ("Verify backup…", "--backup", &backup),
                    ] {
                        if action(ui, label, !dir.is_empty(), false) {
                            if let Some(file) = rfd::FileDialog::new()
                                .set_title("Select an import summary")
                                .add_filter("Kehpt import summary", &["json"])
                                .pick_file()
                            {
                                self.launch(
                                    &["verify-import", &file.display().to_string(), flag, dir],
                                    false,
                                );
                            }
                        }
                    }
                });
            }
            5 => {
                ui.horizontal(|ui| {
                    let project = ui.selectable_value(&mut self.recover_drive, false, "Shoot");
                    let library =
                        ui.selectable_value(&mut self.recover_drive, true, "Library drive");
                    if project.changed() || library.changed() {
                        self.message.clear();
                    }
                });
                if self.recover_drive {
                    ui.label("Use a drive that had a deep scan before the move.");
                    folder(ui, "New drive location", &mut self.volume);
                    ui.horizontal(|ui| {
                        ui.label("Existing drive name");
                        ui.text_edit_singleline(&mut self.drive);
                    });
                } else {
                    folder(ui, "Shoot folder containing .kehpt.db", &mut self.shoot);
                    ui.label("Before moving a shoot, verify the originals in their current folder. This records checksums for older projects.");
                    if ui
                        .add_enabled(
                            !self.shoot.is_empty(),
                            egui::Button::new("Verify originals"),
                        )
                        .clicked()
                    {
                        self.launch(&["verify", &self.shoot.clone()], false);
                    }
                }
                ui.add_space(8.);
                ui.separator();
                ui.label("After moving, select the new folder. Kehpt checks the files and saves a database backup before reconnecting.");
                let (volume, drive, project) =
                    (self.volume.clone(), self.drive.clone(), self.shoot.clone());
                let valid = if self.recover_drive {
                    !volume.is_empty() && !drive.trim().is_empty()
                } else {
                    !self.shoot.is_empty()
                };
                ui.horizontal(|ui| {
                    for (label, check) in [("Check new location", true), ("Reconnect", false)] {
                        if action(ui, label, valid, !check) {
                            let mut args = if self.recover_drive {
                                vec!["library", "relink", &drive, &volume]
                            } else {
                                vec!["relink", &project]
                            };
                            if check {
                                args.push("--dry-run");
                            }
                            self.launch(&args, false);
                        }
                    }
                });
            }
            _ => {
                self.library_grade.controls(ui);
                if primary(ui, "Browse library", true) {
                    let grade = self.library_grade.args();
                    let mut args = vec!["library", "browse"];
                    args.extend(grade.iter().map(String::as_str));
                    self.launch(&args, true);
                }
                ui.separator();
                ui.collapsing("Cloud storage · optional",|ui|{
                    ui.label("Install rclone and use rclone config to connect an account. Enter its remote name without a colon.");
                    ui.horizontal_wrapped(|ui|{ui.label("Remote"); ui.text_edit_singleline(&mut self.remote);});
                    ui.weak("Opens a separate read-only session. Browsing and playback use your connection and provider data allowance.");
                    if primary(ui,"Browse cloud storage",!self.remote.trim().is_empty()){
                        let name=self.remote.trim().to_owned();self.launch(&["library","cloud",&name],true);
                    }
                });
                ui.separator();
                folder(ui, "Drive or folder to index", &mut self.volume);
                ui.horizontal(|ui| {
                    ui.label("Drive name");
                    ui.text_edit_singleline(&mut self.drive);
                });
                ui.checkbox(&mut self.deep, "Deep scan with content hashes");
                ui.checkbox(&mut self.places, "Index GPS for the offline Places map");
                ui.weak("Scanning with GPS off clears saved locations for this drive.");
                if primary(
                    ui,
                    "Scan media",
                    !self.volume.is_empty() && !self.drive.trim().is_empty(),
                ) {
                    let volume = self.volume.clone();
                    let drive = self.drive.clone();
                    let mut args = vec![
                        "library",
                        "scan",
                        &volume,
                        "--name",
                        &drive,
                        "--depth",
                        if self.deep { "deep" } else { "light" },
                    ];
                    if self.places {
                        args.push("--places");
                    }
                    self.launch(&args, false);
                }
                ui.separator();
                if let Some(args) = self.search.controls(ui, &self.drive) {
                    self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
                }
                if primary(ui, "Index video frames", !self.drive.trim().is_empty()) {
                    self.launch(&["library", "index-videos", &self.drive.clone()], false);
                }
                ui.weak("For deep-scanned drives. Requires FFmpeg and FFprobe.");
                if primary(ui, "Find faces in previews", !self.drive.trim().is_empty()) {
                    self.launch(&["library", "faces", "--drive", &self.drive.clone()], false);
                }
                ui.weak("Optional. Detect faces on this named drive. Review and name groups under People in the library.");
            }
        }
    }
}

impl eframe::App for Workspace {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.smoke {
            self.frames += 1;
            if self.frames > 3 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        self.poll(ctx);
        let busy = self.session.is_some() || self.job.is_some();
        egui::TopBottomPanel::top("header")
            .exact_height(60.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(12.);
                    ui.add(
                        egui::Image::new(&self.art.signature)
                            .fit_to_exact_size(egui::vec2(112., 37.)),
                    );
                    ui.add_space((ui.available_width() * 0.5 - 288.).max(12.));
                    ui.add_enabled_ui(!busy, |ui| {
                        for i in [3, 0, 1, 2, 4, 5] {
                            if horizon::tab(ui, PAGES[i], i == self.page) {
                                self.page = i;
                                self.message.clear();
                            }
                        }
                    });
                    if ui.available_width() > 145. {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(12.);
                            ui.weak("Local workspace")
                                .on_hover_text(env!("CARGO_PKG_VERSION"));
                        });
                    }
                });
            });
        let width = ctx.available_rect().width();
        let wide = width >= 960.;
        if wide && self.page <= 2 {
            self.strip.update(ctx, &self.shoot);
        }
        let example = (self.page == 0 && self.shoot.is_empty())
            || (self.page == 3 && self.card.is_empty())
            || (self.page == 2 && self.shoot.is_empty());
        if wide && (example || (self.page <= 2 && self.strip.available())) {
            egui::SidePanel::left("art")
                .exact_width((width * 0.54).min(width - 510.))
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(ctx.style().visuals.panel_fill)
                        .inner_margin(24),
                )
                .show(ctx, |ui| {
                    if example {
                        self.art.cover(ui);
                    } else {
                        self.strip.show(ui);
                    }
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(24),
            )
            .show(ctx, |ui| {
                let pad = ((ui.available_width() - 740.) * 0.5).max(0.);
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(pad.min(127.) as i8, 0))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add_enabled_ui(!busy, |ui| self.controls(ui));
                            ui.add_space(22.);
                            if self.job.is_some() {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Working… Keep Kehpt open until this finishes.");
                                });
                            }
                            if let Some(s) = &self.session {
                                if let Some(url) = &s.url {
                                    ui.hyperlink_to("Reopen local browser session", url);
                                }
                                if ui.button("End session").clicked() {
                                    self.session = None;
                                    self.strip.invalidate();
                                    self.message.clear();
                                }
                            }
                            if !self.message.is_empty() {
                                ui.separator();
                                ui.label(
                                    RichText::new(if self.error {
                                        "Couldn’t finish"
                                    } else {
                                        "Result"
                                    })
                                    .strong()
                                    .color(if self.error {
                                        ui.visuals().error_fg_color
                                    } else {
                                        ACCENT
                                    }),
                                );
                                ui.label(&self.message);
                            }
                        });
                    });
            });
    }
}

fn main() -> eframe::Result {
    let smoke = std::env::args().any(|a| a == "--test-window");
    if smoke || std::env::args().any(|a| a == "--check-install") {
        let out = engine()
            .and_then(|mut c| c.arg("--version").output())
            .expect("Missing Kehpt engine");
        assert!(
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).trim()
                    == concat!("kehpt ", env!("CARGO_PKG_VERSION"))
        );
        if !smoke {
            return Ok(());
        }
    }
    let viewport = egui::ViewportBuilder::default()
        .with_icon(horizon::icon())
        .with_inner_size([1240., 800.])
        .with_min_inner_size([760., 560.]);
    eframe::run_native(
        "Kehpt",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Workspace::new(&cc.egui_ctx, smoke)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn style_results_compare_baselines_and_identify_the_worst_pair() {
        let report = serde_json::json!({"pairs":2,"improved_pairs":1,"original_mean":2.5,"global_mean":2.7,"style_mean":2.1,"adaptive":true,"entries":[{"pair":1,"style_mean":4.0},{"pair":2,"style_mean":0.2}]});
        let s = style_summary(&report).unwrap();
        assert!(
            s.contains("1 of 2") && s.contains("Global only 2.70") && s.contains("pair 1 (4.00)")
        );
    }
    #[test]
    fn delivery_requires_a_child_folder() {
        for name in ["", "..", "a/b", "a\\b", "C:foo", ".photos"] {
            assert!(delivery_path("output", name).is_none());
        }
        assert_eq!(
            std::path::PathBuf::from(delivery_path("output", "Client selects").unwrap()),
            Path::new("output").join("Client selects")
        );
    }
}
