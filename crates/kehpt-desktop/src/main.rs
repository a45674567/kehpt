//! Native workspace. All photo and database operations use the bundled Rust engine.
#![cfg_attr(windows, windows_subsystem = "windows")]
use eframe::egui::{self, RichText, Ui};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

mod assistant;
mod canvas;
mod film;
mod theme;
mod workspace;
use theme::{action, choice, label, note};
mod darkroom;
mod progress;
mod search;
mod selection;
mod strip;
mod studio;
const PAGES: [&str; 6] = [
    "Cull",
    "Review",
    "Deliver",
    "Import",
    "Library",
    "Reconnect",
];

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

struct ResultView {
    text: String,
    data: serde_json::Value,
}
type Job = Receiver<Result<ResultView, String>>;

fn run(
    args: &[String],
    tools: &search::Tools,
    status: progress::Progress,
) -> Result<ResultView, String> {
    let output = tools
        .command(args)
        .and_then(|mut cmd| {
            cmd.args(args);
            status.run(&mut cmd)
        })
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
    let text = summary(&v)?;
    Ok(ResultView { text, data: v })
}

fn summary(v: &serde_json::Value) -> Result<String, String> {
    if let Some(text) = film::summary(v) {
        return Ok(text);
    }
    if v["engine"] == "Kehpt Studio" {
        let warning = v["registration"]
            .as_array()
            .and_then(|rows| rows.iter().find_map(|r| r["warning"].as_str()))
            .map(|msg| format!("\n{msg}"))
            .unwrap_or_default();
        return Ok(format!(
            "Saved {} × {} TIFF · {}\n{}{warning}",
            v["width"],
            v["height"],
            v["processor"].as_str().unwrap_or_default(),
            v["output"].as_str().unwrap_or_default()
        ));
    }
    if v["metric"] == "CIEDE2000" {
        return style_summary(v).ok_or_else(|| "Incomplete colour report".to_owned());
    }
    if let Some(items) = v["verified"].as_array() {
        return Ok(format!(
            "Local model files verified   {}. Choose the required tools before using them.",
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
        ("library_verified", "Destination files verified"),
        ("backup_verified", "Backup files verified"),
        ("already_present", "Already present"),
        ("rendered", "Rendered"),
        (
            "unverified_edits",
            "Older proof · edits could not be verified",
        ),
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
        ("duplicates", "Already saved"),
        ("duplicates_in_source", "Repeated on card"),
        ("paired_jpegs_skipped", "Paired JPEGs left on card"),
        ("sidecars", "New sidecars"),
        ("matching_sidecars", "Matching sidecars"),
        (
            "omitted_sidecars",
            "Duplicate photo sidecars skipped at destination",
        ),
        ("indexed", "Indexed"),
        ("unavailable_previews", "Previews unavailable"),
        ("missing", "Missing"),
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
    if let Some(skipped) = v["excluded"]["companions"]
        .as_array()
        .filter(|v| !v.is_empty())
    {
        summary.push(format!(
            "JPEG-only XMP files left on card   {}",
            skipped.len()
        ));
    }
    let mut text = summary.join("     ·     ");
    if let Some(changes) = v["renamed"].as_array() {
        for change in changes.iter().take(6) {
            text.push_str(&format!(
                "\n{} → {}",
                change["from"].as_str().unwrap_or_default(),
                change["to"].as_str().unwrap_or_default()
            ));
        }
        if changes.len() > 6 {
            text.push_str(&format!("\n… and {} more matches", changes.len() - 6));
        }
    }
    if let Some(ms) = v["matched_gyro_offset_ms"].as_u64() {
        text.push_str(&format!(
            "\nGyro timing matched   ·   First frame {ms} ms after log start"
        ));
    }
    if let Some(subtotal) = v["quote"].as_str() {
        text.push_str(&format!("Unpaid quote · {subtotal} subtotal"));
    }
    if let Some(path) = v["profile"].as_str() {
        text.push_str(&format!("\nStyle saved to {path}"));
    }
    if v["needs_review"] == true {
        text.insert_str(
            0,
            "Review the skipped XMP edits before clearing the card.\n",
        );
    }
    if let Some(path) = v["selection_manifest"].as_str() {
        text.push_str(&format!("\nSaved selection   {path}"));
    }
    if let Some(path) = v["manifest"].as_str() {
        text.push_str(&format!("\nManifest   {path}"));
    }
    if let Some(bytes) = v["bytes"].as_u64().filter(|_| v["dry_run"] == true) {
        text.push_str(&format!(
            "\nPlanned import   {:.1} MiB (backup excluded)",
            bytes as f64 / 1_048_576.
        ));
    }
    if v["dry_run"] == true {
        if let Some(folders) = v["folders"].as_array() {
            for folder in folders.iter().take(4).filter_map(|v| v.as_str()) {
                text.push_str(&format!("\n{folder}"));
            }
            if folders.len() > 4 {
                text.push_str(&format!("\n… and {} more folders", folders.len() - 4));
            }
        }
        text.push_str("\nCheck complete. No changes made.");
    }
    if let Some(path) = v["backup"].as_str() {
        text.push_str(&format!("\nReconnected. Database backup saved at {path}"));
    }
    if text.trim().is_empty() {
        text = v.to_string();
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

fn browse(label: &str, path: &mut String) {
    if let Some(p) = rfd::FileDialog::new().set_title(label).pick_folder() {
        *path = p.display().to_string();
    }
}

fn field(ui: &mut Ui, title: &str, path: &mut String, hint: &str, directory: bool) {
    let border = theme::line(ui);
    let row = egui::Frame::new()
        .fill(theme::panel(ui))
        .stroke(egui::Stroke::new(1_f32, border))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - if directory { 96. } else { 0. }).max(90.);
                let focus = ui
                    .vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 3.;
                        let heading = ui.label(RichText::new(title).font(theme::bold(13.)));
                        let input = ui.add(
                            egui::TextEdit::singleline(path)
                                .id_salt(title)
                                .hint_text(RichText::new(hint).color(theme::sub(ui)))
                                .frame(false)
                                .margin(egui::Margin::ZERO)
                                .desired_width(w),
                        );
                        input.labelled_by(heading.id).has_focus()
                    })
                    .inner;
                if directory
                    && ui
                        .button("Browse…")
                        .on_hover_text(format!("Choose {title}"))
                        .clicked()
                {
                    browse(title, path);
                }
                focus
            })
            .inner
        });
    if row.inner {
        ui.painter().rect_stroke(
            row.response.rect,
            10,
            egui::Stroke::new(2_f32, theme::accent(ui)),
            egui::StrokeKind::Inside,
        );
    }
}
fn folder(ui: &mut Ui, title: &str, path: &mut String) {
    let hint = match title {
        "Source folder" => "Card, DCIM or a folder of originals",
        "Save photos to" => "Parent folder for dated shoots",
        "Second copy" => "Backup folder on another drive",
        "Destination" => "Parent folder for this delivery",
        "New location" => "Where the files live now",
        "Scan location" => "A whole drive or one folder on it",
        "Original location" => "Shoot folder before the move",
        _ => "Select a folder or paste a path",
    };
    field(ui, title, path, hint, true);
}
fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    action(ui, label, enabled, true)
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

#[derive(Clone, Copy, PartialEq)]
enum Motion {
    Off,
    Image,
    Roll,
}

struct Workspace {
    navigation: theme::Navigation,
    assistant: assistant::Assistant,
    import_format: usize,
    use_backup: bool,
    skip_paired_jpegs: bool,
    import_names: usize,
    import_xmp: bool,
    train_confirm: bool,
    switching: bool,
    next_shoot: String,
    new_location: String,
    imported: Vec<String>,
    task: String,

    strip: strip::Strip,
    studio: studio::Studio,
    film: film::Film,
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
    room: darkroom::Room,
    remote: String,
    library_grade: Grade,
    search: search::Search,
    video_grade: Grade,
    video_file: String,
    motion: Motion,
    gyro_file: String,
    gyro_offset_ms: u32,
    gyro_auto_sync: bool,
    volume: String,
    drive: String,
    deep: bool,
    places: bool,
    recover_drive: bool,
    rename_plan: Option<serde_json::Value>,
    progress: Option<progress::Progress>,
    job: Option<Job>,
    session: Option<Session>,
    message: String,
    error: bool,
    stopped: bool,
    needs_review: bool,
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
        crate::theme::check(
            ui,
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

    fn new(ctx: &egui::Context, smoke: bool) -> Self {
        theme::install(ctx);
        Self {
            navigation: Default::default(),
            assistant: assistant::Assistant::new(ctx),
            import_format: 0,
            use_backup: false,
            skip_paired_jpegs: false,
            import_names: 0,
            import_xmp: true,
            train_confirm: false,
            switching: false,
            next_shoot: String::new(),
            new_location: String::new(),
            imported: Vec::new(),
            task: String::new(),
            strip: Default::default(),
            studio: Default::default(),
            film: Default::default(),
            page: 3,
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
            room: darkroom::Room::new(ctx),
            remote: String::new(),
            library_grade: Grade::default(),
            search: search::Search::default(),
            video_grade: Grade::default(),
            video_file: String::new(),
            motion: Motion::Off,
            gyro_file: String::new(),
            gyro_offset_ms: 0,
            gyro_auto_sync: false,
            volume: String::new(),
            drive: String::new(),
            deep: false,
            places: false,
            recover_drive: false,
            rename_plan: None,
            progress: None,
            job: None,
            session: None,
            message: String::new(),
            error: false,
            stopped: false,
            needs_review: false,
            smoke,
            frames: 0,
        }
    }
    fn launch(&mut self, args: &[&str], server: bool) {
        self.start(args, server, None);
    }

    fn start(&mut self, args: &[&str], server: bool, selection: Option<selection::Request>) {
        let mut args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        self.message.clear();
        self.error = false;
        self.stopped = false;
        self.needs_review = false;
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
            self.task = args[0].clone();
            if self.task == "relink-renamed" {
                self.rename_plan = None;
            }
            let status = progress::Progress::new(&args);
            self.progress = Some(status.clone());
            let tools = self.search.tools.clone();
            std::thread::spawn(move || {
                let checking = selection.is_some() && args.iter().any(|s| s == "--dry-run");
                let result = selection
                    .as_ref()
                    .map_or(Ok(None), |s| s.attach(&mut args))
                    .map_err(|e| format!("Couldn’t prepare the selection. {e}"))
                    .and_then(|_list| run(&args, &tools, status))
                    .and_then(|view| {
                        if checking && !view.data["plan_id"].is_string() {
                            Err("This engine cannot confirm selections. Install the matching Kehpt desktop and engine.".into())
                        } else {
                            Ok(view)
                        }
                    });
                let _ = tx.send(result);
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
            self.stopped = result.is_err()
                && matches!(
                    self.task.as_str(),
                    "import" | "verify-import" | "library" | "film"
                )
                && self
                    .progress
                    .as_ref()
                    .is_some_and(progress::Progress::stopped);
            self.error = result.is_err() && !self.stopped;
            if self.task == "film" {
                self.film
                    .finish(ctx, result.as_ref().ok().map(|view| &view.data));
            }
            if self.task == "import" {
                let data = result.as_ref().ok().map(|view| &view.data);
                self.strip
                    .picks
                    .finish(data.and_then(|v| v["plan_id"].as_str()));
                self.needs_review =
                    data.is_some_and(|v| v["needs_review"] == true && v["dry_run"] != true);
            }
            match result {
                Ok(result) => {
                    self.message = result.text;
                    if self.task == "relink-renamed" && result.data["dry_run"] == true {
                        self.rename_plan = Some(result.data);
                    } else if self.task == "import"
                        && result.data["completed"] == true
                        && result.data["files"].as_u64().unwrap_or(0) > 0
                    {
                        if result.data["resumed"] != true {
                            self.assistant.remember(
                                &self.card,
                                &self.library,
                                if self.use_backup { &self.backup } else { "" },
                                self.import_format,
                            );
                        }
                        self.imported = result.data["folders"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect();
                        if self.imported.len() == 1 {
                            self.select_shoot(self.imported[0].clone());
                        }
                    } else if self.task == "relink" && result.data["backup"].is_string() {
                        self.select_shoot(self.new_location.clone());
                    }
                }
                Err(msg) if self.stopped => {
                    self.message = msg.trim_start_matches("Error: ").to_owned();
                }
                Err(msg) => self.message = msg,
            }
            self.job = None;
            self.progress = None;
            if self.task != "import" || self.page != 3 || self.error {
                self.strip.invalidate();
            }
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
                    self.message = format!("Session ended ({status})");
                }
                self.error = !status.success();
                self.session = None;
            }
        }
    }

    fn select_clip(&mut self, path: &Path) {
        self.video_file = path.display().to_string();
        self.gyro_file.clear();
        self.gyro_offset_ms = 0;
        self.strip.invalidate();
    }
    fn choose_clip(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(
                "Video",
                &[
                    "mp4", "webm", "mov", "avi", "mkv", "mxf", "m4v", "mpg", "mpeg", "mts", "m2ts",
                    "m2t", "dv",
                ],
            )
            .pick_file()
        {
            self.select_clip(&p);
        }
    }
    fn deliver(&mut self, ui: &mut Ui, narrow: bool) {
        let shoot = self.shoot.clone();
        let has = self.strip.kept.is_some_and(|n| n > 0);
        label(ui, "Format");
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["JPEGs", "Proof Gallery", "Originals", "Video", "Film"]
                .into_iter()
                .enumerate()
            {
                if choice(ui, name, self.format == i) {
                    self.format = i;
                }
            }
        });
        ui.add_space(3.);
        if self.format == 4 {
            if let Some(args) = self.film.controls(ui, &shoot, &mut self.search.tools) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
            return;
        }
        folder(ui, "Destination", &mut self.dest);
        if self.format != 3 {
            note(
                ui,
                "Choose a parent outside the shoot. Kehpt creates a new folder there.",
            );
        }
        field(
            ui,
            "Output folder name",
            &mut self.name,
            "e.g. Client selects",
            false,
        );
        if self.format == 3 {
            if narrow {
                if action(
                    ui,
                    if self.video_file.is_empty() {
                        "Choose SDR clip"
                    } else {
                        "Change clip"
                    },
                    true,
                    false,
                ) {
                    self.choose_clip();
                }
                if !self.video_file.is_empty() {
                    ui.label(&self.video_file);
                }
                if let Some(message) = self.strip.error.as_ref().or(self.strip.clip.as_ref()) {
                    note(ui, message);
                }
            }
            label(ui, "Stabilisation");
            ui.horizontal_wrapped(|ui| {
                for (mode, name) in [
                    (Motion::Off, "Off"),
                    (Motion::Image, "Image motion"),
                    (Motion::Roll, "Gyro roll"),
                ] {
                    if choice(ui, name, self.motion == mode) {
                        self.motion = mode;
                    }
                }
            });
            match self.motion {
                Motion::Off => (),
                Motion::Image => note(ui, "Two passes with automatic crop. Requires libvidstab."),
                Motion::Roll => {
                    note(ui, "Experimental · Smooths roll with a Gyroflow log from this clip and crops the frame edges.");
                    if ui.button("Choose gyro log…").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Gyroflow", &["gcsv"])
                            .pick_file()
                        {
                            self.gyro_file = p.display().to_string();
                            self.gyro_offset_ms = 0;
                        }
                    }
                    if !self.gyro_file.is_empty() {
                        ui.label(&self.gyro_file);
                        crate::theme::check(
                            ui,
                            &mut self.gyro_auto_sync,
                            "Match timing from clip movement",
                        );
                        if self.gyro_auto_sync {
                            note(ui, "The logger must start up to two seconds before the clip. Unclear matches stop the export.");
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("First frame after log start");
                                ui.add(
                                    egui::DragValue::new(&mut self.gyro_offset_ms).suffix(" ms"),
                                );
                            });
                        }
                    }
                }
            }
            self.video_grade.controls(ui);
            note(
                ui,
                "H.264 MP4 with the first audio track. Requires FFmpeg and FFprobe.",
            );
            let dest = delivery_path(&self.dest, &self.name);
            if primary(
                ui,
                "Render video",
                dest.is_some()
                    && !self.video_file.is_empty()
                    && (self.motion != Motion::Roll || !self.gyro_file.is_empty()),
            ) {
                let source = self.video_file.clone();
                let output = dest.unwrap();
                let options = self.video_grade.args();
                let mut args = vec!["video", &source, &output];
                args.extend(options.iter().map(String::as_str));
                let offset = self.gyro_offset_ms.to_string();
                let log = self.gyro_file.clone();
                match self.motion {
                    Motion::Off => (),
                    Motion::Image => args.push("--stabilize"),
                    Motion::Roll if self.gyro_auto_sync => {
                        args.extend(["--gyro", &log, "--gyro-auto-sync"])
                    }
                    Motion::Roll => args.extend(["--gyro", &log, "--gyro-offset-ms", &offset]),
                }
                self.launch(&args, false);
            }
            return;
        }
        theme::stars(ui, &mut self.stars);
        if self.format != 2 {
            ui.add_enabled_ui(self.style.is_empty() && self.camera_icc.is_empty(), |ui| {
                crate::theme::check(ui, &mut self.edits, "Apply saved edits where available");
            });
            if !self.edits {
                self.track_repairs = false;
            }
            if !self.camera_icc.is_empty() || !self.style.is_empty() {
                note(
                    ui,
                    "A custom profile or style is active. Saved edits are off.",
                );
            }
            ui.collapsing("Colour, styles & repairs",|ui|{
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
                    if self.edits {
                        crate::theme::check(ui, &mut self.track_repairs, "Match repairs within a burst");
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
                    crate::theme::check(ui,
                        &mut self.auto_exposure,
                        if self.edits {
                            "Auto exposure for photos without saved edits"
                        } else {
                            "Auto exposure for every photo"
                        },
                    );
                    self.delivery_grade.controls(ui);
                    });
        }
        if self.format == 0 {
            ui.horizontal(|ui| {
                if ui.button("Load client favourites…").clicked() {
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
            note(
                ui,
                "Optional · Choose the list your client saved from their proof gallery.",
            );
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
            crate::theme::check(ui, &mut self.face_search,"Share face filters from People").on_hover_text("Share group membership and face positions for confirmed groups on deep-scanned photos. Names stay private.");
            crate::theme::check(
                ui,
                &mut self.share_keywords,
                "Share proof keywords with clients",
            )
            .on_hover_text("Include keywords added in Review in this gallery’s HTML and manifest.");
        }
        let dest = delivery_path(&self.dest, &self.name);
        if !has {
            note(
                ui,
                "Choose a culled shoot with at least one keeper to create a delivery.",
            );
        }
        let review =
            if self.error && self.format == 0 && !self.fav.is_empty() && self.task == "develop" {
                self.message
                    .split_once("--accept-changes ")
                    .and_then(|(reason, token)| {
                        let token = token.trim();
                        (token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()))
                            .then(|| (reason.to_owned(), token.to_owned()))
                    })
            } else {
                None
            };
        if let Some((reason, _)) = &review {
            ui.strong(
                reason
                    .trim_start_matches("Error: ")
                    .split(". No files")
                    .next()
                    .unwrap_or("The edits changed."),
            );
            if ui.button("Cancel delivery").clicked() {
                self.error = false;
                self.message = "Delivery cancelled. No files written.".into();
                return;
            }
        }
        let label = if review.is_some() {
            "Deliver current edits"
        } else {
            "Create Delivery"
        };
        if primary(ui, label, has && dest.is_some()) {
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
                if let Some((_, token)) = &review {
                    args.extend(["--accept-changes", token.as_str()]);
                }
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
            if let Some(folder) = dest.filter(|p| Path::new(p).join("manifest.json").is_file()) {
                if ui.button("Preview proof gallery").clicked() {
                    self.launch(&["proof", &folder], true);
                }
                ui.weak("Save the favourites list before ending the browser session.");
            } else {
                ui.weak("Create a gallery first, or select an existing gallery by its parent and folder name.");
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
        if self.room.tools {
            egui::TopBottomPanel::top("back-to-photos").show(ctx, |ui| {
                if ui
                    .add_enabled(
                        self.job.is_none() && self.session.is_none(),
                        egui::Button::new("Back to photographs"),
                    )
                    .clicked()
                {
                    self.room.tools = false;
                    if !self.shoot.is_empty() {
                        self.room.open(ctx, self.shoot.clone());
                    }
                }
            });
            self.show(ctx);
        } else {
            if !self.smoke {
                self.assistant.update(ctx);
            }
            // Only the operator can set trusted binary locations. Share the same
            // session tools between native Develop and the classic panels.
            self.room.model_tools = self.search.tools.clone();
            let next = self.room.show(ctx, self.assistant.offer().is_some());
            self.search.tools = self.room.model_tools.clone();
            if let Some(page) = next {
                self.page = page;
                self.select_shoot(self.room.root.clone());
                self.room.tools = true;
            }
        }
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
        .with_app_id("kehpt")
        .with_inner_size([1220., 800.])
        .with_min_inner_size([640., 480.]);
    // AppKit reads the padded ICNS from the app bundle.
    #[cfg(not(target_os = "macos"))]
    let viewport = viewport.with_icon(theme::icon());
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
