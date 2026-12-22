use crate::{files, manifest::Package};
use anyhow::{Context, Result, ensure};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use rustix::fs::{FlockOperation, Mode, OFlags, flock, open};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    time::Duration,
};

pub struct Vault {
    pub root: PathBuf,
    pub db: Connection,
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn audit(db: &Connection, actor: &str, action: &str, detail: &Value) -> Result<()> {
    db.execute(
        "INSERT INTO audit(stamp,actor,action,detail) VALUES(?,?,?,?)",
        params![now(), actor, action, detail.to_string()],
    )?;
    Ok(())
}

pub fn rows(db: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Value> {
    let mut stmt = db.prepare(sql)?;
    let names: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
    let mut rows = stmt.query(args)?;
    let mut result = vec![];
    while let Some(row) = rows.next()? {
        let mut data = json!({});
        for (i, name) in names.iter().enumerate() {
            use rusqlite::types::ValueRef;
            data[name] = match row.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Text(s) => json!(std::str::from_utf8(s)?),
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(f) => json!(f),
                ValueRef::Blob(_) => anyhow::bail!("Unexpected binary column"),
            };
        }
        result.push(data);
    }
    Ok(Value::Array(result))
}

// Apply operator and SCIM changes identically, including the schema triggers
// for active edit leases and sync tickets. Re-enabling never restores grants.
pub fn set_person(db: &Transaction<'_>, id: &str, enabled: bool) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO people VALUES(?,?)",
        params![id, enabled],
    )?;
    if !enabled {
        db.execute("UPDATE grants SET enabled=0 WHERE subject=?", [id])?;
        db.execute(
            "DELETE FROM sessions WHERE grant_id IN (SELECT id FROM grants WHERE subject=?)",
            [id],
        )?;
    }
    Ok(())
}

impl Vault {
    pub fn open(path: &Path) -> Result<Self> {
        let root = files::private_root(path)?;
        for name in ["staging", "packages", "renders"] {
            files::mkdir(&root.join(name))?;
        }
        let v = Self::connect_with(&root, OpenFlags::default())?;
        v.db.execute_batch(include_str!("../schema.sql"))?;
        Ok(v)
    }

    // Requests use the already initialized private vault. Never recreate a
    // missing database or repeat schema changes while serving a request.
    pub fn reopen(root: &Path) -> Result<Self> {
        Self::connect_with(root, OpenFlags::default() & !OpenFlags::SQLITE_OPEN_CREATE)
    }

    fn connect_with(root: &Path, flags: OpenFlags) -> Result<Self> {
        let db = Connection::open_with_flags(
            root.join("workspace.sqlite3"),
            flags | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_secs(10))?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;")?;
        Ok(Self {
            root: root.to_owned(),
            db,
        })
    }

    pub fn exclusive(&self) -> Result<File> {
        let lock = File::from(open(
            self.root.join("publish.lock"),
            OFlags::CREATE | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::RUSR | Mode::WUSR,
        )?);
        ensure!(lock.metadata()?.is_file(), "Invalid lock file");
        flock(&lock, FlockOperation::LockExclusive)?;
        Ok(lock)
    }
    pub fn transaction(&self) -> Result<Transaction<'_>> {
        Ok(Transaction::new_unchecked(
            &self.db,
            TransactionBehavior::Immediate,
        )?)
    }
    pub fn folder(&self, rev: &str) -> Result<PathBuf> {
        let seal: String = self
            .db
            .query_row("SELECT seal FROM revisions WHERE rev=?", [rev], |r| {
                r.get(0)
            })
            .optional()?
            .context("Unknown revision")?;
        ensure!(
            seal.len() == 64 && seal.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid revision seal"
        );
        Ok(self.root.join("packages").join(seal))
    }
    pub fn stored(&self, rev: &str) -> Result<Vec<u8>> {
        let root = self.folder(rev)?;
        let raw = files::read_list(&root.join("Project.ml"))?;
        ensure!(root.ends_with(files::sha(&raw)), "Revision digest mismatch");
        Ok(raw)
    }
    pub fn verify(&self, rev: &str) -> Result<Value> {
        let raw = self.stored(rev)?;
        let package = Package::decode(&raw)?;
        ensure!(package.revision == rev, "Wrong revision");
        package.verify(&self.folder(rev)?)?;
        Ok(json!({"verified":package.files().count(),"revision":rev}))
    }
    pub fn pin(&self, rev: &str) -> Result<Value> {
        if !self.has(rev)? {
            return Ok(json!({"revision":rev,"state":"absent","pinned":false}));
        }
        Ok(match self.verify(rev) {
            Ok(mut v) => {
                v["state"] = json!("verified");
                v["pinned"] = json!(true);
                v
            }
            Err(e) => {
                json!({"revision":rev,"state":"damaged","pinned":false,"reason":format!("{e:#}")})
            }
        })
    }
    pub fn has(&self, rev: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE rev=?)",
            [rev],
            |r| r.get(0),
        )?)
    }
    pub fn head(&self, project: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row("SELECT rev FROM heads WHERE project=?", [project], |r| {
                r.get(0)
            })
            .optional()?)
    }
    pub fn history(&self) -> Result<Value> {
        rows(
            &self.db,
            "SELECT r.project,r.rev,r.created,r.rev=h.rev AS current FROM revisions r
        JOIN heads h ON r.project=h.project ORDER BY r.rowid DESC",
            [],
        )
    }
    pub fn choose(&self, rev: &str, expected: &str) -> Result<Value> {
        let _lock = self.exclusive()?;
        self.verify(rev)?;
        let db = self.transaction()?;
        ensure!(db.execute("UPDATE heads SET rev=? WHERE project=(SELECT project FROM revisions WHERE rev=?) AND rev=?",
                   [rev,rev,expected])?==1,"Head changed. Review both versions again");
        audit(
            &db,
            "operator",
            "choose",
            &json!({"new":rev,"previous":expected}),
        )?;
        db.commit()?;
        Ok(json!({"current":rev,"retained":expected}))
    }
    pub fn access(&self, table: &str, id: &str, enabled: bool) -> Result<Value> {
        let db = self.transaction()?;
        match table {
            "person" if !id.is_empty() => set_person(&db, id, enabled)?,
            "grant" => {
                ensure!(
                    db.execute(
                        "UPDATE grants SET enabled=? WHERE id=?",
                        params![enabled, id]
                    )? == 1,
                    "Unknown grant"
                );
                db.execute("DELETE FROM sessions WHERE grant_id=?", [id])?;
            }
            _ => anyhow::bail!("Expected person or grant"),
        }
        let result = json!({"id":id,"enabled":enabled});
        audit(&db, "operator", table, &result)?;
        db.commit()?;
        Ok(result)
    }

    pub fn checkout(&self, rev: &str, output: &Path) -> Result<Value> {
        self.verify(rev)?;
        let raw = self.stored(rev)?;
        let p = Package::decode(&raw)?;
        let source = self.folder(rev)?;
        let dest = files::external(&self.root, output)?;
        for (_, record) in p.files() {
            files::transfer(&source, &dest, record)?;
        }
        files::write_new(&dest.join("Project.ml"), &raw)?;
        Ok(json!({"files":p.files().count(),"revision":rev}))
    }

    pub fn publish(&self, manifest: &Path, limit: Option<u64>, dry: bool) -> Result<Value> {
        let path = std::path::absolute(manifest)?;
        let raw = files::read_list(&path)?;
        let p = Package::decode(&raw)?;
        if dry {
            return Ok(summary(&p, "estimate"));
        }
        ensure!(
            limit.is_none_or(|n| p.bytes <= n),
            "Job exceeds byte budget"
        );
        let _lock = self.exclusive()?;
        self.publish_locked(&p, path.parent().context("Missing package root")?, None)
    }

    pub fn publish_locked(
        &self,
        p: &Package<'_>,
        source: &Path,
        edit: Option<&str>,
    ) -> Result<Value> {
        if self.has(p.revision)? {
            ensure!(
                self.stored(p.revision)? == p.raw,
                "Existing revision has different content"
            );
            self.verify(p.revision)?;
            return Ok(summary(p, "already stored"));
        }
        let pending: Option<String> = self
            .db
            .query_row("SELECT id FROM edits WHERE revision=?", [p.revision], |r| {
                r.get(0)
            })
            .optional()?;
        ensure!(
            pending.as_deref() == edit,
            "Use edit recover for a journaled revision"
        );
        for parent in p.parents() {
            if self.has(parent)? {
                let raw = self.stored(parent)?;
                let old = Package::decode(&raw)?;
                ensure!(old.revision == parent, "Wrong parent revision");
                p.check_parent(&old)?;
            }
        }
        self.install(p, source, edit)?;
        let db = self.transaction()?;
        let head = self.head(p.project)?;
        let mut conflict = head
            .as_deref()
            .is_some_and(|rev| !p.parents().any(|parent| parent == rev));
        let mut result = summary(p, "current");
        if let Some(id) = edit {
            conflict = crate::edits::finish(&db, id, p, head.as_deref())?;
        } else if head.is_some() && !conflict && overlaps(&db, p)? {
            conflict = true;
            result["reason"] = json!("active file lock");
        }
        db.execute(
            "INSERT INTO revisions VALUES(?,?,?,?)",
            params![p.revision, p.project, p.seal, now()],
        )?;
        {
            let mut insert = db.prepare(
                "INSERT INTO assets(rev,fid,asset,name,path,digest) VALUES(?,?,?,?,?,?)",
            )?;
            for (id, record) in p.files() {
                insert.execute([
                    p.revision,
                    id,
                    record.get("asset"),
                    record.get("name"),
                    record.get("path"),
                    record.get("sha256"),
                ])?;
            }
        }
        if conflict {
            result["state"] = json!("conflict");
        } else {
            db.execute(
                "INSERT OR REPLACE INTO heads VALUES(?,?)",
                [p.project, p.revision],
            )?;
        }
        result["previous"] = json!(head);
        audit(&db, "operator", "publish", &result)?;
        db.commit()?;
        Ok(result)
    }

    fn install(&self, p: &Package<'_>, source: &Path, edit: Option<&str>) -> Result<()> {
        let packages = self.root.join("packages");
        let staging = self.root.join("staging");
        let dest = packages.join(&p.seal);
        let mut stage = staging.join(&p.seal);
        if dest.try_exists()? {
            ensure!(
                files::read_list(&dest.join("Project.ml"))? == p.raw,
                "Interrupted list differs"
            );
            p.verify(&dest)?;
        } else {
            if let Some(id) = edit {
                ensure!(
                    source == stage || source == crate::edits::pending(self, id)?,
                    "Wrong edit staging directory"
                );
                stage = source.to_path_buf();
            }
            files::mkdir(&stage)?;
            for (_, f) in p.files() {
                files::transfer(source, &stage, f)?;
            }
            let manifest = stage.join("Project.ml");
            if !manifest.try_exists()? {
                files::write_new(&manifest, p.raw)?;
            }
            ensure!(files::read_list(&manifest)? == p.raw, "Staged list differs");
            files::sync_dir(&stage)?;
            fs::rename(&stage, &dest)?;
        }
        files::sync_dir(&packages)?;
        files::sync_dir(&staging)
    }
}

pub fn summary(p: &Package<'_>, state: &str) -> Value {
    json!({"revision":p.revision,"project":p.project,"bytes":p.bytes,"files":p.files().count(),"state":state})
}

fn overlaps(db: &Connection, p: &Package<'_>) -> Result<bool> {
    let mut stmt = db.prepare(
        "SELECT e.path,a.fid,a.digest FROM edits e JOIN assets a ON a.rev=e.base AND a.path=e.path
        WHERE e.project=? AND e.state IN ('open','ready') AND e.fence IS NULL AND e.expires>?
        AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=e.id)",
    )?;
    let mut active = stmt.query(params![p.project, now()])?;
    let files: BTreeMap<_, _> = p
        .files()
        .map(|(id, r)| (r.get("path"), (id, r.get("sha256"))))
        .collect();
    while let Some(row) = active.next()? {
        let path: String = row.get(0)?;
        let id: String = row.get(1)?;
        let digest: String = row.get(2)?;
        if files.get(path.as_str()) != Some(&(id.as_str(), digest.as_str())) {
            return Ok(true);
        }
    }
    Ok(false)
}
