//! The checkpoint identifies the files in a paused copy independently of
//! drive letters and mount points. Nothing here needs an open Lightroom DB.
use super::*;

pub(super) fn inventory(
    files: &[Original<'_>],
    extra: &[(PathBuf, PathBuf, String)],
    meta: &Path,
) -> Result<Value> {
    let mut originals = Sha256::new();
    let mut companions = Sha256::new();
    // Classic sorts by catalog target. Hash JSON tuples, keeping boundaries
    // between paths and digests unambiguous even with unusual filenames.
    for item in files {
        originals.update(serde_json::to_vec(&(
            &item.photo.target,
            &item.location,
            &item.digest,
        ))?);
        let parent = item
            .photo
            .path
            .parent()
            .context("Missing original folder")?;
        for (file, digest) in &item.companions {
            companions.update(serde_json::to_vec(&(
                &item.photo.target,
                file.strip_prefix(parent)?,
                digest,
            ))?);
        }
    }
    // A preset's output path includes both its contents' digest and the
    // path within its source folder. Preserve duplicates across sources.
    let mut presets = extra
        .iter()
        .map(|(_, dest, _)| dest.strip_prefix(meta))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    presets.sort();
    Ok(json!({
        "originals": format!("{:x}", originals.finalize()),
        "companions": format!("{:x}", companions.finalize()),
        "presets": hash(&serde_json::to_vec(&presets)?),
    }))
}

pub(super) fn issues(previous: &Value, signature: &str, current: &Value) -> Vec<&'static str> {
    let mut issues = Vec::new();
    if previous["signature"] != signature {
        issues.push("The Lightroom catalog changed. Open the copied project and review a refresh from Lightroom.");
    }
    let checkpoint = &previous["inventory"];
    if !checkpoint.is_object() {
        issues.push("This older copy has no file checks to resume from. Open the project and review a refresh from Lightroom.");
        return issues;
    }
    for (key, message) in [
        ("originals","The set of originals or their contents changed. Reconnect the same photos and check again."),
        ("companions","An XMP or Greycard companion changed. Restore the original companion files and check again."),
        ("presets","The presets or profiles changed. Use the same preset folders and files as before."),
    ] {
        if checkpoint[key] != current[key] {
            issues.push(message);
        }
    }
    issues
}
