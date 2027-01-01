//! Restore a single absent edit selected from a two-drive review. No user
//! path is accepted as a write target. The summary must be a trusted copy.
use super::*;

pub(super) struct Recovery<'a> {
    pub library: &'a Path,
    pub backup: &'a Path,
    pub plan: &'a BTreeMap<(usize, &'a Path), &'a Entry>,
    pub anchors: &'a [ingest::Anchor<'a>],
    pub revision: &'a [u8],
}

fn path(row: &Value) -> &Path {
    Path::new(text(&row["path"]))
}

fn visible(path: &Path) -> bool {
    path.components()
        .all(|c| !c.as_os_str().to_string_lossy().starts_with('.'))
}

fn compatible(a: &Path, b: &Path) -> bool {
    match (greycard_owner(a), greycard_owner(b)) {
        (Some((role, photo)), Some((other, original))) => {
            role == other && visible(&photo) && visible(&original) && ext(&photo) == ext(&original)
        }
        (None, None) => visible(a) && visible(b) && ext(a) == "xmp" && ext(b) == "xmp",
        _ => false,
    }
}

impl Recovery<'_> {
    pub fn offer(&self, issue: &mut Value) -> Result<()> {
        let copies = issue["copies"].as_array().context("Missing copies")?;
        let owners = issue["photos"].as_array().context("Missing originals")?;
        if issue["location"] != "library"
            || issue["status"] != "missing"
            || issue["kind"] == "photo"
            || copies.len() != 1
            || copies[0]["status"] != "verified"
            || !compatible(path(issue), path(&copies[0]))
            || owners.is_empty()
            || owners.len() > 2
            || owners.iter().any(|p| p["status"] != "verified")
        {
            return Ok(());
        }
        if owners.len() == 2 && !owners.iter().any(|p| raw_photo(path(p))) {
            return Ok(());
        }
        if owners.len() == 2
            && !owners
                .iter()
                .any(|p| matches!(ext(path(p)).as_str(), "jpg" | "jpeg"))
        {
            return Ok(());
        }
        let mut hash = Sha256::new();
        hash.update(b"kehpt.restore-import-edit/1");
        hash.update(self.revision);
        serde_json::to_writer(&mut hash, &(self.library, self.backup, &*issue))?;
        issue["restore_token"] = json!(format!("{:x}", hash.finalize()));
        Ok(())
    }

    fn drives(&self) -> Result<()> {
        ensure!(
            self.anchors.iter().all(ingest::Anchor::current),
            "A drive changed during restore. Reconnect it and check the import again."
        );
        Ok(())
    }

    pub fn publish(&self, issue: &Value, stop: &impl Fn() -> bool) -> Result<()> {
        let edit = path(issue);
        let copy = path(&issue["copies"][0]);
        let owners = issue["photos"]
            .as_array()
            .context("Missing photo records")?;
        let entry = self.plan.get(&(0, edit)).context("Missing edit record")?;
        let backup = self.plan.get(&(1, copy)).context("Missing backup record")?;
        ensure!(
            entry.sha256 == backup.sha256 && entry.bytes == backup.bytes,
            "Edit backup does not match"
        );
        let cancel = || -> Result<()> {
            if stop() {
                return Err(ingest::stopped("Restore stopped before writing the edit."));
            }
            self.drives()
        };
        cancel()?;
        let source = within(self.backup, &self.backup.join(copy))?;
        let target = within(self.library, &self.library.join(edit))?;
        let folder = target.parent().context("Missing edit folder")?;
        let original_dir = path(&owners[0]).parent().context("Missing photo folder")?;
        let dir = self.library.join(original_dir);
        let pinned = ingest::Anchor::open(&dir)?;
        check_names(&dir, &target, owners)?;
        if !folder.try_exists()? {
            ensure!(
                folder.parent() == Some(dir.as_path())
                    && folder.file_name().is_some_and(|s| s == ".greycard"),
                "Missing library folder"
            );
            fs::create_dir(folder)?;
        }
        let edits = ingest::Anchor::open(folder)?;
        ingest::progress("Checking the backup edit", 0, 1, 0);
        let mut staged = tempfile::NamedTempFile::new_in(folder)?;
        let n = std::io::copy(
            &mut fs::File::open(&source)?.take(entry.bytes.saturating_add(1)),
            &mut staged,
        )?;
        staged.as_file().sync_all()?;
        ensure!(
            n == entry.bytes && digest(staged.path())? == entry.sha256,
            "Backup edit changed"
        );
        for owner in owners {
            cancel()?;
            let p = path(owner);
            check(
                self.library,
                p,
                self.plan.get(&(0, p)).context("Unrecorded photo")?,
            )
            .context("An original changed before restore")?;
        }
        check(self.backup, copy, backup).context("The backup edit changed before restore")?;
        within(self.library, &target)?;
        check_names(&dir, &target, owners)?;
        cancel()?;
        ensure!(
            pinned.current() && edits.current(),
            "The destination folder changed"
        );
        publish_new(staged.into_temp_path(), &target)?;
        self.drives()?;
        check(self.library, edit, entry)
            .context("Edit written but verification failed. Check the library.")?;
        Ok(())
    }
}

// New photos and case variants are outside the summary. A restored stem
// XMP must never silently attach to an extra original in the same folder.
fn check_names(dir: &Path, target: &Path, owners: &[Value]) -> Result<()> {
    let name = file_name(target)?.to_lowercase();
    let parent = target.parent().context("Missing edit folder")?;
    if parent.try_exists()? {
        for child in fs::read_dir(parent)? {
            ensure!(
                child?.file_name().to_string_lossy().to_lowercase() != name,
                "An edit already uses this name. Existing files are protected."
            );
        }
    }
    if ext(target) == "xmp" {
        for child in fs::read_dir(dir)? {
            let p = child?.path();
            if photo(&p) && !owners.iter().any(|o| path(o).file_name() == p.file_name()) {
                for full in [false, true] {
                    ensure!(
                        file_name(&xmp_name(&p, full, "xmp")?)?.to_lowercase() != name,
                        "Another photo could use this XMP. Review the files together."
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_or_new_edit_during_staging_cannot_replace_destination() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = root(temp.path())?;
        let library = base.join("library");
        let backup = base.join("backup");
        fs::create_dir(&library)?;
        fs::create_dir(&backup)?;
        let photo = Path::new("picture.jpg");
        let name = Path::new("picture.xmp");
        let destination = library.join(name);
        fs::write(library.join(photo), b"photo")?;
        fs::write(backup.join(name), b"backup")?;
        let record = |dest: PathBuf| -> Result<Entry> {
            Ok(Entry {
                bytes: dest.metadata()?.len(),
                sha256: digest(&dest)?,
                source: None,
                dest,
                copied: true,
            })
        };
        let original = record(library.join(photo))?;
        let sidecar = record(backup.join(name))?;
        let plan = BTreeMap::from([
            ((0, photo), &original),
            ((0, name), &sidecar),
            ((1, name), &sidecar),
        ]);
        let anchors = [
            ingest::Anchor::open(&library)?,
            ingest::Anchor::open(&backup)?,
        ];
        let recovery = Recovery {
            plan: &plan,
            library: &library,
            backup: &backup,
            revision: b"test",
            anchors: &anchors,
        };
        let issue = json!({"path":name,"photos":[{"path":photo}],"copies":[{"path":name}]});
        let staged = || fs::read_dir(&library).unwrap().count() > 1;
        let err = recovery.publish(&issue, &staged).unwrap_err();
        assert!(err.to_string().contains("Restore stopped"));
        assert!(!destination.exists() && !staged());
        let err = recovery
            .publish(&issue, &|| {
                if staged() && !destination.exists() {
                    fs::write(&destination, b"another editor").unwrap();
                }
                false
            })
            .unwrap_err();
        assert!(err.to_string().contains("already uses this name"));
        assert_eq!(fs::read(destination)?, b"another editor");
        assert_eq!(fs::read(backup.join(name))?, b"backup");
        Ok(())
    }
}
