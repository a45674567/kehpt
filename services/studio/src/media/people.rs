//! Private, manual appearances. Expired permissions are removed in a separate
//! transaction so a rejected operation cannot resurrect them. Audit only counts.
use super::{Asset, text, timing::FrameMap};
use crate::vault::{Vault, audit, now, rows};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Subcommand)]
pub enum People {
    /// Record documented permission for one clip and pseudonym.
    Grant {
        rev: String,
        file: String,
        alias: String,
        #[arg(long,value_parser=clap::value_parser!(i64).range(1..=8760))]
        hours: i64,
        #[arg(long, help = "I have documented consent for local search")]
        confirmed: bool,
    },
    List {
        rev: String,
    },
    /// Record a reviewed interval with an exclusive end.
    Mark {
        consent: String,
        start_ms: u64,
        end_ms: u64,
        #[arg(long, help = "I reviewed this appearance")]
        reviewed: bool,
    },
    Find {
        rev: String,
        alias: String,
    },
    Unmark {
        identifier: String,
    },
    Withdraw {
        identifier: String,
    },
    Forget {
        alias: String,
    },
}

fn key(name: &str) -> Result<String> {
    ensure!(
        name.len() <= 48
            && name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
        "Use a short pseudonym with letters, digits, underscores or hyphens"
    );
    Ok(name.to_ascii_lowercase())
}

fn grant(db: &Connection, rev: &str, file: &str, alias: &str, hours: i64) -> Result<Value> {
    let alias = key(alias)?;
    let asset = Asset::video(db, rev, file)?;
    let map = text(&asset.info["artifacts"], "frames.bin")?;
    let id = Uuid::new_v4().simple().to_string();
    let stamp = now();
    let expires = stamp + hours * 3600;
    ensure!(
        db.execute(
            "INSERT INTO video_consent(id,rev,fid,digest,frame_map,alias,issued,expires)
        VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(rev,fid,alias) DO NOTHING",
            params![id, rev, file, asset.digest, map, alias, stamp, expires]
        )? == 1,
        "Permission already exists. Withdraw it before granting again"
    );
    audit(
        db,
        "operator",
        "video-consent-recorded",
        &json!({"count":1}),
    )?;
    Ok(json!({"consent":id,"revision":rev,"file":file,"expires":expires}))
}

fn mark(v: &Vault, db: &Connection, consent: &str, start: u64, end: u64) -> Result<Value> {
    ensure!(
        start < end && end <= 10_000_000_000,
        "Use a valid millisecond interval"
    );
    let (rev, file, digest, map, expires): (String, String, String, String, i64) = db
        .query_row(
            "SELECT rev,fid,digest,frame_map,expires FROM video_consent WHERE id=?",
            [consent],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .context("No active permission for this clip")?;
    let asset = Asset::video(db, &rev, &file)?;
    ensure!(
        digest == asset.digest && asset.info["artifacts"]["frames.bin"] == map,
        "Review the changed timeline first"
    );
    FrameMap::open(v, &asset.info)?.interval(start, end)?;
    ensure!(expires > now(), "Permission expired");
    let id = Uuid::new_v4().simple().to_string();
    ensure!(
        db.execute(
            "INSERT INTO appearances(id,consent,start_ms,end_ms) VALUES(?,?,?,?)
        ON CONFLICT(consent,start_ms,end_ms) DO NOTHING",
            params![id, consent, start, end]
        )? == 1,
        "Appearance already recorded"
    );
    audit(
        db,
        "operator",
        "video-appearance-reviewed",
        &json!({"count":1}),
    )?;
    Ok(json!({"id":id,"file":file,"start_ms":start,"end_ms":end}))
}

fn find(db: &Connection, rev: &str, alias: &str) -> Result<Value> {
    let mut hits = rows(
        db,
        "SELECT a.id,c.fid,a.start_ms,a.end_ms,c.expires
        FROM video_consent c JOIN appearances a ON c.id=a.consent
        JOIN assets s ON s.rev=c.rev AND s.fid=c.fid AND s.digest=c.digest
        WHERE c.rev=? AND c.alias=? AND c.expires>? AND json_type(s.info,'$.render')='text'
        AND json_extract(s.info,'$.artifacts.\"frames.bin\"')=c.frame_map
        ORDER BY c.fid,a.start_ms,a.end_ms",
        params![rev, key(alias)?, now()],
    )?;
    let current = now();
    hits.as_array_mut()
        .context("Invalid result")?
        .retain_mut(|r| {
            r.as_object_mut()
                .and_then(|o| o.remove("expires"))
                .and_then(|s| s.as_i64())
                .is_some_and(|s| s > current)
        });
    Ok(hits)
}

fn erase(db: &Connection, identifier: &str, forget: bool) -> Result<Value> {
    let (field, value, action) = if forget {
        ("alias", key(identifier)?, "video-forget")
    } else {
        ("id", identifier.to_owned(), "video-withdraw")
    };
    let removed:u64=db.query_row(&format!(
        "SELECT count(*) FROM appearances WHERE consent IN (SELECT id FROM video_consent WHERE {field}=?)"),[&value],|r|r.get(0))?;
    let n = db.execute(
        &format!("DELETE FROM video_consent WHERE {field}=?"),
        [value],
    )?;
    let result = json!({"permissionsRemoved":n,"appearancesRemoved":removed});
    audit(db, "operator", action, &result)?;
    Ok(result)
}

pub fn run(v: &Vault, cmd: &People) -> Result<Value> {
    let _lock = v.exclusive()?;
    v.db.pragma_update(None, "secure_delete", true)?;
    let mut db = v.transaction()?;
    let n = db.execute("DELETE FROM video_consent WHERE expires<=?", [now()])?;
    if n > 0 {
        audit(
            &db,
            "operator",
            "video-consent-expired",
            &json!({"count":n}),
        )?;
        db.commit()?;
        db = v.transaction()?;
    }
    let result = match cmd {
        People::Grant {
            rev,
            file,
            alias,
            hours,
            confirmed,
        } => {
            ensure!(
                *confirmed,
                "Confirm documented permission for this clip with --confirmed"
            );
            grant(&db, rev, file, alias, *hours)?
        }
        People::List { rev } => rows(
            &db,
            "SELECT c.id AS consent,c.alias,c.fid,c.issued,c.expires,count(a.id) AS appearances
             FROM video_consent c LEFT JOIN appearances a ON a.consent=c.id
             WHERE c.rev=? GROUP BY c.id ORDER BY c.alias,c.fid",
            [rev],
        )?,
        People::Mark {
            consent,
            start_ms,
            end_ms,
            reviewed,
        } => {
            ensure!(
                *reviewed,
                "Confirm that you reviewed this appearance with --reviewed"
            );
            mark(v, &db, consent, *start_ms, *end_ms)?
        }
        People::Find { rev, alias } => find(&db, rev, alias)?,
        People::Unmark { identifier } => {
            let removed = db.execute("DELETE FROM appearances WHERE id=?", [identifier])?;
            let detail = json!({"appearancesRemoved":removed});
            audit(&db, "operator", "video-unmark", &detail)?;
            detail
        }
        People::Withdraw { identifier } => erase(&db, identifier, false)?,
        People::Forget { alias } => erase(&db, alias, true)?,
    };
    db.commit()?;
    Ok(result)
}
