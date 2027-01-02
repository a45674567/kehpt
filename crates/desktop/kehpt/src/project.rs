//! A project is a folder. No catalogue, cull or renderer is required to list it.
mod alignment;
mod archive;
mod capture;
mod classic;
pub(crate) mod crop;
mod decisions;
mod deliver;
mod inspection;
mod linear;
mod locate_catalog;
mod masks;
mod migrate;
mod missing;
mod presets;
mod reconnect;
mod record;
mod references;
mod restore;
mod retouched;
mod save;
mod suggest;
mod validation;
mod worker;
mod working_tiff;
use crate::{
    edit, photo,
    retouch::{self, gradient},
    storage::*,
    transfer,
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use validation::{validate_document, validate_version};

#[derive(clap::Args)]
pub struct Options {
    #[command(subcommand)]
    action: Action,
}
#[derive(clap::Subcommand)]
enum Action {
    /// Find local catalogues and user preset folders.
    Discover,
    /// Read photo versions directly from a folder.
    Open { folder: PathBuf },
    /// Resolve project times and missing camera dates for the requested versions.
    CaptureTimes {
        folder: PathBuf,
        /// Read camera models even for versions which already have dates.
        #[arg(long)]
        cameras: bool,
    },
    /// Verify, save or remove the project's portable clock corrections.
    ClockAlignment(alignment::Options),
    /// List unavailable Lightroom originals from the completed local migration report.
    Missing { folder: PathBuf },
    /// Verify a moved Lightroom catalog. Save its location only after reviewing the match.
    LocateCatalog(locate_catalog::Options),
    /// Compare or save a project snapshot. Use --restore to recover a snapshot into a separate folder.
    Archive(archive::Options),
    /// Review picks, ratings and colour labels from an existing Kehpt database.
    Decisions(decisions::Options),
    /// Review edits separated from renamed or moved originals.
    Reconnect(reconnect::Options),
    /// Find verified backups for missing or damaged photo edit files.
    Restore(restore::Options),
    /// Check a closed Lightroom Classic catalog. Use --write for a verified copy.
    Migrate(migrate::Options),
    /// Report usable, partial and unavailable Lightroom presets without opening photos.
    PresetReport { folder: PathBuf },
    /// Preserve selected user presets in the project and reload available looks.
    Presets {
        folder: PathBuf,
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Suggest a shortlist from original captures, leaving all decisions untouched.
    Suggest(suggest::Options),
    /// Sample a grey patch in the full-resolution original (x and y from 0 to 1).
    Neutral { folder: PathBuf, x: f32, y: f32 },
    /// Sample the unexposed border of a film negative (x and y from 0 to 1).
    FilmBase { folder: PathBuf, x: f32, y: f32 },
    /// Sample repaired sRGB for a colour mask (x and y from 0 to 1).
    Colour { folder: PathBuf, x: f64, y: f64 },
    /// Create a portable subject mask from a photo version on standard input.
    Mask(masks::Options),
    /// Read one native photo version from standard input.
    Save(save::Options),
    /// Review a batch or publish the verified selection to a new folder.
    Deliver(deliver::Options),
    /// List or discard local checkpoints for this project's JPEG batches.
    ExportQueue(deliver::queue::Options),
    /// Inspect a project's private delivery history or identify a JPEG.
    Deliveries(deliver::history::Options),
    /// Read a photo version on stdin and write a new JPEG.
    Export {
        folder: PathBuf,
        output: PathBuf,
        /// Open the new JPEG in this trusted editor outside the project.
        #[arg(long)]
        editor: Option<PathBuf>,
    },
    /// Bring a retouched JPEG or TIFF back as an independent photograph.
    Retouched { folder: PathBuf, file: PathBuf },
    /// Find and verify the current source version of a returned photograph.
    RetouchSource { folder: PathBuf },
    /// Write a high-precision TIFF after Linear colour, exposure and framing.
    WorkingTiff(working_tiff::Options),
    /// Private, project-scoped fit preview stream. Never accepts write commands.
    #[command(hide = true)]
    PreviewWorker { folder: PathBuf },
    /// Stream uncompressed display pixels to the desktop's private scratch file.
    #[command(hide = true)]
    Detail {
        folder: PathBuf,
        /// Fit view uses reduced pixels without a final JPEG encoding.
        #[arg(long, value_parser = clap::value_parser!(u32).range(64..=1600))]
        edge: Option<u32>,
        /// Append the aligned coverage plane to a reduced, unmarked preview.
        #[arg(long, requires = "edge", conflicts_with = "overlay")]
        scope_mask: Option<usize>,
        #[command(flatten)]
        inspection: inspection::Options,
    },
    #[command(hide = true)]
    Preview {
        folder: PathBuf,
        #[arg(long, default_value_t = 1600)]
        edge: u32,
        #[command(flatten)]
        inspection: inspection::Options,
    },
}

pub fn run(options: Options) -> Result<Value> {
    match options.action {
        Action::Discover => presets::discover(),
        Action::Open { folder } => open(&root(&folder)?),
        Action::CaptureTimes { folder, cameras } => capture::run(&root(&folder)?, cameras),
        Action::ClockAlignment(opts) => alignment::run(opts),
        Action::Missing { folder } => missing::list(&root(&folder)?),
        Action::LocateCatalog(opts) => locate_catalog::run(opts),
        Action::Archive(opts) => archive::run(opts),
        Action::Decisions(opts) => decisions::run(opts),
        Action::Reconnect(opts) => reconnect::run(opts),
        Action::Restore(opts) => restore::run(opts),
        Action::Migrate(opts) => migrate::run(opts),
        Action::PresetReport { folder } => Ok(presets::library(&root(&folder)?, &mut vec![])?.1),
        Action::Presets { folder, files } => presets::install(&root(&folder)?, files),
        Action::Suggest(opts) => suggest::run(opts),
        Action::Neutral { folder, x, y } => {
            linear::sample(&root(&folder)?, &input()?, x, y, linear::Sample::Grey)
        }
        Action::FilmBase { folder, x, y } => {
            linear::sample(&root(&folder)?, &input()?, x, y, linear::Sample::FilmBase)
        }
        Action::Colour { folder, x, y } => masks::sample(&root(&folder)?, &input()?, x, y),
        Action::Mask(opts) => masks::run(opts, input()?),
        Action::Save(options) => save::run(options, input()?),
        Action::PreviewWorker { folder } => worker::run(&root(&folder)?),
        Action::Detail {
            folder,
            edge,
            scope_mask,
            inspection,
        } => {
            let (frame, coverage) = render_pixels(
                &root(&folder)?,
                &input()?,
                edge,
                inspection.view(),
                scope_mask,
                RenderSource::Project,
            )?;
            let mut stream = std::io::stdout().lock();
            stream.write_all(if coverage.is_some() { b"KHS1" } else { b"KHP1" })?;
            stream.write_all(&frame.width().to_le_bytes())?;
            stream.write_all(&frame.height().to_le_bytes())?;
            stream.write_all(frame.as_raw())?;
            if let Some(mask) = coverage {
                stream.write_all(&mask)?;
            }
            stream.flush()?;
            Ok(Value::Null)
        }
        Action::Preview {
            folder,
            edge,
            inspection,
        } => {
            ensure!((64..=4096).contains(&edge), "Invalid preview size");
            let bytes = render_preview(&root(&folder)?, &input()?, edge, inspection.view())?;
            std::io::stdout().write_all(&bytes)?;
            Ok(Value::Null)
        }
        Action::Deliver(options) => deliver::run(options),
        Action::ExportQueue(options) => deliver::queue::run(options),
        Action::Deliveries(options) => deliver::history::run(options),
        Action::Retouched { folder, file } => retouched::run(&root(&folder)?, &file, input()?),
        Action::RetouchSource { folder } => retouched::compare(&root(&folder)?, input()?),
        Action::WorkingTiff(options) => working_tiff::run(options, input()?),
        Action::Export {
            folder,
            output,
            editor,
        } => {
            let dir = root(&folder)?;
            ensure!(
                editor.is_none() || matches!(photo::ext(&output).as_str(), "jpg" | "jpeg"),
                "Choose a new JPEG filename for this copy"
            );
            retouched::handoff(&dir, &output, editor.as_deref(), || {
                deliver::history::single(&dir, &output, input()?)
            })
        }
    }
}
fn input() -> Result<Value> {
    Ok(serde_json::from_reader(std::io::stdin().take(16 << 20))?)
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn sidecar(p: &Path) -> Result<PathBuf> {
    Ok(p.with_file_name(format!("{}.kehpt.json", file_name(p)?)))
}
pub(crate) fn relative(p: &Path) -> Result<String> {
    Ok(p.components()
        .map(|c| c.as_os_str().to_str().context("Invalid path"))
        .collect::<Result<Vec<_>>>()?
        .join("/"))
}
fn original(folder: &Path, row: &Value) -> Result<PathBuf> {
    if let Some(index) = references::Map::load(folder)? {
        return index.original(row);
    }
    local_original(folder, row)
}

// For exports that check the digest against the row themselves before using
// the file. Linked rows must carry the exact source hash in the approved map.
// Calling original() here would read the entire file twice before rendering.
fn path_for_verification(folder: &Path, row: &Value) -> Result<PathBuf> {
    if let Some(index) = references::Map::load(folder)? {
        return index.checked_path(row);
    }
    local_original(folder, row)
}

// Only after resolving project storage and ruling out a referenced map.
fn local_original(folder: &Path, row: &Value) -> Result<PathBuf> {
    let path = within(folder, &folder.join(text(&row["path"])))?;
    ensure!(
        photo::photo(&path) && path.is_file(),
        "Original unavailable"
    );
    Ok(path)
}
struct Recipe {
    global: Value,
    linear: Option<linear::Linear>,
    crop: Option<crop::Crop>,
    rotation: kehpt_render::framing::Rotation,
    distortion: kehpt_render::framing::Distortion,
    spots: Vec<retouch::Spot>,
    masks: Vec<gradient::Gradient>,
}
impl Recipe {
    // All local masks and the colour picker see the same source. Scene
    // exposure is consumed here once when linear development is active.
    fn repaired(
        &mut self,
        path: &Path,
        edge: Option<u32>,
        resident: Option<&mut worker::Resident>,
    ) -> Result<image::RgbImage> {
        let mut image = match (resident, edge) {
            (Some(cache), Some(n)) => cache.render(self, path, n)?,
            _ => {
                let base =
                    worker::Base::load(self, path, edge, &mut Default::default(), || Ok(()))?;
                match base {
                    worker::Base::Display(rgb) => rgb,
                    worker::Base::Linear(source) => self.apply_linear(&source.pixels).0,
                }
            }
        };
        retouch::apply(&mut image, &self.spots);
        Ok(image)
    }

    fn apply_linear(&mut self, source: &image::Rgb32FImage) -> (image::RgbImage, usize) {
        let ev = number(&self.global["exposure"]) as f32;
        self.global["exposure"] = json!(0.);
        self.linear.as_ref().unwrap().render(source, ev)
    }

    // Keep the existing fingerprint for previously issued galleries. Mask
    // selection and visibility in the inspector never enter the photo recipe.
    fn fingerprint(&mut self) -> Result<String> {
        edit::omit_inactive(&mut self.global);
        if self.rotation != Default::default() {
            self.global["rotation"] = crop::encoded(self.rotation);
        }
        if self.distortion.amount() != 0 {
            self.global["distortion"] = json!(self.distortion.amount());
        }
        if let Some(crop) = self.crop {
            self.global["crop"] = crop.edges();
        }
        if let Some(linear) = &self.linear {
            self.global["linear"] = json!(linear);
        }
        if !self.spots.is_empty() {
            self.global["spots"] = json!(self.spots);
        }
        if !self.masks.is_empty() {
            self.global["gradients"] = json!(self.masks);
        }
        Ok(hash(&serde_json::to_vec(&self.global)?))
    }
}
fn settings(v: &Value) -> Result<Recipe> {
    let mut base = edit::defaults();
    for (k, value) in v.as_object().context("Expected adjustments")? {
        if !matches!(
            k.as_str(),
            "gradients" | "spots" | "linear" | "crop" | "rotation" | "distortion"
        ) {
            base[k] = value.clone()
        }
    }
    Ok(Recipe {
        global: edit::validate(&base)?,
        linear: linear::Linear::read(v)?,
        crop: crop::Crop::read(v)?,
        rotation: crop::rotation(v)?,
        distortion: crop::distortion(v)?,
        spots: retouch::read(v)?,
        masks: gradient::portable(v)?,
    })
}

enum RenderSource<'a> {
    Project,
    Worker(&'a mut worker::Resident, &'a Path),
    Batch(&'a references::Batch),
}

fn render_preview(
    dir: &Path,
    row: &Value,
    edge: u32,
    overlay: Option<inspection::View>,
) -> Result<Vec<u8>> {
    // Neutral grid cells can use the cached JPEG directly.
    if overlay.is_none() && row["settings"].as_object().is_some_and(|s| s.is_empty()) {
        return photo::project_preview(&original(dir, row)?, edge);
    }
    let (image, _) = render_pixels(dir, row, Some(edge), overlay, None, RenderSource::Project)?;
    photo::jpeg(&image, 90)
}

fn render_delivery(
    dir: &Path,
    row: &Value,
    delivery_edge: Option<u32>,
    source: RenderSource,
) -> Result<Vec<u8>> {
    let (image, _) = render_pixels(dir, row, None, None, None, source)?;
    let image = match delivery_edge {
        Some(max) => photo::resize(image, max),
        None => image,
    };
    photo::delivery_jpeg(&image)
}

// At native resolution apply spatial edits and global contrast to the full
// frame first. Cropping before these operations changes the visible result.
fn render_pixels(
    dir: &Path,
    row: &Value,
    edge: Option<u32>,
    overlay: Option<inspection::View>,
    scope_mask: Option<usize>,
    source: RenderSource,
) -> Result<(image::RgbImage, Option<Vec<u8>>)> {
    let (resident, path) = match source {
        RenderSource::Worker(cache, path) => (Some(cache), path.to_owned()),
        RenderSource::Batch(batch) => {
            ensure!(
                edge.is_none(),
                "Batch delivery requires full source verification"
            );
            (None, batch.path_for_verification(dir, row)?)
        }
        RenderSource::Project if edge.is_none() => (None, path_for_verification(dir, row)?),
        RenderSource::Project => (None, original(dir, row)?),
    };
    let before = stamp(&path)?;
    if edge.is_none() {
        ensure!(
            row["stamp"] == json!(before),
            "Original changed. Reopen the project before exporting."
        );
    }
    let check = || -> Result<()> {
        if let Some(h) = row["source"].as_str() {
            ensure!(
                digest(&path)? == h,
                "The original changed. Reopen the project."
            )
        }
        Ok(())
    };
    if edge.is_none() {
        check()?
    }
    let mut recipe = settings(&row["settings"])?;
    masks::load(dir, &mut recipe.masks)?;
    ensure!(
        overlay.is_none_or(|view| view.index < recipe.masks.len()),
        "Choose a mask to preview"
    );
    let mut image = recipe.repaired(&path, edge, resident)?;
    let mut coverage = None;
    if let Some(view) = overlay {
        view.render(&mut image, &recipe.masks, &recipe.global)?;
    } else {
        if let Some(index) = scope_mask {
            let selection = gradient::apply_with_selection(&mut image, &recipe.masks, index)?;
            // Match the black-and-white inspector's exact resampling at
            // tilted edges. Derive coverage before layer opacity and grading.
            let mask = image::DynamicImage::ImageLuma8(selection).into_rgb8();
            let mask = crop::finish(mask, recipe.crop, recipe.rotation, recipe.distortion);
            coverage = Some(mask.pixels().map(|p| p[0]).collect());
        } else {
            gradient::apply(&mut image, &recipe.masks, None)?;
        }
        // Linear exposure has already been consumed. With no remaining
        // adjustments the global pass would only compute an unused mean.
        if recipe.global != edit::defaults() {
            edit::render(&mut image, &recipe.global, None)?;
        }
    }
    ensure!(stamp(&path)? == before, "Original changed during render");
    if edge.is_none() {
        check()?;
    }
    Ok((
        crop::finish(image, recipe.crop, recipe.rotation, recipe.distortion),
        coverage,
    ))
}
fn initial() -> Value {
    json!({"id":"master","name":"Original","star":0,"flag":0,"label":"","settings":{},"keywords":[],"collections":[]})
}
fn initial_with_xmp(path: &Path) -> Value {
    let mut v = initial();
    if let Some(x) = presets::companion(path) {
        presets::apply_xmp(&mut v, &x, path);
    }
    v
}
fn document(path: &Path) -> Result<Value> {
    let doc = read_json(path, 16 << 20)?;
    validate_document(&doc)?;
    Ok(doc)
}
// Long scans should report progress without writing a line to stderr for
// each photo in a large catalog. Always include the first and last count.
struct Scan {
    stage: &'static str,
    total: usize,
    last: std::time::Instant,
}

impl Scan {
    fn new(stage: &'static str, total: usize) -> Self {
        transfer::progress(stage, 0, total, 0);
        Self {
            stage,
            total,
            last: std::time::Instant::now(),
        }
    }

    fn update(&mut self, done: usize, bytes: u64) {
        if done == self.total || self.last.elapsed() >= std::time::Duration::from_millis(100) {
            transfer::progress(self.stage, done, self.total, bytes);
            self.last = std::time::Instant::now();
        }
    }
}

fn open(dir: &Path) -> Result<Value> {
    let (project, references) = references::Map::open(dir)?;
    scan_project(dir, project, references.as_ref())
}

fn scan_project(dir: &Path, project: Value, references: Option<&references::Map>) -> Result<Value> {
    let mut warnings = vec![];
    let mut folders = std::collections::BTreeSet::new();
    let mut groups = std::collections::BTreeSet::new();
    let files = walk(dir)?;
    let mut used = std::collections::HashSet::new();
    let old = legacy(dir)?;
    let linked;
    let photos: Vec<_> = if let Some(index) = references {
        linked = index
            .names()
            .map(|name| within(dir, &dir.join(name)))
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            !files.iter().any(|p| photo::photo(p)),
            "Local photo found in a referenced project. Move it out before opening."
        );
        linked.iter().filter(|p| photo::photo(p)).collect()
    } else {
        files.iter().filter(|p| photo::photo(p)).collect()
    };
    let mut checks = validation::ScanChecks::default();
    let mut offline = 0usize;
    let mut damaged = 0usize;
    let mut rows = Vec::with_capacity(photos.len());
    let mut opening = Scan::new("Opening photographs", photos.len());
    for (index, p) in photos.into_iter().enumerate() {
        opening.update(index, 0);
        let name = relative(p.strip_prefix(dir)?)?;
        let side = sidecar(p)?;
        let mut doc = if side.try_exists()? {
            used.insert(side.clone());
            match checks.read(&side) {
                Ok(v) => v,
                Err(e) => {
                    damaged += 1;
                    warnings.push(format!("{name}: {e}"));
                    continue;
                }
            }
        } else if references.is_some() {
            damaged += 1;
            warnings.push(format!("Missing project edits for {name}"));
            continue;
        } else if let Some(classic) = old.get(&name) {
            classic.clone()
        } else {
            json!({"versions":[initial_with_xmp(p)]})
        };
        let parent = relative(p.parent().unwrap().strip_prefix(dir)?)?;
        if !parent.is_empty() {
            // Each retouch is published with its sidecar as one directory.
            // Present a single folder for the whole set in the sidebar.
            folders.insert(
                if parent.starts_with("Retouched/")
                    && doc["versions"][0]["retouched_from"].is_object()
                {
                    "Retouched".to_owned()
                } else {
                    parent
                },
            );
        }
        let source = doc["source"].clone();
        let database_only = !used.contains(&side) && old.contains_key(&name);
        let revision = if let Some(index) = references {
            let current = index.inspect(&name, &source)?;
            if current.is_none() {
                offline += 1;
                warnings.push(format!(
                    "Referenced original offline or not approved: {name}"
                ));
            }
            current
        } else {
            Some(stamp(p)?)
        };
        for v in doc["versions"].as_array_mut().unwrap() {
            if let Some(names) = v["collections"].as_array() {
                groups.extend(names.iter().filter_map(Value::as_str).map(str::to_owned))
            }
            let mut row = std::mem::take(v);
            let fingerprint = hash(&serde_json::to_vec(&row)?);
            row["revision"] = json!(fingerprint);
            if database_only {
                row["from_classic"] = json!(true);
            }
            row["source"] = source.clone();
            row["path"] = json!(name);
            row["stamp"] = json!(revision);
            rows.push(row);
        }
    }
    opening.update(opening.total, 0);
    let mut orphaned = 0;
    for p in &files {
        if file_name(p)?.ends_with(".kehpt.json") && !used.contains(p) {
            if reconnect::owner(p).is_some_and(|photo| !photo.exists() && !photo.is_symlink()) {
                orphaned += 1;
            }
            warnings.push(format!(
                "Missing original for {}",
                p.strip_prefix(dir)?.display()
            ));
        }
    }
    if project["complete"] == false {
        warnings.push("Migration incomplete. Resume before relying on this folder.".into());
    }
    let (presets, preset_review) = presets::library(dir, &mut warnings)?;
    let mut report = json!({
        "root":dir, "folders":folders, "collections":groups,
        "presets":presets, "presetReview":preset_review,
        "warnings":warnings, "orphaned":orphaned, "damaged":damaged,
        "classic_database":dir.join(".kehpt.db").is_file(),
        "project":project, "defaults":edit::defaults()
    });
    // Move the rows into the report. Serializing them through json! would
    // duplicate all versions, histories and masks before writing to stdout.
    if references.is_some() {
        report["offlineReferences"] = json!(offline);
    }
    report["photos"] = Value::Array(rows);
    Ok(report)
}

// The old database is only read when no portable version exists. Local masks
// and repairs still need the classic editor and must not disappear on save.
fn legacy(dir: &Path) -> Result<std::collections::HashMap<String, Value>> {
    legacy_records(dir, None)
}

fn legacy_records(
    dir: &Path,
    photo: Option<&Path>,
) -> Result<std::collections::HashMap<String, Value>> {
    let mut map = std::collections::HashMap::new();
    if !dir.join(".kehpt.db").is_file() {
        return Ok(map);
    }
    let db = crate::recovery::existing(dir, false, true)?;
    let sql = "SELECT i.id,i.path,coalesce(s.star,0) AS star,s.selected,s.pick_flag,s.colour_label,m.value AS sha
        FROM images i LEFT JOIN selections s ON s.image_id=i.id
        LEFT JOIN project_meta m ON m.key='native:sha256:' || i.id";
    let records = match photo {
        Some(path) => rows(&db, &format!("{sql} WHERE i.path=?"), [utf(path)?])?,
        None => rows(&db, sql, [])?,
    };
    for record in records {
        let Ok(rel) = Path::new(text(&record["path"])).strip_prefix(dir) else {
            continue;
        };
        let mut v = initial();
        // Unsupported decisions remain visible in the comparison's skipped list.
        // They must not prevent opening the other photos in the folder.
        match decisions::classic(&record) {
            Ok(selection) => {
                for key in ["star", "flag", "label"] {
                    v[key] = selection[key].clone();
                }
            }
            Err(_) => v["legacy"] = json!(true),
        }
        let edit = meta(&db, &edit::key(int(&record["id"])))?;
        if !edit.is_null() {
            if edit["settings"].is_object() {
                v["settings"] = edit["settings"].clone()
            }
            v["legacy"] = json!(true);
        }
        let source = if let Some(raw) = record["sha"].as_str() {
            serde_json::from_str::<Value>(raw)?
        } else {
            edit["sha256"].clone()
        };
        map.insert(relative(rel)?, json!({"source":source,"versions":[v]}));
    }
    Ok(map)
}
// A writer that ignores the project lock can still change a sidecar during
// rendering. Verify the document we read and back up its exact bytes before
// publishing. New files must never replace a sidecar that arrived meanwhile.
fn commit(dir: &Path, path: &Path, doc: &Value, previous: Option<&Value>) -> Result<()> {
    let data = serde_json::to_vec_pretty(doc)?;
    ensure!(data.len() <= 16 << 20, "Photo history exceeds 16 MiB");
    let pending = stage(path, &data)?;
    let recovery = within(dir, &dir.join(".kehpt/recovery"))?;
    fs::create_dir_all(&recovery)?;
    // Keep the first and most recent edit recoverable, too. Staging the
    // backup before publication avoids reporting a failed save after commit.
    let revision = hash(&data);
    let next = within(dir, &recovery.join(format!("{revision}.json")))?;
    let Some(previous) = previous else {
        copy_verified(pending.path(), &next, &revision)?;
        return publish_new(pending.into_temp_path(), path);
    };
    ensure!(
        !path.is_symlink() && path.is_file(),
        "Expected a regular edit file"
    );
    let fingerprint = digest(path)?;
    ensure!(
        document(path)? == *previous,
        "Edits changed while saving. Check the folder again."
    );
    let backup = within(dir, &recovery.join(format!("{fingerprint}.json")))?;
    copy_verified(path, &backup, &fingerprint)?;
    copy_verified(pending.path(), &next, &revision)?;
    ensure!(
        !path.is_symlink() && digest(path)? == fingerprint,
        "Edits changed during backup. Try again."
    );
    pending.persist(path)?;
    Ok(())
}
fn lock(dir: &Path) -> Result<fs::File> {
    let folder = within(dir, &dir.join(".kehpt"))?;
    fs::create_dir_all(&folder)?;
    let p = within(dir, &folder.join("write.lock"))?;
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(p)?;
    guard
        .try_lock()
        .context("Project is being written by another session. Try again.")?;
    Ok(guard)
}
