use super::{DENIED, INVALID, Reply, decode, header, identity::Profile, ok, query};
use crate::{
    files, policy,
    review::invite,
    vault::{Vault, audit, now},
};
use anyhow::{Context, Result, ensure};
use axum::http::{header::SET_COOKIE, request::Parts};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rusqlite::{Connection, Row, params};
use serde::Deserialize;
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

pub(super) struct Grant {
    pub id: String,
    pub rev: String,
    pub role: String,
    pub subject: Option<String>,
    pub scope: Value,
    pub brand: String,
    pub handle: Option<String>,
    pub files: Vec<(String, Value)>,
}

impl Grant {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            rev: row.get("rev")?,
            role: row.get("role")?,
            subject: row.get("subject")?,
            scope: row.get("scope")?,
            brand: row.get("brand")?,
            handle: row.get("handle")?,
            files: vec![],
        })
    }
    pub fn staff(&self) -> bool {
        self.role == "staff"
    }
    pub fn permits(&self, fid: &str, right: &str) -> bool {
        self.scope[right] == true
            && self
                .files
                .iter()
                .any(|(file, rules)| file == fid && !blocked(rules, right))
    }
    fn authorize(&mut self, db: &Connection, profile: &Profile, fid: Option<&str>) -> Result<()> {
        ensure!(profile.accepts(&self.scope), DENIED);
        for item in self.scope["files"].as_array().context(DENIED)? {
            let file = item.as_str().context(DENIED)?;
            if fid.is_some_and(|id| id != file) {
                continue;
            }
            let rules = policy::explain(db, &self.rev, file, self.subject.as_deref())?;
            if !blocked(&rules, "view") {
                self.files.push((file.to_owned(), rules));
            }
        }
        ensure!(!self.files.is_empty(), DENIED);
        Ok(())
    }
}
pub(super) fn blocked(rules: &Value, right: &str) -> bool {
    rules["denied"]
        .as_array()
        .is_none_or(|list| list.iter().any(|k| k == right))
}

fn cookie(req: &Parts) -> Result<String> {
    let mut values = header(req, "cookie")?
        .context(DENIED)?
        .split(';')
        .filter_map(|part| part.trim().strip_prefix("kehpt_session="));
    let raw = values.next().context(DENIED)?;
    ensure!(!raw.is_empty() && values.next().is_none(), DENIED);
    Ok(files::sha(raw.as_bytes()))
}
fn current(db: &Connection, req: &Parts, profile: &Profile) -> Result<Grant> {
    let grant = db
        .query_row(
            "SELECT g.*,h.handle FROM sessions s JOIN grants g ON g.id=s.grant_id
        LEFT JOIN review_handles h ON h.grant_id=g.id LEFT JOIN people p ON p.subject=g.subject
        WHERE s.token=?1 AND s.expires>?2 AND g.enabled=1 AND g.expires>?2
        AND (g.subject IS NULL OR p.active=1)",
            params![cookie(req)?, now()],
            Grant::read,
        )
        .context(DENIED)?;
    ensure!(
        query(req, "review")?.is_none_or(|id| id == grant.id) && profile.accepts(&grant.scope),
        DENIED
    );
    Ok(grant)
}

pub(super) fn access(
    db: &Connection,
    req: &Parts,
    profile: &Profile,
    fid: Option<&str>,
) -> Result<Grant> {
    let mut grant = current(db, req, profile)?;
    grant.authorize(db, profile, fid)?;
    Ok(grant)
}
#[derive(Deserialize)]
struct Login {
    token: String,
    #[serde(default)]
    password: String,
}

pub(super) fn login(v: &Vault, profile: &Profile, req: &Parts, data: &[u8]) -> Result<Reply> {
    let Login { token, password } = decode(data)?;
    let password = Zeroizing::new(password);
    ensure!(
        (32..=80).contains(&token.len()) && password.chars().count() <= 256,
        INVALID
    );
    let digest = files::sha(token.as_bytes());
    // Do the expensive work before the write transaction and recheck the grant
    // and password binding inside it. Never persist either bearer credential.
    let (id, hash): (String, Option<String>) =
        v.db.query_row(
            "SELECT id,passhash FROM grants WHERE token=? AND enabled=1 AND expires>?",
            params![digest, now()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .context(DENIED)?;
    if let Some(expected) = &hash {
        let check = invite::password_hash(&password, &id)?;
        ensure!(
            bool::from(check.as_bytes().ct_eq(expected.as_bytes())),
            DENIED
        );
    }
    let db = v.transaction()?;
    let stamp = now();
    let (mut grant, expiry): (Grant, i64) = db
        .query_row(
            "SELECT g.*,NULL AS handle FROM grants g LEFT JOIN people p ON p.subject=g.subject
         WHERE g.id=? AND g.token=? AND g.passhash IS ? AND g.enabled=1 AND g.expires>?
         AND (g.subject IS NULL OR p.active=1)",
            params![id, digest, hash, stamp],
            |row| Ok((Grant::read(row)?, row.get("expires")?)),
        )
        .context(DENIED)?;
    grant.authorize(&db, profile, None)?;
    let mut expires = expiry.min(stamp + 28800);
    if let Some(subject) = &grant.subject {
        expires = profile.expires(req, subject, expires)?;
    }
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|_| super::BUSY)?;
    let sid = URL_SAFE_NO_PAD.encode(buf);
    db.execute(
        "INSERT INTO sessions VALUES(?,?,?)",
        params![files::sha(sid.as_bytes()), id, expires],
    )?;
    audit(&db, &id, "login", &json!(grant.rev))?;
    db.commit()?;
    let mut response = ok(&json!({"ok":true,"review":id}))?;
    response.headers_mut().insert(
        SET_COOKIE,
        format!(
            "kehpt_session={sid}; HttpOnly; Path=/; SameSite=Strict; Max-Age={}",
            expires - stamp
        )
        .parse()?,
    );
    Ok(response)
}
pub(super) fn logout(v: &Vault, profile: &Profile, req: &Parts) -> Result<Reply> {
    let db = v.transaction()?;
    current(&db, req, profile)?;
    db.execute("DELETE FROM sessions WHERE token=?", [cookie(req)?])?;
    db.commit()?;
    let mut response = ok(&json!({"ok":true}))?;
    response.headers_mut().insert(
        SET_COOKIE,
        "kehpt_session=; HttpOnly; Path=/; SameSite=Strict; Max-Age=0".parse()?,
    );
    Ok(response)
}
