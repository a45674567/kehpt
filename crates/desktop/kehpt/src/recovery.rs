//! Verify originals before changing project or catalogue paths. Never use a
//! stored absolute path to read from a location the user did not select.
pub mod renamed;
use crate::{edit, library::drive as identity, photo, storage::*, transfer};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn key(id: i64) -> String {
    format!("native:sha256:{id}")
}

pub fn check(conn: &Connection, id: i64, path: &Path, hash: &str) -> Result<bool> {
    let stored = meta(conn, &key(id))?;
    let edit = meta(conn, &edit::key(id))?;
    ensure!(
        (stored.is_null() || stored == hash) && (edit.is_null() || edit["sha256"] == hash),
        "Original changed at {}. Restore the original photo before continuing.",
        path.display()
    );
    Ok(!stored.is_null() || !edit.is_null())
}

pub(crate) fn existing(dir: &Path, catalog: bool, dry: bool) -> Result<Connection> {
    let db = database_path(dir, catalog)?;
    ensure!(db.is_file(), "Missing database at {}", db.display());
    let flags = if dry {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let conn = Connection::open_with_flags(db, flags)?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")?;
    Ok(conn)
}

fn begin(conn: &mut Connection, dry: bool) -> Result<Transaction<'_>> {
    let mode = if dry {
        TransactionBehavior::Deferred
    } else {
        TransactionBehavior::Immediate
    };
    conn.transaction_with_behavior(mode)
        .context("Close other Kehpt sessions before moving files")
}

// The immediate writer lock excludes concurrent changes. A separate reader
// includes committed WAL pages without backing up this transaction's writes.
fn backup(dir: &Path, catalog: bool, _writer: &Transaction<'_>) -> Result<PathBuf> {
    let source = existing(dir, catalog, true)?;
    let temp = tempfile::NamedTempFile::new_in(dir)?.into_temp_path();
    source.backup(rusqlite::MAIN_DB, &temp, None)?;
    {
        let copy = Connection::open(&temp)?;
        copy.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA journal_mode=DELETE;")?;
        let ok: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        ensure!(
            ok == "ok" && !copy.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "Backup integrity check failed"
        );
    }
    fs::OpenOptions::new().write(true).open(&temp)?.sync_all()?;
    let label = if catalog { "catalog" } else { "project" };
    let path = dir.join(format!(
        ".kehpt-{label}-{}.bak",
        uuid::Uuid::new_v4().simple()
    ));
    publish_new(temp, &path)?;
    Ok(path)
}

struct Original {
    id: i64,
    path: PathBuf,
    stamp: (u64, i64),
    hash: String,
}
impl Original {
    fn read(id: i64, path: PathBuf, size: &Value) -> Result<Self> {
        ensure!(path.is_file(), "Missing original at {}", path.display());
        let stamp = stamp(&path)?;
        ensure!(
            size.is_null() || *size == stamp.0,
            "File size changed at {}",
            path.display()
        );
        let hash = digest(&path)?;
        Ok(Self {
            id,
            path,
            stamp,
            hash,
        })
    }
    fn unchanged(&self) -> Result<()> {
        ensure!(
            !self.path.is_symlink() && stamp(&self.path)? == self.stamp,
            "File changed during verification at {}",
            self.path.display()
        );
        Ok(())
    }
}

// Include only the links being reviewed. Changing an unrelated rating or
// copying a file again with a different timestamp needn't invalidate a move.
fn verify_plan(
    rows: Vec<Value>,
    scope: impl serde::Serialize,
    expected: Option<&str>,
    mut read: impl FnMut(&Value) -> Result<Original>,
) -> Result<(Vec<Original>, String)> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&scope)?);
    let mut plan = Vec::with_capacity(rows.len());
    let stop = transfer::stop_token();
    let mut bytes = 0u64;
    let total = rows.len();
    transfer::progress("Verifying originals", 0, total, 0);
    for row in rows {
        if stop() {
            return Err(transfer::stopped("Verification stopped. No links changed."));
        }
        let file = read(&row)?;
        hash.update(serde_json::to_vec(&(file.id, &file.path, &file.hash))?);
        bytes = bytes.saturating_add(file.stamp.0);
        plan.push(file);
        transfer::progress("Verifying originals", plan.len(), total, bytes);
    }
    if stop() {
        return Err(transfer::stopped("Verification stopped. No links changed."));
    }
    let token = format!("{:x}", hash.finalize());
    ensure!(
        expected.is_none_or(|v| v == token),
        "The locations or files changed since review. Check the new location again."
    );
    Ok((plan, token))
}

pub fn project(dir: &Path, relink: bool, dry: bool, expected: Option<&str>) -> Result<Value> {
    let dir = root(dir)?;
    let mut conn = existing(&dir, false, dry)?;
    let tx = begin(&mut conn, dry)?;
    let old = meta(&tx, "directory")?;
    let previous = if relink {
        let p = Path::new(old.as_str().context(
            "Missing original shoot folder. Verify the project at its original path first.",
        )?);
        ensure!(
            p.is_absolute() && p != dir,
            "Project has no different absolute shoot folder to relink"
        );
        p
    } else {
        &dir
    };
    let mut new = 0;
    let originals = rows(&tx, "SELECT id,path,size_bytes FROM images ORDER BY id", [])?;
    let (plan, token) = verify_plan(
        originals,
        ("shoot", relink, previous, &dir),
        expected,
        |row| {
            let path = Path::new(text(&row["path"]));
            let rel = path.strip_prefix(previous).context(
                "Photo outside the recorded shoot folder. Use relink after moving a verified project.",
            )?;
            let path = within(&dir, &dir.join(rel))?;
            ensure!(
                photo::photo(&path),
                "Unsupported original at {}",
                path.display()
            );
            let file = Original::read(int(&row["id"]), path, &row["size_bytes"])?;
            let known = check(&tx, file.id, &file.path, &file.hash)?;
            ensure!(
                !relink || known,
                "No previous checksum for {}. Verify at the original location before moving the shoot.",
                file.path.display()
            );
            if !known {
                new += 1;
            }
            Ok(file)
        },
    )?;
    ensure!(!plan.is_empty(), "Empty project");
    let mut snapshot = None;
    if !dry {
        if relink {
            transfer::progress("Backing up project", 0, 0, 0);
            snapshot = Some(backup(&dir, false, &tx)?);
        }
        for (i, file) in plan.iter().enumerate() {
            if relink {
                transfer::progress("Rebuilding previews", i, plan.len(), 0);
                let preview = photo::thumbnail(
                    &file.path,
                    &dir.join(".kehpt_previews"),
                    1024,
                    Some(&file.hash),
                )?;
                tx.execute(
                    "UPDATE images SET path=?,preview_path=? WHERE id=?",
                    params![utf(&file.path)?, utf(&preview)?, file.id],
                )?;
                tx.execute(
                    "DELETE FROM project_meta WHERE key=?",
                    [format!("native:score:{}", file.id)],
                )?;
            }
            set_meta(&tx, &key(file.id), &json!(file.hash))?;
        }
        transfer::progress("Saving project", 0, 0, 0);
        set_meta(&tx, "directory", &json!(dir))?;
    }
    for file in &plan {
        file.unchanged()?;
    }
    tx.commit()?;
    Ok(
        json!({"planToken":token,"files":plan.len(),"new_checksums":new,"previous":previous,"directory":dir,"backup":snapshot,"relinked":relink&&!dry,"dry_run":dry}),
    )
}

pub fn drive(
    conn: &mut Connection,
    dir: &Path,
    name: &str,
    folder: &Path,
    dry: bool,
    expected: Option<&str>,
) -> Result<Value> {
    let dir = root(dir)?;
    let folder = root(folder)?;
    transfer::separate(&dir, &folder)?;
    let tx = begin(conn, dry)?;
    let (drive, previous): (i64, String) = tx
        .query_row("SELECT id,root FROM drives WHERE name=?", [name], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .context("Unknown drive")?;
    let source = transfer::Anchor::open(&folder)?;
    let current = identity::fingerprint(&source)?;
    let recorded = identity::recorded(&tx, drive)?;
    ensure!(
        previous != utf(&folder)? || recorded.as_ref() != Some(&current),
        "Drive already points to that folder"
    );
    ensure!(
        !tx.prepare("SELECT 1 FROM drives WHERE root=? AND id<>?")?
            .exists(params![utf(&folder)?, drive])?,
        "Folder already belongs to another drive"
    );
    let offline: usize = tx.query_row(
        "SELECT count(*) FROM assets WHERE drive=? AND present IS NOT 1",
        [drive],
        |r| r.get(0),
    )?;
    let originals = rows(
        &tx,
        "SELECT id,path,size,digest FROM assets WHERE drive=? AND present=1 ORDER BY id",
        [drive],
    )?;
    let (plan, token) = verify_plan(
        originals,
        (
            "drive", &dir, drive, name, &previous, &folder, offline, &recorded, &current,
        ),
        expected,
        |row| {
            let rel = Path::new(text(&row["path"]));
            ensure!(rel.is_relative(), "Invalid asset path");
            let hash = row["digest"]
                .as_str()
                .context("Deep scan the drive before changing its location")?;
            let file = Original::read(
                int(&row["id"]),
                within(&folder, &folder.join(rel))?,
                &row["size"],
            )?;
            ensure!(
                file.hash == hash,
                "Content mismatch at {}",
                file.path.display()
            );
            Ok(file)
        },
    )?;
    ensure!(!plan.is_empty(), "No indexed files to verify");
    ensure!(source.current(), "Drive changed. Check the location again.");
    let mut snapshot = None;
    if !dry {
        transfer::progress("Backing up catalogue", 0, 0, 0);
        snapshot = Some(backup(&dir, true, &tx)?);
        transfer::progress("Updating links", 0, 0, 0);
        for file in &plan {
            tx.execute(
                "UPDATE assets SET mtime=? WHERE id=?",
                params![file.stamp.1, file.id],
            )?;
        }
        tx.execute(
            "UPDATE drives SET root=? WHERE id=?",
            params![utf(&folder)?, drive],
        )?;
    }
    for file in &plan {
        file.unchanged()?;
    }
    if !dry {
        identity::remember(&tx, drive, &source, &current)?;
    }
    tx.commit()?;
    Ok(
        json!({"planToken":token,"offline":offline,"drive":name,"files":plan.len(),"previous":previous,"directory":folder,"backup":snapshot,"relinked":!dry,"dry_run":dry}),
    )
}
