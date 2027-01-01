//! Detect a different folder mounted at a known path without writing to the drive.
//! Directory IDs are change signals. Only a verified reconnect can establish
//! that a replacement holds the originals from a previous deep scan.
use crate::transfer::Anchor;
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};

pub(crate) fn fingerprint(source: &Anchor<'_>) -> Result<String> {
    let file = source.directory();
    let meta = file.metadata()?;
    let created = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    #[cfg(unix)]
    let (volume, folder) = {
        use std::os::unix::fs::MetadataExt;
        // Device numbers can change on remount. Prefer a filesystem ID
        // on Linux and a stable creation time on macOS when available.
        #[cfg(target_os = "linux")]
        let volume = rustix::fs::fstatvfs(file)
            .ok()
            .map(|s| s.f_fsid)
            .filter(|&id| id != 0)
            .unwrap_or(meta.dev());
        #[cfg(not(target_os = "linux"))]
        let volume = if created.is_some() { 0 } else { meta.dev() };
        (volume, meta.ino())
    };
    #[cfg(windows)]
    let (volume, folder) = {
        let info = winapi_util::file::information(file)?;
        (info.volume_serial_number(), info.file_index())
    };
    let key = serde_json::to_vec(&(std::env::consts::OS, volume, folder, created))?;
    Ok(format!("{:x}", Sha256::digest(key)))
}

pub(crate) fn recorded(db: &Connection, drive: i64) -> Result<Option<String>> {
    // Read-only move checks must work with catalogues created before this table.
    if !db
        .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='drive_identity'")?
        .exists([])?
    {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT identity FROM drive_identity WHERE drive=?",
            [drive],
            |row| row.get(0),
        )
        .optional()?)
}

pub(super) fn check_scan(db: &Connection, drive: i64, current: &str) -> Result<bool> {
    let Some(saved) = recorded(db, drive)? else {
        return Ok(false);
    };
    if saved != current {
        let deep: bool = db.query_row(
            "SELECT depth IS 'deep' FROM drives WHERE id=?",
            [drive],
            |row| row.get(0),
        )?;
        let next = if deep {
            "For a restored copy, choose Reconnect → Library drive and verify this location."
        } else {
            "To index another drive, use a different location and catalogue name."
        };
        anyhow::bail!("A different folder is at this previously populated location. The last scan is unchanged. Attach the original drive. {next}");
    }
    Ok(true)
}

pub(crate) fn remember(
    tx: &Transaction<'_>,
    drive: i64,
    source: &Anchor<'_>,
    id: &str,
) -> Result<()> {
    ensure!(
        source.current() && fingerprint(source)? == id,
        "The drive changed during verification. Check the location again."
    );
    // Keep the old drives table intact for older clients. Both scan and
    // reconnect may be the first writer to upgrade a legacy catalogue.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS drive_identity (
        drive INTEGER PRIMARY KEY REFERENCES drives(id) ON DELETE CASCADE,
        identity TEXT NOT NULL CHECK(length(identity)=64))",
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO drive_identity(drive,identity) VALUES(?,?)",
        params![drive, id],
    )?;
    Ok(())
}
