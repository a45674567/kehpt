//! Rebuild from checked packages and an explicit metadata allowlist. A raw
//! SQLite copy would silently transfer active credentials and private drafts.
use crate::{
    files,
    vault::{Vault, audit},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params, params_from_iter, types::Value as SqlValue};
use serde_json::{Value, json};
use std::{path::Path, process::Command};

const TABLES: &[&str] = &[
    "pull_rates",
    "pull_usage",
    "review_drives",
    "review_policy",
    "heads",
    "assets",
    "spans",
    "tag_reviews",
    "views",
    "notes",
    "attachments",
    "audit",
    "edits",
];

pub fn create(v: &Vault, output: &Path) -> Result<Value> {
    let dest = files::external(&v.root, output)?;
    let target = Vault::open(&dest)?;
    let _lock = v.exclusive()?;
    let source = v.db.unchecked_transaction()?;
    let mut stmt = source.prepare("SELECT rev,seal,created FROM revisions ORDER BY rowid")?;
    let mut revisions = stmt.query([])?;
    while let Some(row) = revisions.next()? {
        let rev: String = row.get(0)?;
        v.verify(&rev)?;
        target.publish(&v.folder(&rev)?.join("Project.ml"), None, false)?;
        target.verify(&rev)?;
        target.db.execute(
            "UPDATE revisions SET created=? WHERE rev=? AND seal=?",
            params![row.get::<_, i64>(2)?, rev, row.get::<_, String>(1)?],
        )?;
    }
    drop(revisions);
    drop(stmt);
    let db = target.transaction()?;
    for table in TABLES {
        copy_table(&source, &db, table)?;
    }
    audit(
        &db,
        "operator",
        "restored",
        &json!({"sessions":0,"grants":0}),
    )?;
    db.commit()?;
    source.commit()?;
    let history = target.history()?;
    files::write_new(
        &dest.join("backup.complete"),
        &serde_json::to_vec(&history)?,
    )?;
    Ok(
        json!({"verifiedRevisions":history.as_array().context("Invalid history")?.len(),"reindexRequired":true}),
    )
}

fn copy_table(src: &Connection, out: &Connection, table: &str) -> Result<()> {
    let filter = if table == "edits" {
        " WHERE state IN ('current','conflict')"
    } else {
        ""
    };
    let mut read = src.prepare(&format!("SELECT * FROM {table}{filter}"))?;
    let n = read.column_count();
    let marks = vec!["?"; n].join(",");
    out.execute(&format!("DELETE FROM {table}"), [])?;
    let mut write = out.prepare(&format!("INSERT INTO {table} VALUES({marks})"))?;
    let mut rows = read.query([])?;
    while let Some(row) = rows.next()? {
        if table == "attachments" {
            let content = row.get_ref("data")?.as_blob()?;
            ensure!(
                files::sha(content) == row.get_ref("digest")?.as_str()?,
                "Attachment verification failed"
            );
        }
        let mut fields = (0..n)
            .map(|i| row.get::<_, SqlValue>(i))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if table == "assets" {
            let mut info: Value = serde_json::from_str(row.get_ref("info")?.as_str()?)?;
            info.as_object_mut()
                .context("Invalid asset metadata")?
                .remove("render");
            fields[row.as_ref().column_index("info")?] = SqlValue::Text(info.to_string());
        }
        write.execute(params_from_iter(fields))?;
    }
    Ok(())
}

pub fn remote_root(remote: &str, prefix: &str) -> Result<String> {
    ensure!(
        !remote.is_empty()
            && !remote.starts_with('-')
            && remote
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        "Choose a configured remote"
    );
    ensure!(
        oml_rust::validate::portable(prefix),
        "Invalid remote prefix"
    );
    Ok(format!("{remote}:{prefix}"))
}

pub fn mount(v: &Vault, origin: &str, point: &Path, quota: u64, execute: bool) -> Result<Value> {
    ensure!(quota > 0, "Specify a positive cache budget");
    let dest = point.canonicalize()?;
    ensure!(
        !dest.starts_with(&v.root) && dest.read_dir()?.next().is_none(),
        "Use an empty external mountpoint"
    );
    let cache = v.root.join("renders").join(format!(
        "mount-{}",
        files::sha(format!("{origin}\0{}", dest.display()).as_bytes())
    ));
    let args = [
        "rclone",
        "mount",
        origin,
        dest.to_str().context("Invalid mountpoint")?,
        "--read-only",
        "--vfs-cache-mode",
        "full",
        "--vfs-cache-max-size",
        &quota.to_string(),
        "--vfs-read-ahead",
        "16M",
        "--cache-dir",
        cache.to_str().context("Invalid cache path")?,
    ];
    if execute {
        ensure!(
            Command::new(args[0]).args(&args[1..]).status()?.success(),
            "Mount failed"
        );
    }
    Ok(json!(args))
}
