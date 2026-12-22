//! Offline drafts keep their bytes even after rejection or acknowledgement.
use super::{
    LIMIT, Ticket,
    blocks::{self, LOCAL, Plan},
    private_file, read, stable,
};
use crate::{
    files,
    vault::{Vault, audit, rows},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::{io::Write, path::Path};

pub fn add(v: &Vault, t: &Ticket, source: &Path) -> Result<Value> {
    let tx = v.transaction()?;
    let mut added = 0;
    let (data, plan, digest, size) = if let Some(m) = &t.media {
        let p = stable(source, |file| {
            Plan::scan(file, m.limit, |key, bytes| {
                if blocks::get(&tx, LOCAL, key)?.is_none() {
                    blocks::put(&tx, LOCAL, key, bytes)?;
                    added += bytes.len() as u64;
                }
                Ok(())
            })
        })?;
        (
            Vec::new(),
            Some(serde_json::to_string(&p)?),
            p.digest,
            p.size,
        )
    } else {
        let data = stable(source, |f| read(f, LIMIT))?;
        let size = data.len() as u64;
        let digest = files::sha(&data);
        (data, None, digest, size)
    };
    ensure!(
        size > 0 && digest != t.source_sha256,
        "Provide a changed, non-empty file"
    );
    let same: Option<bool> = tx
        .query_row(
            "SELECT q.base=? AND q.path=? AND q.digest=? AND (d.id IS NOT NULL)=?
        FROM sync_queue q LEFT JOIN sync_drafts d ON d.id=q.id WHERE q.id=?",
            params![t.base, t.path, digest, plan.is_some(), t.id],
            |r| r.get(0),
        )
        .optional()?;
    ensure!(
        same != Some(false),
        "Ticket already queued with different bytes"
    );
    if same.is_none() {
        tx.execute(
            "INSERT INTO sync_queue VALUES(?,?,?,?,?,NULL)",
            params![t.id, t.base, t.path, digest, data],
        )?;
        if let Some(plan) = &plan {
            tx.execute("INSERT INTO sync_drafts VALUES(?,?)", [&t.id, plan])?;
        }
        audit(
            &tx,
            "operator",
            "sync-queue",
            &json!({"id":t.id,"digest":digest}),
        )?;
    }
    tx.commit()?;
    let mut result = json!({"id":t.id,"digest":digest,"bytes":size});
    if plan.is_some() {
        result["newBytes"] = json!(added);
        result["reusedBytes"] = json!(size - added);
    }
    Ok(result)
}

pub struct Draft {
    pub base: String,
    pub path: String,
    pub digest: String,
    pub data: Vec<u8>,
    pub plan: Option<Plan>,
}
fn validate(raw: &str, digest: &str) -> Result<Plan> {
    let plan: Plan = serde_json::from_str(raw)?;
    plan.validate(blocks::MAX)?;
    ensure!(plan.digest == digest, "Damaged queued draft");
    Ok(plan)
}
pub fn load(v: &Vault, id: &str) -> Result<Draft> {
    let (mut draft, raw): (Draft, Option<String>) =
        v.db.query_row(
            "SELECT q.base,q.path,q.digest,q.content,d.plan FROM sync_queue q
         LEFT JOIN sync_drafts d ON d.id=q.id WHERE q.id=? AND length(q.content)<=?",
            params![id, LIMIT],
            |r| {
                Ok((
                    Draft {
                        base: r.get(0)?,
                        path: r.get(1)?,
                        digest: r.get(2)?,
                        data: r.get(3)?,
                        plan: None,
                    },
                    r.get(4)?,
                ))
            },
        )
        .context("Missing or damaged queued file")?;
    if let Some(raw) = raw {
        draft.plan = Some(validate(&raw, &draft.digest)?);
    } else {
        ensure!(
            !draft.data.is_empty() && files::sha(&draft.data) == draft.digest,
            "Damaged queued file"
        );
    }
    Ok(draft)
}
pub fn list(v: &Vault) -> Result<Value> {
    let mut items = rows(
        &v.db,
        "SELECT id,base,path,digest,receipt FROM sync_queue ORDER BY rowid",
        [],
    )?;
    for item in items.as_array_mut().context("Invalid queue")? {
        if let Some(raw) = item["receipt"].as_str() {
            item["receipt"] = serde_json::from_str(raw)?;
        }
    }
    Ok(items)
}
pub fn export(v: &Vault, id: &str, path: &Path) -> Result<Value> {
    let draft = load(v, id)?;
    if let Some(plan) = draft.plan {
        plan.export(&v.db, path)?;
    } else {
        private_file(path, |file| Ok(file.write_all(&draft.data)?))?;
    }
    Ok(json!({"id":id,"digest":draft.digest}))
}

pub fn trim(v: &Vault) -> Result<Value> {
    let tx = v.transaction()?;
    tx.execute("CREATE TEMP TABLE keep(digest TEXT PRIMARY KEY)", [])?;
    {
        let mut insert = tx.prepare("INSERT OR IGNORE INTO keep VALUES(?)")?;
        let mut query =
            tx.prepare("SELECT d.plan,q.digest FROM sync_drafts d JOIN sync_queue q ON d.id=q.id")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let p = validate(row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_str()?)?;
            for key in p.blocks {
                insert.execute([key])?;
            }
        }
    }
    let count = tx.execute(
        "DELETE FROM sync_blocks WHERE owner=? AND digest NOT IN (SELECT digest FROM keep)",
        [LOCAL],
    )?;
    tx.execute("DROP TABLE temp.keep", [])?;
    tx.commit()?;
    Ok(json!({"removedBlocks":count}))
}

pub fn record(v: &Vault, id: &str, receipt: &Value) -> Result<()> {
    let db = v.transaction()?;
    if db.execute(
        "UPDATE sync_queue SET receipt=? WHERE id=? AND receipt IS NULL",
        params![receipt.to_string(), id],
    )? == 1
    {
        audit(&db, "operator", "sync-receipt", receipt)?;
    } else {
        let prev: Value = db.query_row("SELECT receipt FROM sync_queue WHERE id=?", [id], |r| {
            r.get(0)
        })?;
        ensure!(prev == *receipt, "Receipt changed");
    }
    db.commit()?;
    Ok(())
}
