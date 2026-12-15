//! User-scoped installation into an explicit directory, with verified rollback.
//! Every activated executable has a retained, content-addressed copy.
use crate::storage::*;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;

fn validate(hash: &str) -> Result<()> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid executable digest"
    );
    Ok(())
}
fn activate(src: &Path, dir: &Path, expected: Option<&str>, rollback: bool) -> Result<Value> {
    let dir = destination(dir)?;
    let versions = within(&dir, &dir.join(".kehpt-versions"))?;
    let manifest = within(&dir, &versions.join("installed.json"))?;
    let target = within(
        &dir,
        &dir.join(if cfg!(windows) { "kehpt.exe" } else { "kehpt" }),
    )?;
    let old = if manifest.is_file() {
        read_json(&manifest, 4096)?
    } else {
        Value::Null
    };
    let current = if target.try_exists()? {
        let hash = digest(&target)?;
        ensure!(
            old["active"] == hash || old["previous"] == hash,
            "This executable is unmanaged or changed. Choose a different folder."
        );
        ensure!(
            digest(&within(&dir, &versions.join(&hash))?)? == hash,
            "Previous package is damaged"
        );
        Some(hash)
    } else {
        None
    };
    let hash = if rollback {
        ensure!(current.is_some(), "No installed executable");
        text(&old["previous"]).to_string()
    } else {
        digest(src)?
    };
    validate(&hash).context("No valid version available")?;
    if let Some(expected) = expected {
        ensure!(
            hash.eq_ignore_ascii_case(expected),
            "Installer SHA-256 mismatch"
        );
    }
    if current.as_deref() == Some(hash.as_str()) {
        return Ok(json!({"path":target,"sha256":hash,"changed":false}));
    }
    let archive = within(&dir, &versions.join(&hash))?;
    if !rollback {
        copy_verified(src, &archive, &hash)?;
    }
    ensure!(digest(&archive)? == hash, "Damaged installation archive");
    let mut temp = NamedTempFile::new_in(&dir)?;
    std::io::copy(&mut fs::File::open(&archive)?, &mut temp)?;
    temp.flush()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    temp.as_file().sync_all()?;
    ensure!(
        digest(temp.path())? == hash,
        "Staged executable digest mismatch"
    );
    // Record both valid states before the atomic switch. If an interrupted
    // update leaves the old executable in place it remains recognizable.
    write_json(
        &manifest,
        &json!({"active":hash,"previous":current}),
        !old.is_null(),
    )?;
    if let Some(prior) = current {
        ensure!(
            digest(&target)? == prior,
            "Installed executable changed during update"
        );
        temp.persist(&target)?;
    } else {
        publish_new(temp.into_temp_path(), &target)?;
    }
    ensure!(
        digest(&target)? == hash,
        "Installed executable verification failed"
    );
    Ok(json!({"path":target,"sha256":hash,"changed":true,"rollback":rollback}))
}
pub fn run(dir: &Path, expected: Option<&str>, rollback: bool) -> Result<Value> {
    activate(&std::env::current_exe()?, dir, expected, rollback)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrade_rollback_and_tamper_checks() -> Result<()> {
        let t = tempfile::tempdir()?;
        let p = t.path().join("installer");
        let folder = t.path().join("bin");
        fs::write(&p, b"first")?;
        assert!(activate(&p, &folder, Some("wrong"), false).is_err());
        let first = activate(&p, &folder, None, false)?;
        fs::write(&p, b"second")?;
        let second = activate(&p, &folder, None, false)?;
        assert_ne!(first["sha256"], second["sha256"]);
        let previous = activate(&p, &folder, None, true)?;
        assert_eq!(first["sha256"], previous["sha256"]);
        let path = Path::new(text(&first["path"]));
        fs::write(path, b"local changes")?;
        assert!(activate(&p, &folder, None, false).is_err());
        assert_eq!(fs::read(path)?, b"local changes");
        Ok(())
    }
}
