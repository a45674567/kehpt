use super::{
    DENIED, Failure, INVALID, Reply,
    access::{Grant, access, blocked},
    decode,
    identity::Profile,
    media::{Asset, asset},
    ok,
};
use crate::{
    files,
    media::{catalogue, compat},
    policy,
    review::{
        delivery::{self, MAX_FILE},
        invite,
    },
    vault::{Vault, audit, now, rows},
};
use anyhow::{Context, Result, ensure};
use axum::{
    body::Body,
    http::{header, request::Parts},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) fn inbox(v: &Vault, profile: &Profile, req: &Parts) -> Result<Reply> {
    let db = v.db.unchecked_transaction()?;
    let g = access(&db, req, profile, None)?;
    let mut events = rows(
        &db,
        "SELECT n.fid,n.id,n.start_ms FROM mentions m JOIN notes n ON n.id=m.note
        WHERE m.recipient=? AND n.rev=? AND n.internal<=? ORDER BY n.rowid DESC",
        params![g.id, g.rev, g.staff()],
    )?;
    events
        .as_array_mut()
        .context(DENIED)?
        .retain(|n| g.files.iter().any(|(fid, _)| n["fid"] == *fid));
    ok(&events)
}
pub(super) fn entries(v: &Vault, profile: &Profile, req: &Parts, fid: &str) -> Result<Reply> {
    let db = v.db.unchecked_transaction()?;
    let g = access(&db, req, profile, Some(fid))?;
    let mut entries = rows(
        &db,
        "SELECT n.id,n.kind,n.body,n.start_ms,n.end_ms,n.region,n.parent,n.internal,n.created,
        a.name,a.digest,length(a.data) AS size,m.note AS mentioned
        FROM notes n LEFT JOIN attachments a ON a.note=n.id AND ?
        LEFT JOIN mentions m ON m.note=n.id AND m.recipient=?
        WHERE n.rev=? AND n.fid=? AND n.internal<=? ORDER BY n.rowid",
        params![g.permits(fid, "attachments"), g.id, g.rev, fid, g.staff()],
    )?;
    for entry in entries.as_array_mut().context(DENIED)? {
        let obj = entry.as_object_mut().context(DENIED)?;
        let name = obj.remove("name").context(DENIED)?;
        let digest = obj.remove("digest");
        let size = obj.remove("size");
        if !name.is_null() {
            obj.insert(
                "attachment".into(),
                json!({"name":name,"sha256":digest,"bytes":size}),
            );
        }
        obj.insert("mentioned".into(), json!(!obj["mentioned"].is_null()));
    }
    ok(&entries)
}
pub(super) fn download(
    v: &Vault,
    profile: &Profile,
    req: &Parts,
    fid: &str,
    id: &str,
) -> Result<Reply> {
    let db = v.transaction()?;
    let g = access(&db, req, profile, Some(fid))?;
    ensure!(g.permits(fid, "attachments"), DENIED);
    let (title, digest, bytes): (String, String, Vec<u8>) = db.query_row(
        "SELECT a.name,a.digest,a.data FROM notes n JOIN attachments a ON a.note=n.id
        WHERE n.id=? AND n.rev=? AND n.fid=? AND n.internal<=? AND length(a.data) BETWEEN 1 AND ?",
        params![id, g.rev, fid, g.staff(), MAX_FILE],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    ensure!(files::sha(&bytes) == digest, DENIED);
    let filename = delivery::name(id, &title)?;
    audit(&db, &g.id, "attachment", &json!({"event":id}))?;
    db.commit()?;
    Ok(axum::http::Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"review-{filename}\""),
        )
        .body(Body::from(bytes))?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    name: String,
    data: String,
}
struct Attachment {
    name: String,
    digest: String,
    bytes: Vec<u8>,
}
impl Upload {
    fn parse(self, id: &str) -> Result<Attachment> {
        let file = delivery::name(id, &self.name).context(INVALID)?;
        let bytes = STANDARD.decode(self.data).context(INVALID)?;
        ensure!(!bytes.is_empty() && bytes.len() as u64 <= MAX_FILE, INVALID);
        let suffix = file.rsplit_once('.').context(INVALID)?.1;
        let valid = if suffix == "txt" {
            std::str::from_utf8(&bytes).is_ok() && !bytes.contains(&0)
        } else if suffix == "png" {
            bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.ends_with(b"IEND\xaeB\x60\x82")
        } else {
            bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9")
        };
        ensure!(valid, INVALID);
        Ok(Attachment {
            name: self.name,
            digest: files::sha(&bytes),
            bytes,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    id: String,
    kind: String,
    body: String,
    start_ms: i64,
    end_ms: i64,
    region: Option<[f64; 4]>,
    parent: Option<String>,
    #[serde(default)]
    internal: bool,
    attachment: Option<Upload>,
    mention: Option<String>,
}
impl Note {
    fn validate(&self, g: &Grant, fid: &str, item: &Asset) -> Result<()> {
        ensure!(
            self.id.len() == 32
                && self
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                && self.body.chars().count() <= 4000,
            INVALID
        );
        ensure!(
            matches!(
                self.kind.as_str(),
                "comment" | "approve" | "changes" | "resolve" | "reopen" | "reaction"
            ),
            INVALID
        );
        ensure!(
            matches!(g.role.as_str(), "staff" | "reviewer" | "approver")
                && (!self.internal || g.staff()),
            DENIED
        );
        if matches!(
            self.kind.as_str(),
            "approve" | "changes" | "resolve" | "reopen"
        ) {
            ensure!(g.staff() || g.role == "approver", DENIED);
        }
        ensure!(
            self.attachment.is_none() || g.permits(fid, "attachments"),
            DENIED
        );
        if self.kind == "comment" {
            ensure!(
                !self.body.trim().is_empty(),
                Failure(422, "Enter a comment")
            );
        } else {
            ensure!(self.attachment.is_none() && self.mention.is_none(), INVALID);
        }
        let duration = if item.info["mode"] == "video" && !item.info["duration"].is_null() {
            catalogue::duration(&item.info)?
        } else {
            0
        };
        ensure!(
            self.start_ms >= 0
                && self.end_ms >= self.start_ms
                && self.end_ms <= 10_000_000_000
                && (duration == 0 || self.end_ms <= duration.saturating_add(50))
                && (item.info["mode"] != "photo" || self.end_ms == 0),
            Failure(422, "Outside media duration")
        );
        if let Some([x, y, w, h]) = self.region {
            ensure!(
                [x, y, w, h].iter().all(|v| (0.0..=1.0).contains(v))
                    && w > 0.0
                    && h > 0.0
                    && x + w <= 1.000_001
                    && y + h <= 1.000_001,
                Failure(422, "Invalid region")
            );
        }
        Ok(())
    }
    fn parent(&self, db: &Connection, g: &Grant, fid: &str) -> Result<()> {
        let action = matches!(self.kind.as_str(), "resolve" | "reopen" | "reaction");
        let Some(id) = &self.parent else {
            ensure!(!action, Failure(422, "Select a comment"));
            return Ok(());
        };
        let (internal, kind, parent): (bool, String, Option<String>) = db.query_row(
            "SELECT internal,kind,parent FROM notes WHERE id=? AND rev=? AND fid=?",
            params![id, g.rev, fid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        ensure!(internal == self.internal, DENIED);
        ensure!(
            !action || (kind == "comment" && (self.kind == "reaction" || parent.is_none())),
            INVALID
        );
        Ok(())
    }
    fn check_transition(&self, db: &Connection) -> Result<()> {
        if matches!(self.kind.as_str(), "resolve" | "reopen") {
            let last: Option<String> = db
                .query_row(
                    "SELECT kind FROM notes WHERE parent=?
                 AND kind IN ('resolve','reopen') ORDER BY rowid DESC LIMIT 1",
                    [&self.parent],
                    |r| r.get(0),
                )
                .optional()?;
            ensure!(
                (last.as_deref() == Some("resolve")) == (self.kind == "reopen"),
                Failure(409, "Thread changed. Refresh the review.")
            );
        }
        Ok(())
    }
}

fn recipient(
    db: &Connection,
    profile: &Profile,
    rev: &str,
    fid: &str,
    internal: bool,
    name: &str,
) -> Result<String> {
    let (id,scope,subject):(String,Value,Option<String>)=db.query_row(
        "SELECT g.id,g.scope,g.subject FROM review_handles h JOIN grants g ON g.id=h.grant_id AND g.rev=h.rev
        LEFT JOIN people p ON p.subject=g.subject WHERE h.rev=? AND h.handle=? AND g.enabled=1 AND g.expires>?
        AND (g.subject IS NULL OR p.active=1) AND (?=0 OR g.role='staff')",
        params![rev,name,now(),internal],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    ensure!(
        profile.accepts(&scope)
            && scope["files"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s == fid)),
        DENIED
    );
    ensure!(
        !blocked(&policy::explain(db, rev, fid, subject.as_deref())?, "view"),
        DENIED
    );
    Ok(id)
}

struct Event<'a> {
    note: &'a Note,
    grant: &'a Grant,
    fid: &'a str,
    digest: &'a str,
    region: String,
    attachment: Option<Attachment>,
    mention: Option<String>,
}
impl Event<'_> {
    fn replay(&self, db: &Connection) -> Result<bool> {
        let n = self.note;
        let g = self.grant;
        let same: Option<bool> = db
            .query_row(
                "SELECT n.rev=? AND n.fid=? AND n.digest=? AND n.author=?
            AND n.kind=? AND n.body=? AND n.start_ms=? AND n.end_ms=? AND n.region=?
            AND n.parent IS ? AND n.internal=? AND a.name IS ? AND a.digest IS ? AND h.handle IS ?
            FROM notes n LEFT JOIN attachments a ON a.note=n.id
            LEFT JOIN mentions m ON m.note=n.id LEFT JOIN review_handles h ON m.recipient=h.grant_id
            WHERE n.id=?",
                params![
                    g.rev,
                    self.fid,
                    self.digest,
                    g.id,
                    n.kind,
                    n.body,
                    n.start_ms,
                    n.end_ms,
                    self.region,
                    n.parent,
                    n.internal,
                    self.attachment.as_ref().map(|a| &a.name),
                    self.attachment.as_ref().map(|a| &a.digest),
                    self.mention,
                    n.id
                ],
                |r| r.get(0),
            )
            .optional()?;
        ensure!(same != Some(false), Failure(409, "Event ID already used"));
        Ok(same.is_some())
    }
    fn save(&self, db: &Connection, profile: &Profile) -> Result<()> {
        let n = self.note;
        let g = self.grant;
        let fid = self.fid;
        if let Some(a) = &self.attachment {
            let used: u64 = db.query_row(
                "SELECT COALESCE(SUM(length(a.data)),0) FROM attachments a
                 JOIN notes n ON n.id=a.note WHERE n.author=?",
                [&g.id],
                |r| r.get(0),
            )?;
            ensure!(
                used + a.bytes.len() as u64 <= 32 * 1024 * 1024,
                Failure(413, "Attachment budget exceeded")
            );
        }
        let target = self
            .mention
            .as_ref()
            .map(|name| recipient(db, profile, &g.rev, fid, n.internal, name))
            .transpose()
            .context(Failure(422, "Mention unavailable for this comment"))?;
        n.check_transition(db)?;
        db.execute(
            "INSERT INTO notes VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                n.id,
                g.rev,
                fid,
                self.digest,
                g.id,
                n.kind,
                n.body,
                n.start_ms,
                n.end_ms,
                self.region,
                n.parent,
                n.internal,
                now()
            ],
        )?;
        if let Some(a) = &self.attachment {
            db.execute(
                "INSERT INTO attachments VALUES(?,?,?,?)",
                params![n.id, a.name, a.digest, a.bytes],
            )?;
        }
        if let Some(id) = target {
            db.execute("INSERT INTO mentions VALUES(?,?)", [&n.id, &id])?;
        }
        audit(
            db,
            &g.id,
            &n.kind,
            &json!({"event":n.id,"fid":fid,"rev":g.rev}),
        )?;
        if !n.internal {
            let event =
                json!({"id":n.id,"kind":n.kind,"file":fid,"revision":g.rev,"start_ms":n.start_ms});
            db.execute(
                "INSERT INTO outbox(id,body) VALUES(?,?)",
                params![n.id, event.to_string()],
            )?;
        }
        Ok(())
    }
}
pub(super) fn post(
    v: &Vault,
    profile: &Profile,
    req: &Parts,
    fid: &str,
    data: &[u8],
) -> Result<Reply> {
    let mut n: Note = decode(data)?;
    let db = v.transaction()?;
    let g = access(&db, req, profile, Some(fid))?;
    let item = asset(&db, &g.rev, fid)?;
    n.validate(&g, fid, &item)?;
    n.parent(&db, &g, fid)?;
    let attachment = n
        .attachment
        .take()
        .map(|upload| upload.parse(&n.id))
        .transpose()?;
    let mention = n
        .mention
        .as_deref()
        .map(invite::normalize_handle)
        .transpose()
        .context(INVALID)?;
    // Preserve the reference representation so retries across servers match.
    let mut region = String::new();
    compat::encode(&json!(n.region), false, &mut region);
    let e = Event {
        note: &n,
        grant: &g,
        fid,
        digest: &item.digest,
        region,
        attachment,
        mention,
    };
    if !e.replay(&db)? {
        if n.kind == "approve" {
            item.approve(v, &g.rev)
                .context(Failure(412, "Check the original and preview"))?;
        }
        e.save(&db, profile)?;
    }
    db.commit()?;
    ok(&json!({"id":n.id}))
}
