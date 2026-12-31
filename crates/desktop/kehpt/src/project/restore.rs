//! Explicitly restore one reviewed sidecar. Never replace a readable version.
use super::*;
use std::collections::{HashMap, HashSet};

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// Restore one reviewed backup.
    #[arg(long, requires = "expect")]
    write: bool,
    /// Token for the selected backup from the current scan.
    #[arg(long, requires = "write")]
    expect: Option<String>,
}

struct Target {
    photo: PathBuf,
    path: String,
    damaged: Option<String>,
}

struct Choice {
    backup: PathBuf,
    summary: Value,
}

const LIMIT: u64 = 16 << 20;

// Distinguish a truncated file from another application's document or a
// format a newer version of Kehpt might understand. Never touch the latter.
fn damage(path: &Path, source: &str) -> Result<Option<String>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        path.is_file() && !path.is_symlink() && path.metadata()?.len() <= LIMIT,
        "Expected a regular edit file up to 16 MiB"
    );
    let bytes = bounded_bytes(path)?;
    if let Ok(doc) = serde_json::from_slice::<Value>(&bytes) {
        ensure!(
            doc["format"] == "kehpt.photo/1"
                && doc["source"].as_str().is_none_or(|s| s == source)
                && validate_document(&doc).is_err(),
            "Existing or unsupported edit file"
        );
    }
    Ok(Some(hash(&bytes)))
}

fn bounded_bytes(path: &Path) -> Result<Vec<u8>> {
    ensure!(!path.is_symlink() && path.is_file(), "Invalid edit file");
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "Edit file exceeds 16 MiB");
    Ok(data)
}

fn verified_json(file: &Path, revision: &str) -> Result<(Value, Vec<u8>)> {
    let bytes = bounded_bytes(file)?;
    ensure!(hash(&bytes) == revision, "Backup changed");
    Ok((serde_json::from_slice(&bytes)?, bytes))
}

fn verify(dir: &Path, doc: &Value) -> Result<()> {
    validate_document(doc)?;
    for v in doc["versions"].as_array().unwrap() {
        let snapshots = v["snapshots"]
            .as_object()
            .into_iter()
            .flat_map(|s| s.values());
        let history = v["history"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|h| &h["settings"]);
        for settings in std::iter::once(&v["settings"])
            .chain(snapshots)
            .chain(history)
        {
            masks::load(dir, &mut gradient::portable(settings)?)?;
        }
    }
    Ok(())
}

// A backup's identity comes from its content-addressed name, not from any
// path encoded inside a file. Reconnect archives carry the hash in move.json.
fn backups(recovery: &Path) -> Result<Vec<(PathBuf, String)>> {
    let mut files = vec![];
    if !recovery.try_exists()? {
        return Ok(files);
    }
    for entry in fs::read_dir(recovery)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
                if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
                    files.push((path.clone(), id.to_owned()));
                }
            }
        } else if kind.is_dir()
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with("reconnect-")
        {
            let Ok(record) = read_json(&path.join("move.json"), 64 << 10) else {
                continue;
            };
            if record["format"] != "kehpt.reconnect/1" {
                continue;
            }
            for child in fs::read_dir(path)? {
                let child = child?;
                if child.file_type()?.is_file() && reconnect::owner(&child.path()).is_some() {
                    files.push((child.path(), text(&record["revision"]).to_owned()));
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

fn scan(dir: &Path, recovery: &Path) -> Result<(Vec<Choice>, Vec<Value>, usize)> {
    let files = walk(dir)?;
    let old = legacy(dir)?;
    let stop = transfer::stop_token();
    let photos: Vec<_> = files.iter().filter(|p| photo::photo(p)).collect();
    let mut seen = HashSet::new();
    let mut ambiguous = HashSet::new();
    let mut targets = HashMap::new();
    let mut skipped = Vec::new();
    let mut bytes = 0;
    for (i, p) in photos.iter().enumerate() {
        if stop() {
            return Err(transfer::stopped("Stopped before restoring edits."));
        }
        let name = relative(p.strip_prefix(dir)?)?;
        let before = stamp(p)?;
        let source = digest(p)?;
        ensure!(stamp(p)? == before, "Original changed during scan");
        bytes += before.0;
        transfer::progress("Checking original files", i + 1, photos.len(), bytes);
        if !seen.insert(source.clone()) {
            ambiguous.insert(source.clone());
        }
        let side = sidecar(p)?;
        if side.is_symlink() || old.contains_key(&name) {
            skipped.push(json!({"path":name,"reason":"Linked file or classic project record"}));
            continue;
        }
        if side.try_exists()? && document(&side).is_ok() {
            continue;
        }
        match damage(&side, &source) {
            Ok(damaged) => {
                targets.insert(
                    source,
                    Target {
                        photo: p.to_path_buf(),
                        path: name,
                        damaged,
                    },
                );
            }
            Err(_) => {
                skipped.push(json!({"path":name,"reason":"Unsupported or unreadable edit file"}))
            }
        }
    }
    for p in &files {
        if reconnect::owner(p).is_some_and(|original| !original.exists()) {
            if let Ok(doc) = document(p) {
                ambiguous.insert(text(&doc["source"]).to_owned());
            }
        }
    }
    let mut choices = vec![];
    let mut invalid = 0;
    let mut found = HashSet::new();
    let mut unique = HashSet::new();
    let mut preview_bytes = 0;
    let stored = if targets.is_empty() {
        vec![]
    } else {
        backups(recovery)?
    };
    for (i, (file, revision)) in stored.iter().enumerate() {
        if stop() {
            return Err(transfer::stopped("Stopped before restoring edits."));
        }
        transfer::progress("Verifying edit backups", i + 1, stored.len(), 0);
        if unique.contains(revision) {
            continue;
        }
        let Ok((doc, _)) = verified_json(file, revision) else {
            invalid += 1;
            continue;
        };
        let source = text(&doc["source"]);
        let Some(target) = targets.get(source) else {
            continue;
        };
        if ambiguous.contains(source) {
            continue;
        }
        if verify(dir, &doc).is_err() {
            invalid += 1;
            continue;
        };
        unique.insert(revision);
        found.insert(source.to_owned());
        let time = stamp(file)?.1;
        let companions = !migrate::companions(&target.photo)?.is_empty();
        let plan = hash(&serde_json::to_vec(&(
            "restore/1",
            dir,
            &target.path,
            source,
            &target.damaged,
            companions,
            revision,
            time,
        ))?);
        let versions = doc["versions"].as_array().unwrap();
        let first = &versions[0];
        let date = chrono::DateTime::from_timestamp_nanos(time)
            .format("%Y-%m-%d %H:%M:%S%.3f UTC")
            .to_string();
        let mut summary = json!({
            "path":target.path, "source":source, "damaged":target.damaged,
            "revision":revision, "plan":plan, "date":date, "time":time,
            "versions":versions.len(), "name":first["name"], "star":first["star"],
            "flag":first["flag"], "history":first["history"].as_array().map_or(0,Vec::len),
            "companions":companions
        });
        let size = serde_json::to_vec(&first["settings"])?.len();
        if preview_bytes + size <= 32 << 20 {
            preview_bytes += size;
            summary["settings"] = first["settings"].clone();
        }
        choices.push(Choice {
            backup: file.clone(),
            summary,
        });
    }
    for (source, target) in targets {
        if ambiguous.contains(&source) {
            skipped.push(json!({"path":target.path,"reason":"Duplicate original or disconnected edits. Check Reconnect Edits first."}));
        } else if target.damaged.is_some() && !found.contains(&source) {
            skipped.push(
                json!({"path":target.path,"reason":"Damaged edit file with no verified backup"}),
            );
        }
    }
    choices.sort_by(|a, b| {
        text(&a.summary["path"])
            .cmp(text(&b.summary["path"]))
            .then_with(|| b.summary["time"].as_i64().cmp(&a.summary["time"].as_i64()))
    });
    skipped.sort_by(|a, b| text(&a["path"]).cmp(text(&b["path"])));
    Ok((choices, skipped, invalid))
}

fn restore(dir: &Path, recovery: &Path, choice: &Choice) -> Result<Value> {
    let row = &choice.summary;
    let photo = original(dir, row)?;
    let side = within(dir, &sidecar(&photo)?)?;
    let revision = text(&row["revision"]);
    let source = text(&row["source"]);
    let backup = within(dir, &choice.backup)?;
    let (doc, data) = verified_json(&backup, revision)?;
    verify(dir, &doc)?;
    ensure!(
        doc["source"] == source && digest(&photo)? == source,
        "Photo or backup changed"
    );
    let damaged = damage(&side, source)?;
    ensure!(
        json!(damaged) == row["damaged"],
        "Edit file changed. Check again."
    );
    let stopped = transfer::stop_token();
    if stopped() {
        return Err(transfer::stopped("Stopped before restoring edits."));
    }
    let preserved = if let Some(id) = damaged {
        let pending = stage(&side, &data)?;
        let archive = within(dir, &recovery.join(format!("damaged-{id}.bin")))?;
        copy_verified(&side, &archive, &id)?;
        ensure!(
            !side.is_symlink() && digest(&side)? == id,
            "Edit file changed during backup"
        );
        pending.persist(&side)?;
        Some(relative(archive.strip_prefix(dir)?)?)
    } else {
        atomic(&side, &data, false)?;
        None
    };
    ensure!(
        digest(&side)? == revision,
        "Check the restored edits before continuing"
    );
    Ok(json!({"written":true,"path":row["path"],"versions":row["versions"],"preserved":preserved}))
}

pub(super) fn run(opts: Options) -> Result<Value> {
    let dir = root(&opts.folder)?;
    let _guard = opts.write.then(|| lock(&dir)).transpose()?;
    let meta = within(&dir, &dir.join(".kehpt/project.json"))?;
    if meta.try_exists()? {
        ensure!(
            read_json(&meta, 16 << 20)?["complete"] != false,
            "Resume the migration first"
        );
    }
    let recovery = within(&dir, &dir.join(".kehpt/recovery"))?;
    let (choices, skipped, invalid) = scan(&dir, &recovery)?;
    if let Some(expected) = opts.expect {
        let choice = choices
            .iter()
            .find(|c| c.summary["plan"] == expected)
            .context("The photo, edit file or backup changed. Check the folder again.")?;
        return restore(&dir, &recovery, choice);
    }
    let available: Vec<_> = choices.into_iter().map(|c| c.summary).collect();
    Ok(json!({"written":false,"choices":available,"skipped":skipped,"invalid":invalid}))
}
