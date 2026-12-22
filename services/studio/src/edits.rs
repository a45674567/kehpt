//! File leases and remote submissions. A prepared package is durable before the database records
//! its seal. Publication and its receipt then share a single transaction.
use crate::{
    files,
    manifest::Package,
    sync,
    vault::{Vault, audit, now, rows},
};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use oml_rust::wire::{Record, Records, encode};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Write,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Subcommand)]
pub enum Edit {
    /// Reserve a sidecar, document or edit in the current revision.
    Begin {
        rev: String,
        path: String,
        #[arg(long)]
        editor: String,
        #[arg(long,default_value_t=1800,value_parser=clap::value_parser!(i64).range(1..=86400))]
        ttl: i64,
        #[arg(long)]
        confirm_dependencies: bool,
    },
    Status {
        id: Option<String>,
    },
    Renew {
        id: String,
        #[arg(long,default_value_t=1800,value_parser=clap::value_parser!(i64).range(1..=86400))]
        ttl: i64,
    },
    Release {
        id: String,
    },
    Save {
        id: String,
        file: PathBuf,
    },
    Recover {
        id: String,
    },
}

pub fn run(v: &Vault, cmd: &Edit) -> Result<Value> {
    match cmd {
        Edit::Begin {
            rev,
            path,
            editor,
            ttl,
            confirm_dependencies,
        } => begin(v, rev, path, editor, *ttl, *confirm_dependencies),
        Edit::Status { id } => status(&v.db, id.as_deref()),
        Edit::Release { id } => modify(v, id, None),
        Edit::Renew { id, ttl } => modify(v, id, Some(*ttl)),
        Edit::Save { id, file } => save(v, id, Some(Input::Local(file))),
        Edit::Recover { id } => save(v, id, None),
    }
}

pub(crate) fn local(v: &Vault) -> Result<()> {
    let mut mounts = BTreeSet::new();
    for name in ["", "staging", "packages", "workspace.sqlite3"] {
        let fd = File::open(v.root.join(name))?;
        let text = fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))?;
        let id = text
            .lines()
            .find_map(|line| line.strip_prefix("mnt_id:"))
            .context("Unknown mount ID")?;
        mounts.insert(id.trim().to_owned());
    }
    let data = fs::read("/proc/self/mountinfo")?;
    let supported = String::from_utf8_lossy(&data).lines().any(|line| {
        line.split_whitespace()
            .next()
            .is_some_and(|id| mounts.contains(id))
            && line
                .split_once(" - ")
                .and_then(|(_, right)| right.split_whitespace().next())
                .is_some_and(|k| matches!(k, "overlay" | "ext4" | "xfs" | "btrfs" | "zfs"))
    });
    ensure!(
        mounts.len() == 1 && supported,
        "Use a single supported local Linux filesystem for edits"
    );
    Ok(())
}

fn active(db: &Connection, editor: &str) -> Result<()> {
    ensure!(
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM people WHERE subject=? AND active=1)",
            [editor],
            |row| row.get::<_, bool>(0)
        )?,
        "Inactive editor"
    );
    Ok(())
}

fn job(db: &Connection, id: &str) -> Result<Value> {
    let mut result = rows(
        db,
        "SELECT e.*,t.id IS NOT NULL AS remote FROM edits e
            LEFT JOIN sync_tickets t ON t.id=e.id WHERE e.id=?",
        [id],
    )?;
    result
        .as_array_mut()
        .and_then(Vec::pop)
        .context("Unknown edit")
}

fn text<'a>(row: &'a Value, key: &str) -> Result<&'a str> {
    row[key]
        .as_str()
        .with_context(|| format!("Missing edit {key}"))
}

fn explain(row: &mut Value) -> Result<()> {
    row.as_object_mut().context("Invalid edit")?.remove("seal");
    let pending = matches!(text(row, "state")?, "open" | "ready");
    if pending
        && row["fence"].is_null()
        && row["expires"].as_i64().context("Missing expiration")? <= now()
    {
        row["fence"] = json!("expired");
    }
    row["holdsLock"] = json!(row["remote"] == 0 && pending && row["fence"].is_null());
    Ok(())
}

fn receipt(db: &Connection, id: &str, action: &str) -> Result<Value> {
    let mut result = job(db, id)?;
    explain(&mut result)?;
    audit(db, text(&result, "editor")?, action, &result)?;
    Ok(result)
}

fn status(db: &Connection, id: Option<&str>) -> Result<Value> {
    let mut result = rows(
        db,
        "SELECT e.*,h.rev AS head,t.id IS NOT NULL AS remote FROM edits e
         LEFT JOIN sync_tickets t ON t.id=e.id JOIN heads h ON e.project=h.project
         WHERE (?1 IS NULL OR e.id=?1) ORDER BY e.rowid DESC",
        [id],
    )?;
    let entries = result.as_array_mut().context("Missing jobs")?;
    for item in entries.iter_mut() {
        explain(item)?;
    }
    if id.is_some() {
        return entries.pop().context("Unknown edit");
    }
    Ok(result)
}

pub(crate) fn target<'a>(
    package: &Package<'a>,
    rev: &str,
    key: &str,
    media: bool,
) -> Result<&'a str> {
    ensure!(package.revision == rev, "Base list changed");
    let (id, _) = package
        .files()
        .find(|(_, r)| {
            r.get("path") == key
                && match r.get("role") {
                    "sidecar" | "document" => true,
                    "edit" => !media,
                    "original" => media,
                    _ => false,
                }
        })
        .context("Select a supported file for this edit mode")?;
    ensure!(
        !package
            .files()
            .any(|(_, r)| r.values("derivedFrom").any(|k| k == id)),
        "Regenerate dependent media in a complete package"
    );
    Ok(id)
}

fn begin(
    v: &Vault,
    rev: &str,
    key: &str,
    editor: &str,
    ttl: i64,
    confirmed: bool,
) -> Result<Value> {
    local(v)?;
    let bytes = v.stored(rev)?;
    let package = Package::decode(&bytes)?;
    let fid = target(&package, rev, key, false)?;
    ensure!(
        confirmed || package.graph()[fid].get("role") != "edit",
        "Confirm the edit keeps its existing media dependencies"
    );
    let id = Uuid::new_v4().simple().to_string();
    let tx = v.transaction()?;
    active(&tx, editor)?;
    ensure!(
        v.head(package.project)?.as_deref() == Some(rev),
        "Choose the current revision"
    );
    let stamp = now();
    tx.execute("UPDATE edits SET fence='expired' WHERE project=? AND path=? AND state IN ('open','ready')
        AND fence IS NULL AND expires<=? AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=edits.id)",
        params![package.project,key,stamp])?;
    let owner: Option<String> = tx
        .query_row(
            "SELECT editor FROM edits WHERE project=? AND path=? AND state IN ('open','ready')
        AND fence IS NULL AND NOT EXISTS(SELECT 1 FROM sync_tickets t WHERE t.id=edits.id)",
            [package.project, key],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(owner) = owner {
        anyhow::bail!("File already locked by {owner}");
    }
    tx.execute(
        "INSERT INTO edits(id,project,base,path,editor,expires,state) VALUES(?,?,?,?,?,?,'open')",
        params![id, package.project, rev, key, editor, stamp + ttl],
    )?;
    let result = receipt(&tx, &id, "edit-begin")?;
    tx.commit()?;
    Ok(result)
}

fn modify(v: &Vault, id: &str, ttl: Option<i64>) -> Result<Value> {
    let tx = v.transaction()?;
    let row = job(&tx, id)?;
    ensure!(row["remote"] == 0, "Use sync revoke for a remote ticket");
    ensure!(
        row["state"] == "open",
        "Only open edits can be renewed or released"
    );
    let action = if let Some(ttl) = ttl {
        active(&tx, text(&row, "editor")?)?;
        let stamp = now();
        ensure!(
            tx.execute(
                "UPDATE edits SET expires=? WHERE id=? AND expires>? AND fence IS NULL",
                params![stamp + ttl, id, stamp]
            )? == 1,
            "Stale lease"
        );
        "edit-renew"
    } else {
        tx.execute("UPDATE edits SET state='released' WHERE id=?", [id])?;
        "edit-release"
    };
    let result = receipt(&tx, id, action)?;
    tx.commit()?;
    Ok(result)
}

pub fn pending(v: &Vault, id: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid edit ID"
    );
    Ok(v.root.join("staging").join(format!("edit-{id}")))
}

pub(crate) fn fingerprint(file: &File) -> Result<(u64, u64, u64, i64, i64, i64, i64)> {
    let m = file.metadata()?;
    Ok((
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    ))
}

fn capture(path: &Path, out: impl Write) -> Result<files::Hashes> {
    let path = std::path::absolute(path)?;
    let open = || {
        files::regular(
            path.parent().context("Missing input parent")?,
            Path::new(path.file_name().context("Missing input name")?),
        )
    };
    let file = open()?;
    let before = fingerprint(&file)?;
    let hashes = files::stream(file.try_clone()?, out, before.2, true)?;
    ensure!(
        before == fingerprint(&file)? && before == fingerprint(&open()?)?,
        "Input changed during save"
    );
    Ok(hashes)
}

fn fresh() -> String {
    Uuid::new_v4().urn().to_string()
}

fn rewrite(p: &Package<'_>, old: &str, hashes: &files::Hashes) -> Result<String> {
    let graph = p.graph();
    let file = fresh();
    let copy = fresh();
    let revision = fresh();
    let size = hashes.size.to_string();
    let stamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let removed: BTreeSet<_> = graph
        .iter()
        .filter_map(|(&id, r)| (r.kind == "copy" && r.get("file") == old).then_some(id))
        .collect();
    let mut updated = Records::new();
    for (&id, r) in graph {
        if removed.contains(r.get("copy")) || (removed.contains(id) && r.get("store") != "package")
        {
            continue;
        }
        let mut next = Record::new(r.kind, &[]);
        for (field, value) in r.fields() {
            let new = match field {
                "parent" if r.kind == "project" => continue,
                "revision" if r.kind == "project" => &revision,
                "published" if r.kind == "project" => value.max(stamp.as_str()),
                "size" if id == old => &size,
                "sha256" if id == old => &hashes.digest,
                "sha512" if id == old => hashes.extra.as_deref().context("Missing SHA-512")?,
                "method" if id == old => continue,
                "discovery" if id == old => "manual",
                "file" | "requires" | "alternative" if value == old => &file,
                _ => value,
            };
            next.add(field, new);
        }
        if r.kind == "project" {
            next.add("parent", p.revision);
        }
        let key = if id == old {
            file.as_str()
        } else if removed.contains(id) {
            copy.as_str()
        } else {
            id
        };
        updated.insert(key, next);
    }
    let result = encode(&updated);
    ensure!(result.len() <= 16 * 1024 * 1024, "Oversized list");
    Package::decode(result.as_bytes())?.check_parent(p)?;
    Ok(result)
}

#[derive(Clone, Copy)]
pub(crate) enum Input<'a> {
    Local(&'a Path),
    Submission(&'a [u8]),
    Media(&'a str),
}
impl Input<'_> {
    fn digest(self) -> Result<String> {
        match self {
            Self::Local(path) => Ok(capture(path, std::io::sink())?.digest),
            Self::Submission(data) => Ok(files::sha(data)),
            Self::Media(digest) => Ok(digest.to_owned()),
        }
    }
}

fn candidate(
    v: &Vault,
    row: &Value,
    input: Input<'_>,
    stage: &Path,
) -> Result<(String, String, String)> {
    let base = text(row, "base")?;
    let key = text(row, "path")?;
    let source = v.folder(base)?;
    let bytes = v.stored(base)?;
    let package = Package::decode(&bytes)?;
    let old = target(&package, base, key, matches!(input, Input::Media(_)))?;
    let record = &package.graph()[old];
    files::verify(&source, record, std::io::sink())?;
    let dest = stage.join(key);
    let parent = dest.parent().context("Missing staging directory")?;
    fs::create_dir_all(parent)?;
    let out = File::create_new(&dest)?;
    let hashes = match input {
        Input::Local(path) => capture(path, &out)?,
        Input::Submission(data) => {
            use sha2::{Digest, Sha512};
            (&out).write_all(data)?;
            files::Hashes {
                digest: files::sha(data),
                extra: Some(format!("{:x}", Sha512::digest(data))),
                size: data.len() as u64,
            }
        }
        Input::Media(digest) => sync::capture(v, text(row, "id")?, digest, &source, key, &out)?,
    };
    out.sync_all()?;
    ensure!(hashes.digest != record.get("sha256"), "Unchanged file");
    let data = rewrite(&package, old, &hashes)?;
    let next = Package::decode(data.as_bytes())?;
    for (id, f) in package.files() {
        if id != old {
            files::transfer(&source, stage, f)?;
        }
    }
    let (_, replacement) = next
        .files()
        .find(|(_, r)| r.get("path") == key)
        .context("Missing replacement")?;
    files::verify(stage, replacement, std::io::sink())?;
    files::write_new(&stage.join("Project.ml"), data.as_bytes())?;
    for dir in parent.ancestors().take_while(|p| p.starts_with(stage)) {
        files::sync_dir(dir)?;
    }
    files::sync_dir(&v.root.join("staging"))?;
    Ok((next.revision.to_owned(), next.seal, hashes.digest))
}

fn prepare(v: &Vault, row: &Value, input: Input<'_>) -> Result<()> {
    let id = text(row, "id")?;
    let stage = pending(v, id)?;
    if stage.try_exists()? {
        ensure!(
            stage.symlink_metadata()?.is_dir()
                && !matches!(input,Input::Local(path) if path.canonicalize()?.starts_with(&stage)),
            "Move input outside staging"
        );
        fs::remove_dir_all(&stage)?;
    }
    files::mkdir(&stage)?;
    let (rev, seal, digest) = candidate(v, row, input, &stage).inspect_err(|_| {
        let _ = fs::remove_dir_all(&stage);
    })?;
    let db = v.transaction()?;
    let editor = text(row, "editor")?;
    if row["remote"] == 1 {
        sync::check(&db, id)?;
    }
    active(&db, editor)?;
    ensure!(
        db.execute(
            "UPDATE edits SET state='ready',revision=?,seal=?,digest=? WHERE id=? AND state='open'",
            params![rev, seal, digest, id]
        )? == 1,
        "Lease released or revoked during save"
    );
    audit(
        &db,
        editor,
        "edit-ready",
        &json!({"id":id,"revision":rev,"digest":digest}),
    )?;
    db.commit()?;
    Ok(())
}

pub fn finish(db: &Connection, id: &str, p: &Package<'_>, head: Option<&str>) -> Result<bool> {
    let row = job(db, id)?;
    // Recheck the account, grant, file policy, expiry and any competing
    // local lease within the same transaction as head and receipt updates.
    let lock = if row["remote"] == 1 {
        sync::check_promotion(db, id)?
    } else {
        None
    };
    ensure!(
        row["state"] == "ready"
            && row["revision"] == p.revision
            && row["seal"] == p.seal
            && row["project"] == p.project,
        "Unapproved or revoked save"
    );
    active(db, text(&row, "editor")?)?;
    let reason = if Some(text(&row, "base")?) == head {
        row["fence"]
            .as_str()
            .or(lock)
            .or_else(|| (row["expires"].as_i64().is_some_and(|n| n <= now())).then_some("expired"))
    } else {
        Some("head changed")
    };
    let state = if reason.is_some() {
        "conflict"
    } else {
        "current"
    };
    db.execute(
        "UPDATE edits SET state=?,fence=?,previous=? WHERE id=?",
        params![state, reason, head, id],
    )?;
    receipt(db, id, "edit-save")?;
    Ok(reason.is_some())
}

pub(crate) fn save(v: &Vault, id: &str, input: Option<Input<'_>>) -> Result<Value> {
    local(v)?;
    let _lock = v.exclusive()?;
    let mut row = job(&v.db, id)?;
    let remote = matches!(input, Some(Input::Submission(_) | Input::Media(_)));
    ensure!(
        (row["remote"] == 1) == remote,
        "Use the matching submission channel"
    );
    if remote {
        let grant = sync::check(&v.db, id)?;
        ensure!(
            (grant["media"] == 1) == matches!(input, Some(Input::Media(_))),
            "Wrong ticket mode"
        );
    }
    ensure!(
        matches!(
            text(&row, "state")?,
            "open" | "ready" | "current" | "conflict"
        ),
        "Released or revoked edit"
    );
    if row["state"] == "open" {
        prepare(
            v,
            &row,
            input.context("No prepared save. Retry with the working file")?,
        )?;
        row = job(&v.db, id)?;
    } else if let Some(input) = input {
        ensure!(
            input.digest()? == text(&row, "digest")?,
            "Different bytes require a new edit"
        );
    }
    if matches!(text(&row, "state")?, "current" | "conflict") {
        v.verify(text(&row, "revision")?)?;
    } else {
        ensure!(row["state"] == "ready", "Revoked edit");
        let seal = text(&row, "seal")?;
        ensure!(
            seal.len() == 64 && seal.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid seal"
        );
        let mut path = v.root.join("packages").join(seal);
        if !path.try_exists()? {
            path = v.root.join("staging").join(seal);
        }
        if !path.try_exists()? {
            path = pending(v, id)?;
        }
        let data = files::read_list(&path.join("Project.ml"))?;
        let p = Package::decode(&data)?;
        ensure!(
            p.seal == seal && p.revision == text(&row, "revision")?,
            "Journaled manifest changed"
        );
        v.publish_locked(&p, &path, Some(id))?;
    }
    status(&v.db, Some(id))
}
