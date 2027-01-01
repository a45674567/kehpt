//! A returned photo records where it came from. Resolve that evidence only on
//! demand. Never rewrite an edit or use the external editor's copy as a source.
use super::*;

// Record ambiguity while both files are still present. If one later goes
// missing, its remaining twin must not silently take over the comparison.
pub(super) fn has_duplicate(dir: &Path, path: &Path, source: &str) -> Result<bool> {
    let size = stamp(path)?.0;
    // Fixed-size RAWs and TIFFs are common. Skip full reads when the first
    // block already differs. A matching block alone never proves identity.
    let mut header = vec![0; size.min(16 * 1024) as usize];
    fs::File::open(path)?.read_exact(&mut header)?;
    let mut sample = vec![0; header.len()];
    let stop = transfer::stop_token();
    for file in walk_files(walkdir::WalkDir::new(dir)) {
        if stop() {
            return Err(transfer::stopped("Stopped before adding the retouch."));
        }
        let file = file?;
        if file == path || !photo::photo(&file) || stamp(&file)?.0 != size {
            continue;
        }
        let candidate = within(dir, &file)?;
        fs::File::open(&candidate)?.read_exact(&mut sample)?;
        if sample == header && digest(&candidate)? == source {
            return Ok(true);
        }
    }
    Ok(false)
}

fn resolve(dir: &Path, local: &Value) -> Result<Value> {
    let origin = &local["retouched_from"];
    let source = origin["source"]
        .as_str()
        .filter(|s| s.len() == 64)
        .context("Missing retouch source fingerprint")?;
    let path = deliver::locate(
        dir,
        text(&origin["path"]),
        source,
        local["retouched_stamp"][0].as_u64(),
        local["retouched_duplicate"] == true,
        &transfer::stop_token(),
    )?;
    let before = stamp(&path)?;
    ensure!(
        digest(&path)? == source,
        "The source photo has changed. Restore the original file."
    );
    let name = relative(path.strip_prefix(dir)?)?;
    let side = within(dir, &sidecar(&path)?)?;
    let saved = side.try_exists()?;
    ensure!(
        saved || local["retouched_had_sidecar"] != true,
        "Source edits are missing. Reconnect or restore them first."
    );
    let doc = if saved {
        document(&side)?
    } else if let Some(record) = legacy_records(dir, Some(&path))?.remove(&name) {
        record
    } else {
        json!({"versions":[initial_with_xmp(&path)]})
    };
    ensure!(
        doc["source"].is_null() || doc["source"] == source,
        "The source edits belong to another photograph"
    );
    let version = doc["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == origin["id"] && v["legacy"] != true)
        .context("The source version is missing. Restore its edits first.")?;
    let row = save::view(version, &path, dir, &doc["source"])?;
    ensure!(
        row["stamp"] == json!(before),
        "Source changed during comparison."
    );
    if !saved && origin["path"] != name {
        ensure!(
            row["revision"] == local["retouched_revision"],
            "Cannot verify the moved source's settings. Restore its original location."
        );
    }
    Ok(reference(&row))
}

pub(in crate::project) fn compare(dir: &Path, row: Value) -> Result<Value> {
    let stop = transfer::stop_token();
    if stop() {
        return Err(transfer::stopped("Stopped before comparing photos."));
    }
    transfer::progress("Checking retouched photo", 0, 2, 0);
    let path = original(dir, &row)?;
    let hash = digest(&path)?;
    let local = parent(dir, &row, &path, &hash)?;
    ensure!(
        local["retouched_from"]["source"] != hash,
        "Invalid retouch source"
    );
    transfer::progress("Verifying source version", 1, 2, 0);
    let source = resolve(dir, &local)?;
    if stop() {
        return Err(transfer::stopped("Stopped before comparing photos."));
    }
    transfer::progress("Comparison ready", 2, 2, 0);
    Ok(json!({"original":source,"local":reference(&row),"compare":true}))
}

// The normal return directory key includes the original path. On a miss,
// narrow to matching return sizes before reading sidecars and checking bytes.
pub(super) fn previous(
    dir: &Path,
    folder: &Path,
    origin: &Value,
    incoming: &str,
    size: u64,
) -> Result<Option<Value>> {
    let mut found = None;
    let stop = transfer::stop_token();
    for file in walk_files(walkdir::WalkDir::new(folder)) {
        if stop() {
            return Err(transfer::stopped("Stopped before adding the retouch."));
        }
        let file = file?;
        if !photo::photo(&file) || stamp(&file)?.0 != size {
            continue;
        }
        let side = within(dir, &sidecar(&file)?)?;
        if !side.try_exists()? {
            continue;
        }
        // TIFFs often share an exact size. Only hash the actual matching return.
        let doc = match document(&side) {
            Ok(doc) if doc["source"] == incoming => doc,
            Ok(_) => continue,
            Err(e) => {
                if digest(&within(dir, &file)?)? == incoming {
                    return Err(e);
                }
                continue;
            }
        };
        let Some(local) = doc["versions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == "master")
        else {
            continue;
        };
        let old = &local["retouched_from"];
        if old["id"] != origin["id"] || old["source"] != origin["source"] {
            continue;
        }
        ensure!(
            digest(&within(dir, &file)?)? == incoming,
            "The saved retouch has changed."
        );
        if resolve(dir, local)?["path"] != origin["path"] {
            continue;
        }
        ensure!(
            found.is_none(),
            "Several saved retouches match. Review them in the Library."
        );
        found = Some(save::view(local, &file, dir, &doc["source"])?);
    }
    Ok(found)
}
