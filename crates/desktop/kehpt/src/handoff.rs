//! Session-bound external editor. Only the desktop or CLI can select the
//! application and handoff folder. The browser supplies a project image ID.
use crate::{edit, photo, storage::*};
use anyhow::{ensure, Context, Result};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub struct Editor {
    program: PathBuf,
    copies: Option<PathBuf>,
}
impl Editor {
    pub fn new(project: &Path, program: &Path, copies: Option<&Path>) -> Result<Self> {
        let program = absolute(program)?;
        ensure!(
            program.is_file()
                || (cfg!(target_os = "macos") && program.is_dir() && photo::ext(&program) == "app"),
            "Select an executable or macOS application"
        );
        #[cfg(windows)]
        ensure!(
            photo::ext(&program) == "exe",
            "Choose an editor executable (.exe)"
        );
        #[cfg(unix)]
        if program.is_file() {
            use std::os::unix::fs::PermissionsExt;
            ensure!(
                program.metadata()?.permissions().mode() & 0o111 != 0,
                "Choose an executable editor application"
            );
        }
        let copies = copies.map(root).transpose()?;
        if let Some(dir) = &copies {
            ensure!(
                !dir.starts_with(project),
                "Choose an editor output folder outside the shoot"
            );
        }
        Ok(Self { program, copies })
    }
    pub fn label(&self) -> &'static str {
        if self.copies.is_some() {
            "Open JPEG copy in editor"
        } else {
            "Open original in editor"
        }
    }
    pub fn open(&self, dir: &Path, conn: &Connection, id: i64) -> Result<()> {
        let original = edit::original(dir, conn, id)?;
        let hash = digest(&original)?;
        crate::recovery::check(conn, id, &original, &hash)?;
        ensure!(
            absolute(&self.program)? == self.program,
            "Editor path changed. Restart Review."
        );
        let document = if let Some(output) = &self.copies {
            let record = meta(conn, &edit::key(id))?;
            let settings = if record.is_null() {
                edit::defaults()
            } else {
                ensure!(
                    record["sha256"] == hash,
                    "Saved edits refer to a different original"
                );
                edit::validate(&record["settings"])?
            };
            let mut image = photo::decode(&original)?;
            crate::retouch::apply(&mut image, &crate::retouch::read(&record)?);
            crate::retouch::backdrop::apply(
                &mut image,
                crate::retouch::backdrop::read(&record)?,
                false,
            )?;
            crate::retouch::gradient::apply(
                &mut image,
                &crate::retouch::gradient::read(&record)?,
                None,
            )?;
            edit::render(&mut image, &settings, None)?;
            let jpeg = photo::delivery_jpeg(&image)?;
            ensure!(
                digest(&original)? == hash && meta(conn, &edit::key(id))? == record,
                "Original or edits changed during rendering. Retry from Review."
            );
            ensure!(
                root(output)? == *output,
                "Editor folder changed. Restart Review."
            );
            let path = output.join(format!(
                "photo-{id:06}-{}.jpg",
                uuid::Uuid::new_v4().simple()
            ));
            atomic(&path, &jpeg, false)?;
            path
        } else {
            original
        };
        self.launch(&document)
    }

    /// Native handoff only accepts the new copy that the engine just
    /// published into the folder chosen for this operation.
    pub(crate) fn open_copy(&self, file: &Path) -> Result<()> {
        let folder = self.copies.as_ref().context("Select a copy folder")?;
        ensure!(
            file.is_file()
                && !file.is_symlink()
                && absolute(file)?.parent() == Some(folder.as_path()),
            "The editor copy moved. Open it manually."
        );
        self.launch(file)
    }

    fn launch(&self, document: &Path) -> Result<()> {
        ensure!(
            absolute(&self.program)? == self.program,
            "Editor path changed. Choose the editor again."
        );
        let mut launch = if cfg!(target_os = "macos") && self.program.is_dir() {
            let mut cmd = Command::new("/usr/bin/open");
            cmd.arg("-a").arg(&self.program);
            cmd
        } else {
            Command::new(&self.program)
        };
        let mut child = launch
            .arg(document)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Unable to start editor. Check the application and folder.")?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}
