use super::{
    DENIED, Reply,
    access::{Grant, access, blocked},
    header as request_header,
    identity::Profile,
    ok, query,
};
use crate::{
    files, loopback,
    media::{catalogue, search},
    policy,
    vault::{Vault, audit},
};
use anyhow::{Context, Result, ensure};
use axum::{
    body::Body,
    http::{Response, header, request::Parts},
};
use futures_util::stream;
use hashlink::LinkedHashMap;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};
use tokio::task::spawn_blocking;

pub(super) struct Asset {
    path: PathBuf,
    pub digest: String,
    pub info: Value,
}
pub(super) fn asset(db: &Connection, rev: &str, fid: &str) -> Result<Asset> {
    Ok(db.query_row(
        "SELECT path,digest,info FROM assets WHERE rev=? AND fid=?",
        [rev, fid],
        |r| {
            Ok(Asset {
                path: PathBuf::from(r.get::<_, String>(0)?),
                digest: r.get(1)?,
                info: r.get(2)?,
            })
        },
    )?)
}

fn metadata(g: &Grant, fid: &str, rules: &Value, info: &Value) -> catalogue::Fields {
    let sharing = &info["sharing"];
    let approval = sharing.get("approval").unwrap_or(&sharing["token"]);
    if !approval.is_string() || g.scope["approvals"][fid] != *approval || blocked(rules, "metadata")
    {
        return catalogue::Fields::new();
    }
    let mut fields = catalogue::approved(&g.rev, fid, info);
    fields.retain(|key, _| {
        g.scope["fields"]
            .as_array()
            .is_some_and(|list| list.iter().any(|k| k == key))
    });
    fields
}

fn reference<'a>(db: &Connection, g: &Grant, r: &'a Value) -> Result<Option<(&'a str, &'a str)>> {
    let rev = r["rev"].as_str().context(DENIED)?;
    let fid = r["fid"].as_str().context(DENIED)?;
    let rules = policy::explain(db, rev, fid, g.subject.as_deref())?;
    Ok((!blocked(&rules, "view")).then_some((rev, fid)))
}

pub(super) fn collection(v: &Vault, profile: &Profile, req: &Parts) -> Result<Reply> {
    let db = v.db.unchecked_transaction()?;
    let g = access(&db, req, profile, None)?;
    let q = search::fold(&query(req, "q")?.unwrap_or_default());
    let mut items = vec![];
    for (n, (fid, rules)) in g.files.iter().enumerate() {
        let info = asset(&db, &g.rev, fid)?.info;
        let fields = metadata(&g, fid, rules, &info);
        let name = fields
            .get("meta.title")
            .map(search::display)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Item {}", n + 1));
        if !q.is_empty()
            && !search::fold(&name).contains(&q)
            && !fields
                .values()
                .any(|v| search::fold(&search::display(v)).contains(&q))
        {
            continue;
        }
        // Keep original slot numbers. A revoked reference cannot redirect an
        // existing player to the next version in the list.
        let mut refs = vec![];
        let mut slots = vec![];
        if let Some(list) = g.scope["references"][fid].as_array() {
            for (slot, r) in list.iter().enumerate() {
                if let Some((rev, _)) = reference(&db, &g, r)? {
                    refs.push(rev);
                    slots.push(slot);
                }
            }
        }
        items.push(json!({
            "id": fid, "name": name, "mode": info["mode"], "wave": info["waveform"],
            "metadata": fields, "references": refs, "referenceSlots": slots,
            "original": g.permits(fid, "original"),
            "proxy": g.permits(fid, "proxy"),
            "attachments": g.permits(fid, "attachments")
        }));
    }
    let all = |k: &str| !items.is_empty() && items.iter().all(|item| item[k] == true);
    ok(&json!({
        "review": g.id, "title": g.brand, "revision": g.rev, "role": g.role,
        "theme": g.scope["theme"].as_str().unwrap_or("teal"),
        "message": g.scope["message"].as_str().unwrap_or_default(),
        "items": items, "handle": g.handle,
        "original": all("original"), "proxy": all("proxy"), "attachments": all("attachments")
    }))
}

// Reuse a successful check only for the same open-file identity and digest.
// Never cache a path or a permission. Reject a file changed during hashing.
#[derive(PartialEq, Eq, Hash)]
struct Stamp(u64, u64, u64, i64, i64, i64, i64);
fn stamp(file: &File) -> Result<Stamp> {
    let m = file.metadata()?;
    Ok(Stamp(
        m.dev(),
        m.ino(),
        m.size(),
        m.ctime(),
        m.ctime_nsec(),
        m.mtime(),
        m.mtime_nsec(),
    ))
}
static VERIFIED: LazyLock<Mutex<LinkedHashMap<Stamp, String>>> =
    LazyLock::new(|| Mutex::new(LinkedHashMap::new()));
fn verified(root: &Path, path: &Path, digest: &str) -> Result<File> {
    let file = files::regular(root, path)?;
    let before = stamp(&file)?;
    let known = VERIFIED
        .lock()
        .is_ok_and(|mut cache| cache.to_back(&before).is_some_and(|d| d == digest));
    if !known {
        let hash = files::stream(file.try_clone()?, std::io::sink(), before.2, false)?;
        ensure!(hash.digest == digest && before == stamp(&file)?, DENIED);
        if let Ok(mut cache) = VERIFIED.lock() {
            cache.insert(before, hash.digest);
            if cache.len() > 256 {
                cache.pop_front();
            }
        }
    }
    Ok(file)
}

impl Asset {
    fn playable(&self) -> &'static str {
        if self.info["mode"] == "video" {
            "proxy.mp4"
        } else {
            "poster.jpg"
        }
    }
    fn preview(&self, v: &Vault, name: &str) -> Result<File> {
        let render = self.info["render"].as_str().context(DENIED)?;
        ensure!(
            render.len() == 64 && render.bytes().all(|b| b.is_ascii_hexdigit()),
            DENIED
        );
        let path = Path::new("renders").join(render).join(name);
        verified(
            &v.root,
            &path,
            self.info["artifacts"][name].as_str().context(DENIED)?,
        )
    }
    fn original(&self, v: &Vault, rev: &str) -> Result<File> {
        verified(&v.folder(rev)?, &self.path, &self.digest)
    }
    pub fn approve(&self, v: &Vault, rev: &str) -> Result<()> {
        self.preview(v, self.playable())?;
        self.original(v, rev)?;
        Ok(())
    }
}

fn body(mut file: File, start: u64, stop: u64) -> Result<Body> {
    file.seek(SeekFrom::Start(start))?;
    let chunks = stream::try_unfold((file, stop - start), |(mut file, left)| async move {
        if left == 0 {
            return Ok::<_, anyhow::Error>(None);
        }
        spawn_blocking(move || {
            let size = left.min(128 * 1024);
            let mut buf = vec![0; usize::try_from(size)?];
            file.read_exact(&mut buf)?;
            Ok(Some((buf, (file, left - size))))
        })
        .await?
    });
    Ok(Body::from_stream(chunks))
}

fn send(req: &Parts, file: File, mime: &str, download: Option<&str>) -> Result<Reply> {
    let size = file.metadata()?.len();
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes");
    let (start, stop) = if let Some(range) = request_header(req, "range")? {
        let Some((a, b)) = loopback::interval(range, size) else {
            return Ok(response
                .status(416)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Body::empty())?);
        };
        response = response
            .status(206)
            .header(header::CONTENT_RANGE, format!("bytes {a}-{}/{size}", b - 1));
        (a, b)
    } else {
        (0, size)
    };
    if let Some(name) = download {
        response = response.header(
            header::CONTENT_DISPOSITION,
            format!(
                "attachment; filename*=UTF-8''{}",
                utf8_percent_encode(name, NON_ALPHANUMERIC)
            ),
        );
    }
    let data = if req.method == "HEAD" {
        Body::empty()
    } else {
        body(file, start, stop)?
    };
    Ok(response
        .header(header::CONTENT_LENGTH, stop - start)
        .body(data)?)
}

pub(super) fn read(
    v: &Vault,
    profile: &Profile,
    req: &Parts,
    fid: &str,
    kind: &str,
    slot: Option<usize>,
) -> Result<Reply> {
    let db = v.db.unchecked_transaction()?;
    let g = access(&db, req, profile, Some(fid))?;
    let item = if let Some(n) = slot {
        let (rev, key) = reference(&db, &g, &g.scope["references"][fid][n])?.context(DENIED)?;
        asset(&db, rev, key)?
    } else {
        asset(&db, &g.rev, fid)?
    };
    if kind == "original" {
        ensure!(g.permits(fid, "original"), DENIED);
        let file = item.original(v, &g.rev)?;
        audit(&db, &g.id, "original", &json!(fid))?;
        db.commit()?;
        return send(
            req,
            file,
            "application/octet-stream",
            Some(
                item.path
                    .file_name()
                    .context(DENIED)?
                    .to_str()
                    .context(DENIED)?,
            ),
        );
    }
    let name = match kind {
        "reference" if slot.is_some() => item.playable(),
        "video" => "proxy.mp4",
        "poster" => "poster.jpg",
        "wave" => "wave.png",
        "download" if g.permits(fid, "proxy") => "proxy.mp4",
        _ => return Err(DENIED.into()),
    };
    let file = item.preview(v, name)?;
    let mime = match name {
        "proxy.mp4" => "video/mp4",
        "poster.jpg" => "image/jpeg",
        _ => "image/png",
    };
    if kind == "download" {
        audit(&db, &g.id, "proxy", &json!(fid))?;
    }
    db.commit()?;
    send(req, file, mime, (kind == "download").then_some(name))
}
