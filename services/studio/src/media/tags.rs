//! Suggestions are attached to the exact transcript evidence and asset digest.
use super::{
    Asset, compat, text,
    timing::{Clock, FrameMap},
};
use crate::vault::{Vault, audit, rows};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use regex::RegexSet;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};
use uuid::Uuid;

#[derive(Subcommand)]
pub enum Tags {
    Suggest {
        rev: String,
        file: String,
    },
    List {
        rev: String,
        #[arg(long,default_value="pending",value_parser=["pending","approved","rejected"])]
        state: String,
    },
    Decide {
        id: String,
        #[arg(value_parser=["approve","reject","remove"])]
        decision: String,
    },
}

static RULES: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSet::new([
        r"(?i)\b(?:audio|sound|microphone|dialogue|dialog)\b",
        r"(?i)\b(?:colou?r|saturation|exposure|white balance)\b",
        r"(?i)\b(?:motion|shake|stabilisation|stabilization)\b",
        r"(?i)\b(?:timing|sync|synchronisation|synchronization)\b",
        r"(?i)\b(?:captions?|subtitles?)\b",
    ])
    .expect("fixed review patterns")
});
const LABELS: [&str; 5] = [
    "audio-check",
    "colour-check",
    "motion-check",
    "timing-check",
    "caption-check",
];

struct Cue {
    key: String,
    label: &'static str,
    start: u64,
    end: u64,
    kind: String,
    body: String,
}
fn candidates(db: &Connection, rev: &str, file: &str, digest: &str) -> Result<Vec<Cue>> {
    let mut stmt = db.prepare(
        "SELECT start_ms,end_ms,kind,body FROM spans WHERE rev=? AND fid=?
        AND kind IN ('caption','speech') ORDER BY start_ms,end_ms,kind,body",
    )?;
    let mut spans = stmt.query([rev, file])?;
    let mut cues = vec![];
    while let Some(row) = spans.next()? {
        let start = row.get::<_, u64>(0)?;
        let end = row.get::<_, u64>(1)?;
        let kind: String = row.get(2)?;
        let body: String = row.get(3)?;
        for i in &RULES.matches(&body) {
            let label = LABELS[i];
            let key = compat::digest(
                &json!([rev, file, digest, label, start, end, kind, body]),
                false,
            );
            cues.push(Cue {
                key,
                label,
                start,
                end,
                kind: kind.clone(),
                body: body.clone(),
            });
        }
    }
    Ok(cues)
}
fn excerpts(
    db: &Connection,
    rev: &str,
    file: &str,
    digest: &str,
) -> Result<HashMap<String, String>> {
    Ok(candidates(db, rev, file, digest)?
        .into_iter()
        .map(|cue| (cue.key, cue.body))
        .collect())
}

pub fn prune(db: &Connection, rev: &str, file: &str, digest: &str) -> Result<()> {
    let mut stmt = db.prepare("SELECT id,evidence FROM tag_reviews WHERE rev=? AND fid=?")?;
    let old = stmt
        .query_map([rev, file], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if !old.is_empty() {
        let keep = excerpts(db, rev, file, digest)?;
        for (id, key) in old {
            if !keep.contains_key(&key) {
                db.execute("DELETE FROM tag_reviews WHERE id=?", [id])?;
            }
        }
    }
    Ok(())
}

fn suggest(db: &Connection, rev: &str, file: &str) -> Result<Value> {
    let asset = Asset::video(db, rev, file)?;
    let clock = Clock::read(&asset.info)?;
    let mut added = 0;
    let mut outside = 0;
    let mut insert = db.prepare(
        "INSERT INTO tag_reviews(id,rev,fid,digest,start_ms,end_ms,label,origin,evidence,state)
        VALUES(?,?,?,?,?,?,?,?,?,'pending') ON CONFLICT(evidence) DO NOTHING",
    )?;
    for cue in candidates(db, rev, file, &asset.digest)? {
        if !clock.contains(cue.start, cue.end) {
            outside += 1;
            continue;
        }
        added += insert.execute(params![
            Uuid::new_v4().simple().to_string(),
            rev,
            file,
            asset.digest,
            cue.start,
            cue.end,
            cue.label,
            cue.kind,
            cue.key
        ])?;
    }
    Ok(json!({"added":added,"outsideVideo":outside}))
}

fn queue(db: &Connection, rev: &str, state: &str) -> Result<Value> {
    let mut result = rows(
        db,
        "SELECT id,fid,digest,evidence,start_ms,end_ms,label,origin,state FROM tag_reviews
        WHERE rev=? AND state=? ORDER BY fid,start_ms,end_ms,label,origin",
        [rev, state],
    )?;
    let mut last = String::new();
    let mut captions = HashMap::new();
    for entry in result.as_array_mut().context("Missing queue")? {
        let file = text(entry, "fid")?;
        if file != last {
            captions = excerpts(db, rev, file, text(entry, "digest")?)?;
            file.clone_into(&mut last);
        }
        entry["excerpt"] = json!(captions.get(text(entry, "evidence")?));
        let obj = entry.as_object_mut().context("Invalid queue row")?;
        obj.remove("evidence");
        obj.remove("digest");
    }
    Ok(result)
}

fn decide(v: &Vault, db: &Connection, id: &str, decision: &str) -> Result<Value> {
    let row = rows(db, "SELECT * FROM tag_reviews WHERE id=?", [id])?
        .as_array_mut()
        .and_then(Vec::pop)
        .context("Unknown or superseded suggestion")?;
    let state = if decision == "remove" {
        db.execute("DELETE FROM tag_reviews WHERE id=?", [id])?;
        "removed"
    } else {
        ensure!(row["state"] == "pending", "Suggestion already reviewed");
        let state = if decision == "approve" {
            let rev = text(&row, "rev")?;
            let file = text(&row, "fid")?;
            let asset = Asset::video(db, rev, file)?;
            ensure!(asset.digest == text(&row, "digest")?, "Source changed");
            ensure!(
                excerpts(db, rev, file, &asset.digest)?.contains_key(text(&row, "evidence")?),
                "Transcript changed"
            );
            FrameMap::open(v, &asset.info)?.interval(
                row["start_ms"].as_u64().context("Invalid start")?,
                row["end_ms"].as_u64().context("Invalid end")?,
            )?;
            "approved"
        } else {
            "rejected"
        };
        db.execute("UPDATE tag_reviews SET state=? WHERE id=?", [state, id])?;
        state
    };
    let result = json!({"id":id,"state":state});
    audit(db, "operator", "tag-review", &result)?;
    Ok(result)
}

pub fn run(v: &Vault, cmd: &Tags) -> Result<Value> {
    if let Tags::List { rev, state } = cmd {
        let db = v.db.unchecked_transaction()?;
        return queue(&db, rev, state);
    }
    let _lock = v.exclusive()?;
    let db = v.transaction()?;
    let result = match cmd {
        Tags::Suggest { rev, file } => suggest(&db, rev, file)?,
        Tags::Decide { id, decision } => decide(v, &db, id, decision)?,
        Tags::List { .. } => unreachable!(),
    };
    db.commit()?;
    Ok(result)
}
