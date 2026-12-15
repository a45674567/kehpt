//! Preserve the exact bytes reviewed during export planning. A foreign editor
//! may finish saving between the scan, backup and publication of a packet.
use super::{existing_xmp, owned};
use crate::storage::*;
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) struct Sidecar {
    pub dest: PathBuf,
    original: Option<String>,
    pub backup: Option<PathBuf>,
}

impl Sidecar {
    /// None means the existing packet belongs to another application and must
    /// be left alone. Hash the same bytes used for recognition, before any writes.
    pub fn plan(photo: &Path, overwrite: bool) -> Result<Option<Self>> {
        let Some(dest) = existing_xmp(photo, false)? else {
            return Ok(Some(Self {
                dest: photo.with_extension("xmp"),
                original: None,
                backup: None,
            }));
        };
        const MAX_PACKET: u64 = 65536;
        let mut bytes = Vec::new();
        fs::File::open(&dest)?
            .take(MAX_PACKET + 1)
            .read_to_end(&mut bytes)?;
        let large = bytes.len() > MAX_PACKET as usize;
        let ours = !large
            && std::str::from_utf8(&bytes)
                .ok()
                .and_then(|s| owned(&s.replace("\r\n", "\n")))
                == Some(true);
        if !ours && !overwrite {
            return Ok(None);
        }
        let hash = if large {
            digest(&dest)?
        } else {
            format!("{:x}", Sha256::digest(&bytes))
        };
        let backup = if ours {
            None
        } else {
            let target = dest.with_file_name(format!("{}.kehpt-bak", file_name(&dest)?));
            Some(unique(&target, &hash)?)
        };
        Ok(Some(Self {
            dest,
            original: Some(hash),
            backup,
        }))
    }

    pub fn publish(&self, dir: &Path, photo: &Path, packet: &[u8]) -> Result<()> {
        let dest = within(dir, &self.dest)?;
        let tmp = stage(&dest, packet)?;
        if let Some(hash) = &self.original {
            if let Some(target) = &self.backup {
                copy_verified(&dest, &within(dir, target)?, hash)?;
            }
            // Do this after staging and backup, immediately before replacing.
            ensure!(
                existing_xmp(photo, false)?.as_ref() == Some(&dest) && digest(&dest)? == *hash,
                "Sidecar changed during export: {}. Review it before retrying.",
                dest.display()
            );
            tmp.persist(&dest)?;
        } else {
            ensure!(
                existing_xmp(photo, false)?.is_none(),
                "A sidecar appeared during export: {}",
                dest.display()
            );
            tmp.persist_noclobber(&dest)
                .context("Cannot create new sidecar")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_sidecar_cannot_be_overwritten_by_an_older_plan() {
        let t = tempfile::tempdir().unwrap();
        let dir = root(t.path()).unwrap();
        let photo = dir.join("shoot.jpg");
        let plan = Sidecar::plan(&photo, true).unwrap().unwrap();
        let other = photo.with_extension("XMP");
        fs::write(&other, "late edits").unwrap();
        assert!(plan.publish(&dir, &photo, b"new").is_err());
        assert_eq!(fs::read(&other).unwrap(), b"late edits");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[test]
    fn recheck_owned_and_foreign_packets_even_when_length_is_unchanged() {
        let t = tempfile::tempdir().unwrap();
        let dir = root(t.path()).unwrap();
        let photo = dir.join("shoot.jpg");
        let path = photo.with_extension("xmp");
        for overwrite in [false, true] {
            let old = if overwrite {
                "foreign".into()
            } else {
                super::super::xmp(4, "Green", 1, "keeper", None, "0.5.0rc1")
            };
            fs::write(&path, &old).unwrap();
            let plan = Sidecar::plan(&photo, overwrite).unwrap().unwrap();
            assert_eq!(plan.backup.is_some(), overwrite);
            let modified = "x".repeat(old.len());
            fs::write(&path, &modified).unwrap();
            assert!(plan.publish(&dir, &photo, b"replacement").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), modified);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
    }
}
