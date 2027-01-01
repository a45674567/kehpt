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

// A removable volume can leave a writable directory behind at the same
// path. Hold the published checkpoint open and verify it between writes.
pub(super) struct Active<'a> {
    dir: &'a Path,
    info: &'a Path,
    handle: same_file::Handle,
}

impl<'a> Active<'a> {
    pub(super) fn saved(dir: &'a Path, info: &'a Path) -> Result<Self> {
        let handle = same_file::Handle::from_path(within(dir, info)?)?;
        if std::env::var_os("KEHPT_IMPORT_PROGRESS").is_some() {
            eprintln!(
                "KEHPT_PROGRESS {}",
                json!({"stage":"Preparing verified copy","done":0,"total":0,"bytes":0,"checkpoint":true})
            );
        }
        Ok(Self { dir, info, handle })
    }

    pub(super) fn check(&self) -> Result<()> {
        let path = within(self.dir, self.info)?;
        ensure!(
            !self.dir.is_symlink() && same_file::Handle::from_path(path).is_ok_and(|file| file == self.handle),
            "The project drive disconnected or its checkpoint changed. Reconnect the original drive and check the copy again."
        );
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn another_drive_at_the_same_path_cannot_receive_the_rest_of_the_copy() -> Result<()> {
        let root = tempfile::tempdir()?;
        let drive = root.path().join("Drive");
        let away = root.path().join("Away");
        let info = drive.join(".kehpt/project.json");
        fs::create_dir_all(info.parent().unwrap())?;
        fs::write(&info, b"checkpoint")?;
        let active = Active::saved(&drive, &info)?;
        active.check()?;
        fs::rename(&drive, &away)?;
        assert!(active.check().is_err());
        fs::create_dir_all(info.parent().unwrap())?;
        fs::write(&info, b"checkpoint")?;
        assert!(active.check().is_err());
        fs::rename(&drive, root.path().join("Replacement"))?;
        fs::rename(&away, &drive)?;
        active.check()
    }
}
