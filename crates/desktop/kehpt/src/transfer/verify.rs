//! Recheck the destinations of a completed import without mounting its card.
//! Paths in the summary only identify relative names. The operator supplies
//! the current roots, even if the recorded roots still exist.
mod restore;
mod review;
use super::*;
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read, path::Component};

#[derive(clap::Args)]
pub struct VerifyImport {
    /// Completed summary.json from kehpt_import_logs
    summary: PathBuf,
    /// Current library root, including any date folders
    #[arg(long, required_unless_present = "backup")]
    library: Option<PathBuf>,
    /// Current backup root, including the card's directory structure
    #[arg(long)]
    backup: Option<PathBuf>,
    /// Read-only issue list with related photos and matching copies. Inspect "failed" for mismatches.
    #[arg(long, requires = "library")]
    review: bool,
    /// Restore one missing library sidecar using its token from a two-drive review.
    #[arg(long, requires_all = ["library", "backup"], conflicts_with = "review", value_name = "TOKEN")]
    restore_edit: Option<String>,
}

#[derive(Deserialize)]
struct Summary {
    completed: bool,
    aborted: bool,
    algorithm: String,
    destination: PathBuf,
    backup: Option<PathBuf>,
    files: usize,
    planned_images: usize,
    sidecars: usize,
    backed_up: usize,
    copied: usize,
    already_present: usize,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    // Only a join key. Never read a card path supplied by a summary.
    #[serde(default)]
    source: Option<PathBuf>,
    dest: PathBuf,
    bytes: u64,
    sha256: String,
    copied: bool,
}

fn current(p: &Path) -> Result<PathBuf> {
    ensure!(!p.is_symlink(), "Select the actual destination folder");
    root(p)
}

fn check(dir: &Path, name: &Path, entry: &Entry) -> Result<()> {
    let path = within(dir, &dir.join(name))?;
    let info = path.metadata().context("Missing or unreadable")?;
    ensure!(
        info.is_file() && absolute(&path)?.starts_with(dir),
        "Unsafe file"
    );
    ensure!(info.len() == entry.bytes, "Size changed");
    ensure!(digest(&path)? == entry.sha256, "SHA-256 changed");
    Ok(())
}

pub fn verify_import(args: &VerifyImport) -> Result<Value> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let stop = ingest::stop_token();
    let path = &args.summary;
    ensure!(
        path.is_file() && !path.is_symlink() && path.metadata()?.len() <= LIMIT,
        "Select an import summary up to 64 MiB"
    );
    let reviewing = args.review || args.restore_edit.is_some();
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "Import summary exceeds 64 MiB");
    let summary: Summary =
        serde_json::from_slice(&bytes).context("Expected a Kehpt import summary")?;
    let revision = reviewing.then(|| Sha256::digest(&bytes));
    drop(bytes);
    ensure!(
        summary.completed
            && !summary.aborted
            && summary.algorithm == "sha256"
            && summary.files > 0
            && summary.files == summary.planned_images,
        "Expected a completed, nonempty SHA-256 import"
    );
    ensure!(
        summary.copied.checked_add(summary.already_present) == Some(summary.entries.len())
            && summary.entries.iter().filter(|e| e.copied).count() == summary.copied,
        "Incomplete transfer list"
    );
    let recorded = [
        Some(summary.destination.as_path()),
        summary.backup.as_deref(),
    ];
    for dir in recorded.iter().flatten() {
        ensure!(
            dir.is_absolute() && !dir.components().any(|c| matches!(c, Component::ParentDir)),
            "Invalid recorded folder"
        );
    }
    if let Some(b) = &summary.backup {
        separate(&summary.destination, b)?;
    }
    let dirs = [
        args.library.as_deref().map(current).transpose()?,
        args.backup.as_deref().map(current).transpose()?,
    ];
    ensure!(
        dirs[1].is_none() || recorded[1].is_some(),
        "This import has no backup"
    );
    if let [Some(a), Some(b)] = &dirs {
        separate(a, b)?;
    }

    // Multiple identical card files may refer to one library copy. Check it
    // once and require all references to agree before reading any media.
    let mut plan = BTreeMap::new();
    let mut counts = [[0usize; 2]; 2];
    let mut owners = Vec::new();
    for entry in &summary.entries {
        if stop() {
            return Err(ingest::stopped(
                "Verification stopped. No files were changed.",
            ));
        }
        let i = usize::from(!entry.dest.starts_with(&summary.destination));
        let relative = entry
            .dest
            .strip_prefix(recorded[i].context("Unknown destination")?)
            .context("Unknown destination")?;
        ensure!(
            !relative.as_os_str().is_empty()
                && relative
                    .components()
                    .all(|c| matches!(c, Component::Normal(_))),
            "Unsafe path in import summary"
        );
        #[cfg(windows)]
        ensure!(!utf(relative)?.contains(':'), "Unexpected stream name");
        ensure!(
            entry.sha256.len() == 64 && entry.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid SHA-256"
        );
        let sidecar = if let Some((_, owner)) = greycard_owner(relative) {
            ensure!(
                owner
                    .components()
                    .all(|s| !s.as_os_str().to_string_lossy().starts_with('.')),
                "Invalid Greycard folder"
            );
            owners.push((i, owner));
            true
        } else {
            ext(relative) == "xmp"
        };
        ensure!(
            photo(relative) || sidecar,
            "Unexpected file in import summary"
        );
        counts[i][usize::from(sidecar)] += 1;
        if let Some(previous) = plan.insert((i, relative), entry) {
            ensure!(
                previous.bytes == entry.bytes && previous.sha256 == entry.sha256,
                "Conflicting checksums for one file"
            );
        }
    }
    ensure!(
        counts[0] == [summary.files, summary.sidecars]
            && counts[1][0]
                == if summary.backup.is_some() {
                    summary.files
                } else {
                    0
                }
            && counts[1].iter().sum::<usize>() == summary.backed_up,
        "Missing image or sidecar records"
    );
    ensure!(
        owners
            .iter()
            .all(|(i, owner)| plan.contains_key(&(*i, owner.as_path()))),
        "Missing original for Greycard edit"
    );
    let anchors = dirs
        .iter()
        .flatten()
        .map(|dir| ingest::Anchor::open(dir))
        .collect::<Result<Vec<_>>>()?;
    let mut problems = BTreeMap::new();
    let mut verified = [0usize; 2];
    let mut failed = 0;
    let mut examples = String::new();
    let total = plan.keys().filter(|(i, _)| dirs[*i].is_some()).count();
    ingest::progress("Rechecking import", 0, total, 0);
    for (&(i, name), entry) in &plan {
        let Some(dir) = &dirs[i] else { continue };
        if stop() {
            if failed > 0 {
                anyhow::bail!(
                    "Verification stopped after {failed} file(s) failed verification.{examples}"
                );
            }
            return Err(ingest::stopped(format!(
                "Verified {} of {total} files. Run verification again for a full check.",
                verified.iter().sum::<usize>()
            )));
        }
        match check(dir, name, entry) {
            Ok(()) => verified[i] += 1,
            Err(e) => {
                failed += 1;
                if reviewing {
                    problems.insert((i, name), review::status(&e));
                }
                if failed <= 10 {
                    examples.push_str(&format!(
                        "\n{} · {:?} · {e}",
                        ["Library", "Backup"][i],
                        name
                    ));
                }
            }
        }
        ingest::progress(
            "Rechecking import",
            verified.iter().sum::<usize>() + failed,
            total,
            0,
        );
    }
    ensure!(
        anchors.iter().all(ingest::Anchor::current),
        "An import drive changed or disconnected. Reconnect it and check again."
    );
    let n = verified.iter().sum::<usize>();
    ensure!(
        reviewing || failed == 0,
        "{failed} file(s) failed verification. {n} matched. Showing up to 10 failures.{examples}"
    );
    ensure!(total > 0, "Select a library or backup to verify");
    let mut result = json!({"algorithm":"sha256","verified":n,"manifest":path});
    for (i, key) in ["library_verified", "backup_verified"].iter().enumerate() {
        if dirs[i].is_some() {
            result[key] = json!(verified[i]);
        }
    }
    if let Some(revision) = revision {
        let mut issues = review::issues(&summary, &problems, &dirs, &stop)?;
        if let [Some(library), Some(backup)] = &dirs {
            let recovery = restore::Recovery {
                library,
                backup,
                plan: &plan,
                anchors: &anchors,
                revision: &revision,
            };
            for issue in &mut issues {
                recovery.offer(issue)?;
            }
            if let Some(token) = &args.restore_edit {
                let index = issues
                    .iter()
                    .position(|i| i["restore_token"].as_str() == Some(token))
                    .context(
                        "This edit is no longer eligible for restore. Check the import again.",
                    )?;
                let issue = issues.remove(index);
                recovery.publish(&issue, &stop)?;
                result["restored_edit"] = issue["path"].clone();
                result["library_verified"] = json!(verified[0] + 1);
                result["verified"] = json!(n + 1);
            }
        }
        result["failed"] = json!(issues.len());
        result["has_backup"] = json!(recorded[1].is_some());
        result["issues"] = Value::Array(issues);
    }
    Ok(result)
}
