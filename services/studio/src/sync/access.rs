use super::{
    LIMIT, Ticket,
    blocks::{MAX, Media, Plan},
    private_file,
};
use crate::{
    edits, files,
    manifest::Package,
    policy,
    vault::{Vault, audit, now, rows},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

#[derive(Debug)]
pub struct Denied;
impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sync ticket unavailable")
    }
}
impl std::error::Error for Denied {}

fn allowed(db: &Connection, base: &str, fid: &str, editor: &str) -> Result<()> {
    ensure!(
        db.prepare("SELECT 1 FROM people WHERE subject=? AND active=1")?
            .exists([editor])?,
        Denied
    );
    let info = policy::explain(db, base, fid, Some(editor))?;
    let rules = info["denied"].as_array().context(Denied)?;
    ensure!(
        !rules
            .iter()
            .any(|s| matches!(s.as_str(), Some("view" | "original" | "metadata"))),
        Denied
    );
    Ok(())
}

pub(crate) fn check(db: &Connection, id: &str) -> Result<Value> {
    let mut result=rows(db,"SELECT e.*,t.fid,m.id IS NOT NULL AS media FROM sync_tickets t
        LEFT JOIN sync_media m ON m.id=t.id JOIN edits e ON e.id=t.id
        WHERE t.id=? AND t.disabled=0 AND e.expires>? AND e.state IN ('open','ready','current','conflict')",
        params![id,now()])?;
    let row = result.as_array_mut().and_then(Vec::pop).context(Denied)?;
    allowed(
        db,
        row["base"].as_str().context(Denied)?,
        row["fid"].as_str().context(Denied)?,
        row["editor"].as_str().context(Denied)?,
    )?;
    Ok(row)
}

pub(crate) fn check_promotion(db: &Connection, id: &str) -> Result<Option<&'static str>> {
    check(db, id)?;
    let locked = db
        .prepare(
            "SELECT 1 FROM edits e JOIN edits submission
             ON e.project=submission.project AND e.path=submission.path
             WHERE submission.id=? AND e.state IN ('open','ready')
             AND e.fence IS NULL AND e.expires>?
             AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=e.id)",
        )?
        .exists(params![id, now()])?;
    Ok(locked.then_some("active file lock"))
}

pub fn issue(
    v: &Vault,
    base: &str,
    path: &str,
    dest: &Path,
    editor: &str,
    ttl: i64,
    media_limit: Option<u64>,
) -> Result<Value> {
    edits::local(v)?;
    let raw = v.stored(base)?;
    let p = Package::decode(&raw)?;
    let fid = edits::target(&p, base, path, media_limit.is_some())?;
    let record = &p.graph()[fid];
    let size = record.get("size").parse::<u64>()?;
    let media = if let Some(limit) = media_limit {
        ensure!((1..=MAX).contains(&limit), "Invalid media limit");
        allowed(&v.db, base, fid, editor)?;
        let file = files::regular(&v.folder(base)?, Path::new(path))?;
        let source = Plan::scan(file, MAX, |_, _| Ok(()))?;
        ensure!(
            source.digest == record.get("sha256") && size == source.size,
            "Source changed"
        );
        Some(Media { source, limit })
    } else {
        ensure!(
            matches!(record.get("role"), "sidecar" | "document") && size <= LIMIT,
            "Select a sidecar or document of at most 16 MiB"
        );
        None
    };
    let id = Uuid::new_v4().simple().to_string();
    let mut random = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *random).map_err(|_| anyhow::anyhow!("No secure randomness"))?;
    let db = v.transaction()?;
    allowed(&db, base, fid, editor)?;
    ensure!(
        v.head(p.project)?.as_deref() == Some(base),
        "Choose the current revision"
    );
    let t = Ticket {
        id,
        secret: files::sha(&*random),
        base: base.into(),
        path: path.into(),
        expires: now() + ttl,
        source_sha256: record.get("sha256").into(),
        media,
    };
    db.execute(
        "INSERT INTO edits(id,project,base,path,editor,expires,state) VALUES(?,?,?,?,?,?,'open')",
        params![t.id, p.project, base, path, editor, t.expires],
    )?;
    db.execute(
        "INSERT INTO sync_tickets(id,token_hash,fid) VALUES(?,?,?)",
        params![t.id, files::sha(t.secret.as_bytes()), fid],
    )?;
    if let Some(m) = &t.media {
        db.execute(
            "INSERT INTO sync_media(id,spec) VALUES(?,?)",
            params![t.id, serde_json::to_string(m)?],
        )?;
    }
    let mut info = json!({"id":t.id,"path":path,"base":base,"sourceSha256":t.source_sha256,"expires":t.expires,"editor":editor});
    audit(&db, "operator", "sync-issue", &info)?;
    info.as_object_mut()
        .context("Invalid ticket")?
        .remove("editor");
    private_file(dest, |out| Ok(serde_json::to_writer(out, &t)?))?;
    db.commit()?;
    Ok(info)
}

pub fn revoke(v: &Vault, id: &str) -> Result<Value> {
    let db = v.transaction()?;
    ensure!(
        db.execute("UPDATE sync_tickets SET disabled=1 WHERE id=?", [id])? == 1,
        "Unknown ticket"
    );
    db.execute("UPDATE edits SET state='revoked',fence='ticket revoked' WHERE id=? AND state IN ('open','ready')",[id])?;
    audit(&db, "operator", "sync-revoke", &json!({"id":id}))?;
    db.commit()?;
    prune(v, Some(id))?;
    Ok(json!({"id":id,"disabled":true}))
}
pub fn prune(v: &Vault, id: Option<&str>) -> Result<Value> {
    let mut count = 0;
    loop {
        let deleted = v.db.execute(
            "DELETE FROM sync_blocks WHERE rowid IN
            (SELECT b.rowid FROM sync_blocks b JOIN sync_tickets t ON b.owner=t.id
             JOIN edits e ON e.id=t.id WHERE (?1 IS NULL OR t.id=?1)
             AND (t.disabled OR e.expires<=?2 OR e.state IN ('current','conflict','revoked')) LIMIT 8)",
            params![id, now()],
        )?;
        count += deleted;
        if deleted < 8 {
            return Ok(json!({"removedBlocks":count}));
        }
    }
}
