//! A project is a folder. No catalogue, cull or renderer is required to list it.
mod classic;
mod deliver;
mod linear;
mod masks;
mod migrate;
mod presets;
mod reconnect;
mod suggest;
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
    /// Review edits separated from renamed or moved originals.
    Reconnect(reconnect::Options),
    /// Check a closed Lightroom Classic catalog. Use --write for a verified copy.
    Migrate(migrate::Options),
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
    /// Create a portable subject mask from a photo version on standard input.
    Mask(masks::Options),
    /// Read one native photo version from standard input.
    Save { folder: PathBuf },
    /// Review a batch or publish the verified selection to a new folder.
    Deliver(deliver::Options),
    /// Read a photo version on stdin and write a new JPEG.
    Export { folder: PathBuf, output: PathBuf },
    /// Stream uncompressed display pixels to the desktop's private scratch file.
    #[command(hide = true)]
    Detail {
        folder: PathBuf,
        #[arg(long)]
        overlay: Option<usize>,
    },
    #[command(hide = true)]
    Preview {
        folder: PathBuf,
        #[arg(long, default_value_t = 1600)]
        edge: u32,
        #[arg(long)]
        overlay: Option<usize>,
    },
}

pub fn run(options: Options) -> Result<Value> {
    match options.action {
        Action::Discover => presets::discover(),
        Action::Open { folder } => open(&root(&folder)?),
        Action::Reconnect(opts) => reconnect::run(opts),
        Action::Migrate(opts) => migrate::run(opts),
        Action::Presets { folder, files } => presets::install(&root(&folder)?, files),
        Action::Suggest(opts) => suggest::run(opts),
        Action::Neutral { folder, x, y } => linear::sample(&root(&folder)?, &input()?, x, y),
        Action::Mask(opts) => masks::run(opts, input()?),
        Action::Save { folder } => save(&root(&folder)?, input()?),
        Action::Detail { folder, overlay } => {
            let frame = render_pixels(&root(&folder)?, &input()?, None, overlay)?;
            let mut stream = std::io::stdout().lock();
            stream.write_all(b"KHP1")?;
            stream.write_all(&frame.width().to_le_bytes())?;
            stream.write_all(&frame.height().to_le_bytes())?;
            stream.write_all(frame.as_raw())?;
            stream.flush()?;
            Ok(Value::Null)
        }
        Action::Preview {
            folder,
            edge,
            overlay,
        } => {
            ensure!((64..=4096).contains(&edge), "Invalid preview size");
            let bytes = render_version(&root(&folder)?, &input()?, Some(edge), None, overlay)?;
            std::io::stdout().write_all(&bytes)?;
            Ok(Value::Null)
        }
        Action::Deliver(options) => deliver::run(options),
        Action::Export { folder, output } => {
            let bytes = render_version(&root(&folder)?, &input()?, None, None, None)?;
            atomic(&destination(&output)?, &bytes, false)?;
            Ok(json!({"output":output,"bytes":bytes.len()}))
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
    spots: Vec<retouch::Spot>,
    masks: Vec<gradient::Gradient>,
}
impl Recipe {
    // Keep the existing fingerprint for previously issued galleries. Mask
    // selection and visibility in the inspector never enter the photo recipe.
    fn fingerprint(&mut self) -> Result<String> {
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
        if !matches!(k.as_str(), "gradients" | "spots" | "linear") {
            base[k] = value.clone()
        }
    }
    Ok(Recipe {
        global: edit::validate(&base)?,
        linear: linear::Linear::read(v)?,
        spots: retouch::read(v)?,
        masks: gradient::portable(v)?,
    })
}
fn render_version(
    dir: &Path,
    row: &Value,
    edge: Option<u32>,
    delivery_edge: Option<u32>,
    overlay: Option<usize>,
) -> Result<Vec<u8>> {
    if let Some(n) = edge {
        // Neutral grid cells can use the cached JPEG directly.
        if overlay.is_none() && row["settings"].as_object().is_some_and(|s| s.is_empty()) {
            let path = photo::thumbnail(&original(dir, row)?, &home()?.join("darkroom"), n, None)?;
            return Ok(fs::read(path)?);
        }
    }
    let image = render_pixels(dir, row, edge, overlay)?;
    if edge.is_some() {
        return photo::jpeg(&image, 90);
    }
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
    overlay: Option<usize>,
) -> Result<image::RgbImage> {
    let path = original(dir, row)?;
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
        overlay.is_none_or(|i| i < recipe.masks.len()),
        "Choose a mask to preview"
    );
    let mut image = if let Some(linear) = &recipe.linear {
        let ev = number(&recipe.global["exposure"]) as f32;
        recipe.global["exposure"] = json!(0.);
        linear.render(&path, ev, edge)?
    } else if let Some(n) = edge {
        let cache = home()?.join("darkroom");
        let cached = photo::thumbnail(&path, &cache, n, None)?;
        image::open(cached)?.into_rgb8()
    } else {
        photo::decode(&path)?
    };
    retouch::apply(&mut image, &recipe.spots);
    // Inspect coverage on the same repaired image used for subject selection.
    let coverage = overlay
        .map(|i| -> Result<_> {
            let mut mask = image.clone();
            gradient::apply(&mut mask, &recipe.masks[i..=i], Some(0))?;
            Ok(mask)
        })
        .transpose()?;
    gradient::apply(&mut image, &recipe.masks, None)?;
    edit::render(&mut image, &recipe.global, None)?;
    if let Some(mask) = coverage {
        for (p, m) in image.pixels_mut().zip(mask.pixels()) {
            let alpha = f32::from(m[0]) / 255. * 0.55;
            for (c, tint) in p.0.iter_mut().zip([255., 44., 92.]) {
                *c = (f32::from(*c) * (1. - alpha) + tint * alpha).round() as u8;
            }
        }
    }
    ensure!(stamp(&path)? == before, "Original changed during render");
    if edge.is_none() {
        check()?;
    }
    Ok(image)
}
fn initial() -> Value {
    json!({"id":"master","name":"Original","star":0,"flag":0,"label":"","settings":{},"keywords":[],"collections":[]})
}
fn validate_version(v: &Value) -> Result<()> {
    settings(&v["settings"])?;
    if let Some(items) = v.get("snapshots") {
        for item in items.as_object().context("Invalid snapshots")?.values() {
            settings(item)?;
        }
    }
    if let Some(items) = v.get("history") {
        for item in items.as_array().context("Invalid history")? {
            settings(&item["settings"])?;
        }
    }
    Ok(())
}
fn document(path: &Path) -> Result<Value> {
    let doc = read_json(path, 16 << 20)?;
    ensure!(
        doc["format"] == "kehpt.photo/1"
            && doc["source"].as_str().is_some_and(|s| s.len() == 64)
            && doc["versions"].as_array().is_some_and(|v| !v.is_empty()),
        "Unrecognised photo sidecar"
    );
    let mut ids = std::collections::HashSet::new();
    for v in doc["versions"].as_array().unwrap() {
        ensure!(
            ids.insert(v["id"].as_str().context("Missing version identity")?),
            "Repeated version identity"
        );
        validate_version(v)?;
    }
    Ok(doc)
}
fn open(dir: &Path) -> Result<Value> {
    let mut rows = vec![];
    let mut warnings = vec![];
    let mut folders = std::collections::BTreeSet::new();
    let mut groups = std::collections::BTreeSet::new();
    let files = walk(dir)?;
    let mut used = std::collections::HashSet::new();
    let old = legacy(dir)?;
    for p in files.iter().filter(|p| photo::photo(p)) {
        let name = relative(p.strip_prefix(dir)?)?;
        let side = sidecar(p)?;
        let mut doc = if side.try_exists()? {
            used.insert(side.clone());
            match document(&side) {
                Ok(v) => v,
                Err(e) => {
                    warnings.push(format!("{name}: {e}"));
                    continue;
                }
            }
        } else {
            let mut v = old.get(&name).cloned().unwrap_or_else(initial);
            if v["id"] == "master" && !old.contains_key(&name) {
                if let Some(x) = presets::companion(p) {
                    presets::apply_xmp(&mut v, &x);
                }
            }
            json!({"versions":[v]})
        };
        let parent = relative(p.parent().unwrap().strip_prefix(dir)?)?;
        if !parent.is_empty() {
            folders.insert(parent);
        }
        let source = doc["source"].clone();
        for v in doc["versions"].as_array_mut().unwrap() {
            if let Some(names) = v["collections"].as_array() {
                groups.extend(names.iter().filter_map(Value::as_str).map(str::to_owned))
            }
            let mut row = std::mem::take(v);
            let fingerprint = hash(&serde_json::to_vec(&row)?);
            row["revision"] = json!(fingerprint);
            row["source"] = source.clone();
            row["path"] = json!(name);
            row["stamp"] = json!(stamp(p)?);
            rows.push(row);
        }
    }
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
    let metadata = within(dir, &dir.join(".kehpt/project.json"))?;
    let project = if metadata.is_file() {
        read_json(&metadata, 16 << 20)?
    } else {
        Value::Null
    };
    if project["complete"] == false {
        warnings
            .push("Migration incomplete. Resume the copy before relying on this folder.".into());
    }
    let presets = presets::library(dir, &mut warnings)?;
    Ok(
        json!({"root":dir,"photos":rows,"folders":folders,"collections":groups,"presets":presets,"warnings":warnings,"orphaned":orphaned,"project":project,"defaults":edit::defaults()}),
    )
}

// The old database is only read when no portable version exists. Local masks
// and repairs still need the classic editor and must not disappear on save.
fn legacy(dir: &Path) -> Result<std::collections::HashMap<String, Value>> {
    let mut map = std::collections::HashMap::new();
    if !dir.join(".kehpt.db").is_file() {
        return Ok(map);
    }
    let db = crate::recovery::existing(dir, false, true)?;
    for r in rows(&db,"SELECT i.id,i.path,s.star,s.pick_flag,s.colour_label FROM images i LEFT JOIN selections s ON s.image_id=i.id",[])?{
        let Ok(rel)=Path::new(text(&r["path"])).strip_prefix(dir)else{continue};
        let mut v=initial();
        v["star"]=json!(int(&r["star"]));
        v["flag"]=json!(match text(&r["pick_flag"]){"pick"=>1,"reject"=>-1,_=>0});
        v["label"]=r["colour_label"].clone();
        let edit=meta(&db,&edit::key(int(&r["id"])))?;
        if !edit.is_null(){
            if edit["settings"].is_object(){v["settings"]=edit["settings"].clone()}
            v["legacy"]=json!(true);
        }
        map.insert(relative(rel)?,v);
    }
    Ok(map)
}
fn commit(dir: &Path, path: &Path, doc: &Value) -> Result<()> {
    let data = serde_json::to_vec_pretty(doc)?;
    ensure!(data.len() <= 16 << 20, "Photo history exceeds 16 MiB");
    let existed = path.try_exists()?;
    if existed {
        document(path)?;
        let recovery = within(dir, &dir.join(".kehpt/recovery"))?;
        fs::create_dir_all(&recovery)?;
        let previous = fs::read(path)?;
        let backup = within(dir, &recovery.join(format!("{}.json", hash(&previous))))?;
        copy_verified(path, &backup, &hash(&previous))?;
    }
    atomic(path, &data, existed)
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
fn save(dir: &Path, mut row: Value) -> Result<Value> {
    let path = original(dir, &row)?;
    let _lock = lock(dir)?;
    ensure!(row["legacy"]!=true,"This photo has an existing database edit. Use the classic editor to preserve all local adjustments.");
    let before = stamp(&path)?;
    ensure!(
        row["stamp"] == json!(before),
        "Photo changed. Reopen the folder."
    );
    let h = digest(&path)?;
    ensure!(
        row["source"].is_null() || row["source"] == h,
        "Photo has changed"
    );
    validate_version(&row)?;
    masks::load(dir, &mut gradient::portable(&row["settings"])?)?;
    let sc = sidecar(&path)?;
    let mut doc = if sc.try_exists()? {
        document(&sc)?
    } else {
        ensure!(
            row["source"].is_null(),
            "Sidecar is missing. Reopen the folder."
        );
        ensure!(row["new"] != true, "Save the original version first");
        let original = legacy(dir)?
            .remove(&relative(path.strip_prefix(dir)?)?)
            .unwrap_or_else(|| {
                let mut v = initial();
                if let Some(x) = presets::companion(&path) {
                    presets::apply_xmp(&mut v, &x);
                }
                v
            });
        ensure!(
            original["legacy"] != true,
            "Use the classic editor for this photo"
        );
        json!({"format":"kehpt.photo/1","source":h,"versions":[original]})
    };
    ensure!(
        doc["source"] == h,
        "Sidecar belongs to a different original"
    );
    let rev = row["revision"].clone();
    let fresh = row["new"] == true;
    let o = row.as_object_mut().context("Invalid version")?;
    for k in ["revision", "source", "path", "stamp", "new"] {
        o.remove(k);
    }
    ensure!(
        row["id"].is_string()
            && row["star"].as_i64().is_some_and(|x| (0..=5).contains(&x))
            && row["flag"].as_i64().is_some_and(|x| (-1..=1).contains(&x)),
        "Invalid photo decision"
    );
    let versions = doc["versions"].as_array_mut().unwrap();
    if let Some(old) = versions.iter_mut().find(|v| v["id"] == row["id"]) {
        ensure!(
            !fresh && rev == hash(&serde_json::to_vec(&old)?),
            "Edit changed on disk. Reopen the project before saving."
        );
        if row["settings"] != old["settings"] {
            let mut history = old["history"].as_array().cloned().unwrap_or_default();
            let before = old["settings"]
                .as_object()
                .context("Invalid saved adjustments")?;
            let after = row["settings"].as_object().context("Invalid adjustments")?;
            let changed = before
                .keys()
                .chain(after.keys())
                .filter(|key| before.get(*key) != after.get(*key))
                .collect::<std::collections::BTreeSet<_>>();
            let name = if after.is_empty() {
                "Before reset".to_owned()
            } else if changed.len() == 1 {
                let key = changed.first().unwrap();
                match key.split_once('_') {
                    Some((control @ ("hue" | "saturation" | "luminance"), band)) => {
                        format!("Before {band} {control}")
                    }
                    _ if key.as_str() == "gradients" => "Before mask edit".into(),
                    _ if key.as_str() == "linear" => "Before linear colour edit".into(),
                    _ if key.as_str() == "spots" => "Before spot repair".into(),
                    _ => format!("Before {}", key.replace('_', " ")),
                }
            } else {
                "Previous adjustments".to_owned()
            };
            history.push(json!({"name":name,"settings":old["settings"]}));
            if history.len() > 40 {
                history.drain(..history.len() - 40);
            }
            row["history"] = json!(history);
        }
        *old = row.clone()
    } else {
        ensure!(fresh || versions.is_empty(), "Version changed on disk");
        versions.push(row.clone());
    }
    ensure!(stamp(&path)? == before, "Photo changed");
    commit(dir, &sc, &doc)?;
    Ok(json!({"revision":hash(&serde_json::to_vec(&row)?),"source":h,"history":row["history"]}))
}
