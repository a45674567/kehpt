//! Locate returned versions after a rename. Only a live project scan can
//! provide a new path. Never write to the private receipt or the photos.
use super::*;

// An occupied path or a stranded edit needs explicit repair. Never redirect
// either to another copy, even if it would reproduce the JPEG.
pub(in crate::project) fn locate(
    dir: &Path,
    path: &str,
    source: &str,
    size: Option<u64>,
    known_duplicate: bool,
    stop: &impl Fn() -> bool,
) -> Result<PathBuf> {
    let old = within(dir, &dir.join(path))?;
    ensure!(
        relative(old.strip_prefix(dir)?)? == path
            && !path.split('/').any(|s| s.starts_with('.'))
            && photo::photo(&old),
        "Invalid original location"
    );
    if old.try_exists()? {
        ensure!(old.is_file(), "Original location is occupied");
        // Match the live directory entry exactly, even on case-insensitive volumes.
        for item in fs::read_dir(old.parent().context("Missing original folder")?)? {
            let item = item?;
            if item.file_name() == old.file_name().unwrap() && item.file_type()?.is_file() {
                return within(dir, &item.path());
            }
        }
        anyhow::bail!("Check the original filename and its letter case.");
    }
    ensure!(
        !within(dir, &sidecar(&old)?)?.try_exists()?,
        "Edits remain at the old location. Reconnect this photo first."
    );
    ensure!(
        !known_duplicate,
        "Several originals shared the same contents. Restore the original path."
    );
    let mut sources = BTreeMap::from([(source.to_owned(), None)]);
    let sizes = size.into_iter().collect();
    find(dir, &sizes, &mut sources, stop)?;
    let new = sources[source]
        .as_deref()
        .context("No matching original in this project")?;
    let path = within(dir, &dir.join(new))?;
    ensure!(
        photo::ext(&old) == photo::ext(&path),
        "The original file type changed"
    );
    Ok(path)
}

pub(super) fn resolve(
    dir: &Path,
    rows: &mut [Value],
    by_key: &BTreeMap<(&str, &str), &Value>,
    stop: &impl Fn() -> bool,
) -> Result<Vec<Value>> {
    let mut sizes = BTreeSet::new();
    let mut sources = BTreeMap::new();
    for row in rows.iter() {
        checkpoint(stop)?;
        let (old, _) = key(row);
        if by_key.contains_key(&key(row)) {
            continue;
        }
        // A lost version, damaged sidecar or replaced original must not
        // redirect a client selection to a different copy of that photo.
        let path = within(dir, &dir.join(old))?;
        ensure!(
            !path.try_exists()?,
            "Cannot find the proofed version at {old}. Check the original and its edits."
        );
        ensure!(
            !within(dir, &sidecar(&path)?)?.try_exists()?,
            "Edits remain at {old}. Reconnect the photo before checking this list."
        );
        ensure!(row["duplicate_source"] != true,
            "Several photos in this gallery shared the same contents. Restore {old} at its original path.");
        sizes.insert(
            row["stamp"][0]
                .as_u64()
                .context("Proof record has no original size")?,
        );
        sources.insert(text(&row["source"]).to_owned(), None);
    }
    if sources.is_empty() {
        return Ok(Vec::new());
    }

    find(dir, &sizes, &mut sources, stop)?;

    let mut moves = BTreeMap::new();
    for row in rows {
        let (old, id) = key(row);
        if by_key.contains_key(&key(row)) {
            continue;
        }
        let new = sources[text(&row["source"])].as_deref().with_context(|| {
            format!("No matching original for {old}. Restore the photo in this project.")
        })?;
        ensure!(
            photo::ext(Path::new(old)) == photo::ext(Path::new(new)),
            "File type changed for {old}. Restore the original file type."
        );
        let current = by_key.get(&(new, id)).with_context(|| {
            format!("Missing proofed version for {new}. Reconnect or restore the edits.")
        })?;
        // A portable edit identifies the original even after adjustments.
        // For an unsaved master require the very same version as issued.
        ensure!(
            current["source"] == row["source"]
                || (current["source"].is_null() && current["revision"] == row["revision"]),
            "Cannot verify the edits for {new}. Reconnect or restore the edits."
        );
        moves.insert(old.to_owned(), new.to_owned());
        row["path"] = json!(new);
    }
    Ok(moves
        .into_iter()
        .map(|(from, to)| json!({"from":from,"to":to}))
        .collect())
}

// Older delivery receipts have no size hint. In that case check every
// visible original, still requiring exactly one matching content digest.
fn find(
    dir: &Path,
    sizes: &BTreeSet<u64>,
    sources: &mut BTreeMap<String, Option<String>>,
    stop: &impl Fn() -> bool,
) -> Result<()> {
    // Scan every visible original of a relevant size once, including files
    // with unreadable or missing edits. They still count toward ambiguity.
    let mut candidates = Vec::new();
    for file in walk_files(walkdir::WalkDir::new(dir)) {
        checkpoint(stop)?;
        let file = file?;
        if photo::photo(&file) {
            let before = stamp(&file)?;
            if sizes.is_empty() || sizes.contains(&before.0) {
                candidates.push((file, before));
            }
        }
    }
    let mut progress = Scan::new("Finding moved originals", candidates.len());
    let mut bytes = 0;
    for (i, (file, before)) in candidates.iter().enumerate() {
        checkpoint(stop)?;
        let path = within(dir, file)?;
        let fingerprint = digest(&path)?;
        ensure!(
            *before == stamp(&path)?,
            "Photo changed during the search. Check again."
        );
        if let Some(found) = sources.get_mut(&fingerprint) {
            ensure!(found.is_none(),
                "Several originals match a moved photo. Restore the original path or resolve duplicate photos.");
            *found = Some(relative(path.strip_prefix(dir)?)?);
        }
        bytes += before.0;
        progress.update(i + 1, bytes);
    }

    Ok(())
}
