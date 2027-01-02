//! Match orphaned sidecars by the original's digest, never by filename or timestamp.
use super::*;
use std::collections::HashMap;

const SUFFIX: &str = ".kehpt.json";

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// Apply the unambiguous matches from a reviewed preview.
    #[arg(long, requires = "expect")]
    write: bool,
    /// Plan token from the most recent preview.
    #[arg(long, requires = "write")]
    expect: Option<String>,
}

pub(super) fn owner(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?.strip_suffix(SUFFIX)?;
    let photo = path.with_file_name(name);
    (!name.starts_with('.') && photo::photo(&photo)).then_some(photo)
}

#[derive(serde::Serialize)]
struct Match {
    from: String,
    to: String,
    versions: usize,
    source: String,
    revision: String,
    finish_archive: bool,
}

impl Match {
    // Only derive paths from the live scan. A record on disk can corroborate
    // the proposed move, never supply a path or authorize a write by itself.
    fn intent(&self, dir: &Path) -> Result<(PathBuf, Value)> {
        let record = json!({
            "format":"kehpt.reconnect/1", "from":self.from, "to":self.to,
            "source":self.source, "revision":self.revision
        });
        let id = hash(&serde_json::to_vec(&record)?);
        let marker = within(
            dir,
            &dir.join(format!(".kehpt/recovery/reconnect-{id}.pending")),
        )?;
        Ok((marker, record))
    }

    fn interrupted(&self, dir: &Path, target: &Path) -> Result<bool> {
        let (marker, record) = self.intent(dir)?;
        let dst = within(dir, &sidecar(target)?)?;
        Ok(marker.try_exists()?
            && read_json(&marker, 64 << 10).is_ok_and(|v| v == record)
            && dst.is_file()
            && dst.metadata()?.len() <= 16 << 20
            && digest(&dst)? == self.revision)
    }
}

fn unclaimed(dir: &Path, photo: &Path, old: &HashMap<String, Value>) -> Result<bool> {
    Ok(!old.contains_key(&relative(photo.strip_prefix(dir)?)?)
        && migrate::companions(photo)?.is_empty())
}

fn orphan(path: &Path) -> Result<(String, String, usize)> {
    ensure!(path.metadata()?.len() <= 16 << 20, "Edit file too large");
    let revision = digest(path)?;
    let doc = document(path)?;
    ensure!(digest(path)? == revision, "Sidecar changed while reading");
    Ok((
        text(&doc["source"]).to_owned(),
        revision,
        doc["versions"].as_array().unwrap().len(),
    ))
}

pub(super) fn run(opts: Options) -> Result<Value> {
    let dir = root(&opts.folder)?;
    references::require_copy(&dir)?;
    let _guard = opts.write.then(|| lock(&dir)).transpose()?;
    let meta = within(&dir, &dir.join(".kehpt/project.json"))?;
    if meta.try_exists()? {
        ensure!(
            record::read(&meta)?["complete"] != false,
            "Resume the migration first"
        );
    }
    let files = walk(&dir)?;
    let mut missing = Vec::new();
    let mut wanted = HashMap::<String, usize>::new();
    let mut skipped = Vec::new();
    let mut attached = HashMap::new();
    let stop = transfer::stop_token();
    for path in &files {
        let Some(photo) = owner(path) else { continue };
        if stop() {
            return Err(transfer::stopped("Stopped before reconnecting edits."));
        }
        let from = relative(photo.strip_prefix(&dir)?)?;
        if photo.is_symlink() || (photo.try_exists()? && !photo.is_file()) {
            skipped.push(json!({"from":from,"reason":"The original path is not a regular file"}));
            continue;
        }
        if photo.is_file() {
            match document(path) {
                Ok(doc) => {
                    let source = text(&doc["source"]).to_owned();
                    *wanted.entry(source.clone()).or_default() += 1;
                    attached.insert(photo, source);
                }
                Err(_) => {
                    skipped.push(json!({"from":from,"reason":"Unreadable or invalid edit file"}))
                }
            }
            continue;
        }
        match orphan(path) {
            Ok((source, revision, versions)) => {
                *wanted.entry(source.clone()).or_default() += 1;
                missing.push((from, source, revision, versions));
            }
            Err(_) => skipped.push(json!({"from":from,"reason":"Unreadable or invalid edit file"})),
        }
    }
    let mut found = HashMap::<String, Vec<&Path>>::new();
    if !missing.is_empty() || !attached.is_empty() {
        // Count even the originals already carrying edits. Their presence makes
        // another identical copy ambiguous, regardless of which one is editable.
        let photos: Vec<_> = files
            .iter()
            .filter(|p| photo::photo(p) && (!missing.is_empty() || attached.contains_key(*p)))
            .collect();
        let mut bytes = 0;
        for (i, path) in photos.iter().enumerate() {
            if stop() {
                return Err(transfer::stopped("Stopped before reconnecting edits."));
            }
            let before = stamp(path)?;
            let source = digest(path)?;
            ensure!(stamp(path)? == before, "Photo changed. Check again.");
            if attached
                .get(*path)
                .is_some_and(|expected| expected != &source)
            {
                skipped.push(json!({"from":relative(path.strip_prefix(&dir)?)?,"reason":"Original changed. Restore the exact file from backup before editing."}));
            }
            if !missing.is_empty() && wanted.contains_key(&source) {
                found.entry(source).or_default().push(path);
            }
            bytes += before.0;
            transfer::progress("Checking original files", i + 1, photos.len(), bytes);
        }
    }
    let old = if missing.is_empty() {
        HashMap::new()
    } else {
        legacy(&dir)?
    };
    let mut matches = Vec::new();
    for (from, source, revision, versions) in missing {
        let candidates = found.get(&source).map_or(&[][..], Vec::as_slice);
        let reason = match candidates {
            [] => "No matching original in this folder",
            [target] if photo::ext(Path::new(&from)) != photo::ext(target) => {
                "File extension changed"
            }
            [target] if !unclaimed(&dir, target, &old)? => {
                "The matching photo already has edits or metadata"
            }
            [target] => {
                let side = within(&dir, &sidecar(target)?)?;
                let mut pair = Match {
                    from: from.clone(),
                    to: relative(target.strip_prefix(&dir)?)?,
                    versions,
                    finish_archive: false,
                    revision,
                    source,
                };
                let count = wanted[&pair.source];
                if count == 2 && pair.interrupted(&dir, target)? {
                    pair.finish_archive = true;
                } else if count != 1 {
                    skipped.push(
                        json!({"from":from,"reason":"Several edit files match the same original"}),
                    );
                    continue;
                } else if side.try_exists()? {
                    skipped.push(json!({"from":from,"reason":"The matching photo already has edits or metadata"}));
                    continue;
                }
                matches.push(pair);
                continue;
            }
            _ => "Several photos have identical contents",
        };
        skipped.push(json!({"from":from,"reason":reason}));
    }

    let plan = hash(&serde_json::to_vec(&(
        "reconnect/1",
        &dir,
        &matches,
        &skipped,
    ))?);
    if let Some(expected) = opts.expect {
        ensure!(
            expected == plan && !matches.is_empty(),
            "Matches changed. Check the folder again."
        );
        for (i, pair) in matches.iter().enumerate() {
            if stop() {
                return Err(transfer::stopped(format!(
                    "Stopped after {i} files. Reload the folder before continuing."
                )));
            }
            publish(&dir, pair, &old).with_context(|| {
                format!(
                    "Could not finish reconnecting {}. Reload the folder before trying again.",
                    pair.from
                )
            })?;
            transfer::progress("Reconnecting edits", i + 1, matches.len(), 0);
        }
    }
    Ok(json!({"root":dir,"matches":matches,"skipped":skipped,"plan":plan,"written":opts.write}))
}

fn publish(dir: &Path, pair: &Match, old: &HashMap<String, Value>) -> Result<()> {
    let before = within(dir, &dir.join(&pair.from))?;
    let after = within(dir, &dir.join(&pair.to))?;
    let src = within(dir, &sidecar(&before)?)?;
    let dst = within(dir, &sidecar(&after)?)?;
    ensure!(
        !before.try_exists()?
            && unclaimed(dir, &after, old)?
            && digest(&after)? == pair.source
            && digest(&src)? == pair.revision,
        "Photo or edits changed since the preview"
    );
    let recovery = within(dir, &dir.join(".kehpt/recovery"))?;
    fs::create_dir_all(&recovery)?;
    let (marker, record) = pair.intent(dir)?;
    if pair.finish_archive {
        ensure!(
            pair.interrupted(dir, &after)?,
            "Recovery record or copied edits changed"
        );
    } else {
        ensure!(!dst.try_exists()?, "Destination already exists");
        if marker.try_exists()? {
            ensure!(
                read_json(&marker, 64 << 10)? == record,
                "Unexpected recovery record"
            );
        } else {
            write_json(&marker, &record, false)?;
        }
        ensure!(
            copy_verified(&src, &dst, &pair.revision)?,
            "Destination already exists"
        );
    }
    // A private, unique directory prevents an archive collision. The marker
    // makes the interval between publishing and archiving recoverable.
    let archive = tempfile::Builder::new()
        .prefix("reconnect-")
        .tempdir_in(recovery)?;
    ensure!(
        !before.try_exists()?
            && !after.is_symlink()
            && digest(&after)? == pair.source
            && !src.is_symlink()
            && digest(&src)? == pair.revision
            && !dst.is_symlink()
            && digest(&dst)? == pair.revision,
        "Edit files changed during recovery"
    );
    let archive = archive.keep();
    let backup = archive.join(file_name(&src)?);
    fs::rename(&src, &backup)?;
    ensure!(
        digest(&backup)? == pair.revision,
        "Check archived edits in {}",
        backup.display()
    );
    if read_json(&marker, 64 << 10).is_ok_and(|v| v == record) {
        fs::rename(marker, archive.join("move.json"))?;
    }
    Ok(())
}
