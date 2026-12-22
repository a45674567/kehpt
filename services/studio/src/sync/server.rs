//! Only a ticket's assigned bytes and scoped receipt are addressable. Keep
//! filesystem and database work off the async runtime and recheck authority
//! after long operations as well as inside the edit journal.
use super::{
    LIMIT,
    access::{self, Denied},
    blocks::{self, Plan},
    transport::Endpoint,
};
use crate::{
    edits::{self, Input},
    files, loopback,
    manifest::Package,
    vault::Vault,
};
use anyhow::{Context, Result, ensure};
use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Request, Response, header},
};
use hyper::body::Incoming;
use rusqlite::params;
use serde_json::{Value, json};
use std::{io::Write, path::Path, sync::Arc};
use tokio::{net::TcpListener, task::spawn_blocking};

type Reply = Response<Body>;
#[derive(Debug, Copy, Clone)]
struct Reject(u16, &'static str);
impl std::fmt::Display for Reject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::error::Error for Reject {}
const BUSY: Reject = Reject(503, "Coordinator storage unavailable");
const INVALID: Reject = Reject(409, "Media transfer rejected");
const TOO_LARGE: Reject = Reject(413, "Invalid file size");
const BAD_BODY: Reject = Reject(400, "File verification failed");

fn json_reply(status: u16, value: &Value) -> Result<Reply> {
    Ok(Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(value)?))?)
}
fn error(err: &anyhow::Error) -> Reply {
    let Reject(code, message) = if super::full(err) {
        Reject(
            507,
            "Coordinator storage full. Check the receipt and retry after freeing space.",
        )
    } else if err.is::<Denied>() {
        Reject(403, "Sync ticket unavailable")
    } else if err.is::<rusqlite::Error>() {
        BUSY
    } else {
        err.downcast_ref().copied().unwrap_or(BUSY)
    };
    json_reply(code, &json!({"detail":message})).expect("static response")
}
fn header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut fields = h.get_all(name).iter();
    let value = fields.next()?.to_str().ok()?;
    fields.next().is_none().then_some(value)
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Status,
    Source,
    Submit,
    Plan,
    Download(usize),
    Upload(usize),
    Complete,
}
impl Action {
    fn route(method: &str, path: &str) -> Result<Self> {
        let missing = Reject(404, "Not found");
        Ok(match (method, path) {
            ("GET", "/v1/submission") => Self::Status,
            ("GET", "/v1/source") => Self::Source,
            ("PUT", "/v1/submission") => Self::Submit,
            ("PUT", "/v1/plan") => Self::Plan,
            ("PUT", "/v1/complete") => Self::Complete,
            ("GET" | "PUT", p) if p.starts_with("/v1/blocks/") => {
                let n = p
                    .strip_prefix("/v1/blocks/")
                    .context(INVALID)?
                    .parse()
                    .context(INVALID)?;
                if method == "GET" {
                    Self::Download(n)
                } else {
                    Self::Upload(n)
                }
            }
            _ => return Err(missing.into()),
        })
    }
    fn cap(self) -> Option<u64> {
        match self {
            Self::Submit => Some(LIMIT),
            Self::Plan => Some(blocks::MAP_LIMIT),
            Self::Upload(_) => Some(blocks::BLOCK),
            Self::Complete => Some(64),
            _ => None,
        }
    }
}

struct RequestScope {
    id: String,
    token_hash: String,
    action: Action,
}
impl RequestScope {
    fn authorize(&self, v: &Vault) -> Result<Value> {
        let db = v.db.unchecked_transaction()?;
        ensure!(
            db.prepare("SELECT 1 FROM sync_tickets WHERE id=? AND token_hash=?")?
                .exists([&self.id, &self.token_hash])?,
            Denied
        );
        let row = access::check(&db, &self.id)?;
        let media = !matches!(self.action, Action::Submit | Action::Source);
        ensure!(
            self.action == Action::Status || (row["media"] == 1) == media,
            Denied
        );
        Ok(row)
    }

    fn receipt(&self, v: &Vault) -> Result<Reply> {
        let r = self.authorize(v)?;
        json_reply(
            200,
            &json!({"id":self.id,"base":r["base"],"path":r["path"],
            "state":r["state"],"revision":r["revision"],"digest":r["digest"]}),
        )
    }

    fn download(&self, v: &Vault, row: &Value) -> Result<Reply> {
        let rev = row["base"].as_str().context(Denied)?;
        let path = row["path"].as_str().context(Denied)?;
        let root = v.folder(rev)?;
        let mut stream = files::regular(&root, Path::new(path))?;
        let data = if let Action::Download(i) = self.action {
            let (media, _) = blocks::maps(&v.db, &self.id)?;
            media.source.read_part(&mut stream, i)?
        } else {
            let raw = v.stored(rev)?;
            let p = Package::decode(&raw)?;
            let fid = edits::target(&p, rev, path, false)?;
            ensure!(row["fid"] == fid, Denied);
            let record = &p.graph()[fid];
            let bytes = super::read(stream, LIMIT)?;
            ensure!(
                bytes.len() as u64 == record.get("size").parse::<u64>()?
                    && files::sha(&bytes) == record.get("sha256"),
                "Source changed"
            );
            bytes
        };
        self.authorize(v)?;
        Ok(Response::builder()
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_DISPOSITION, "attachment")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(Body::from(data))?)
    }

    fn media(&self, v: &Vault, data: &[u8]) -> Result<Reply> {
        let id = self.id.as_str();
        let tx = v.transaction()?;
        let row = access::check(&tx, id)?;
        let (media, plan) = blocks::maps(&tx, id)?;
        if self.action == Action::Complete {
            let p = plan.context(INVALID)?;
            ensure!(p.digest.as_bytes() == data, INVALID);
            tx.commit()?;
            edits::save(v, id, Some(Input::Media(&p.digest)))?;
            // Cleanup may be retried independently of the committed receipt.
            if let Err(e) = access::prune(v, Some(id))
                && !super::full(&e)
            {
                return Err(e);
            }
            return self.receipt(v);
        }
        ensure!(row["state"] == "open", INVALID);
        let result = match self.action {
            Action::Plan => {
                let candidate: Plan = serde_json::from_slice(data)?;
                candidate.validate(media.limit)?;
                ensure!(candidate.digest != media.source.digest, INVALID);
                if let Some(bound) = plan {
                    ensure!(bound == candidate, INVALID);
                } else {
                    tx.execute(
                        "UPDATE sync_media SET plan=? WHERE id=?",
                        params![serde_json::to_string(&candidate)?, id],
                    )?;
                }
                tx.commit()?;
                json!({"missing":candidate.missing(&v.db,id,&media)?})
            }
            Action::Upload(i) => {
                let plan = plan.context(INVALID)?;
                let (key, len) = plan.part(i)?;
                ensure!(
                    data.len() as u64 == len && !media.source.blocks.iter().any(|s| s == key),
                    INVALID
                );
                blocks::put(&tx, id, key, data)?;
                tx.commit()?;
                json!({})
            }
            _ => return Err(INVALID.into()),
        };
        self.authorize(v)?;
        json_reply(200, &result)
    }
    fn execute(&self, v: &Vault, data: &[u8]) -> Result<Reply> {
        match self.action {
            Action::Status => self.receipt(v),
            Action::Source | Action::Download(_) => {
                let row = self.authorize(v)?;
                self.download(v, &row)
                    .context(Reject(409, "Source unavailable"))
            }
            Action::Submit => {
                edits::save(v, &self.id, Some(Input::Submission(data))).context(Reject(
                    409,
                    "Save rejected. Check the ticket and queued file.",
                ))?;
                self.receipt(v)
            }
            _ => self.media(v, data).context(INVALID),
        }
    }
}

async fn body(headers: &HeaderMap, body: Incoming, cap: u64) -> Result<Bytes> {
    ensure!(
        header(headers, "content-type") == Some("application/octet-stream"),
        Reject(415, "Expected raw file bytes")
    );
    let length = header(headers, "content-length")
        .filter(|s| s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u64>().ok())
        .context(Reject(411, "Expected content length"))?;
    ensure!((1..=cap).contains(&length), TOO_LARGE);
    let bytes = to_bytes(Body::new(body), usize::try_from(length)?)
        .await
        .context(BAD_BODY)?;
    ensure!(
        bytes.len() as u64 == length
            && header(headers, "x-content-sha256") == Some(files::sha(&bytes).as_str()),
        BAD_BODY
    );
    Ok(bytes)
}
async fn handle(root: Arc<Path>, req: Request<Incoming>) -> Result<Reply> {
    let (req, incoming) = req.into_parts();
    let action = Action::route(req.method.as_str(), req.uri.path())?;
    let token = header(&req.headers, "authorization")
        .and_then(|h| h.strip_prefix("Bearer "))
        .context(Denied)?;
    let id = header(&req.headers, "x-edit-id")
        .context(Denied)?
        .to_owned();
    let scope = RequestScope {
        id,
        token_hash: files::sha(token.as_bytes()),
        action,
    };
    if let Some(max) = action.cap() {
        // Reject unauthorized uploads before allocating payload buffers. The
        // journal repeats authorization after any wait for the publication lock.
        let (scope, v) = spawn_blocking(move || -> Result<_> {
            let v = Vault::reopen(&root)?;
            scope.authorize(&v)?;
            Ok((scope, v))
        })
        .await??;
        let bytes = body(&req.headers, incoming, max).await?;
        spawn_blocking(move || scope.execute(&v, &bytes)).await?
    } else {
        spawn_blocking(move || scope.execute(&Vault::reopen(&root)?, &[])).await?
    }
}
pub fn serve(v: &Vault, endpoint: &Endpoint) -> Result<Value> {
    edits::local(v)?;
    let tls = endpoint.server()?;
    let scheme = if tls.is_some() { "https" } else { "http" };
    let root: Arc<Path> = Arc::from(v.root.as_path());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let listener = TcpListener::bind((endpoint.host, endpoint.port)).await?;
        println!(
            "{}",
            json!({"url":format!("{scheme}://{}/v1/",listener.local_addr()?)})
        );
        std::io::stdout().flush()?;
        let service = loopback::listen(listener, 16, tls, true, move |req| {
            let root = Arc::clone(&root);
            async move { handle(root, req).await.unwrap_or_else(|e| error(&e)) }
        });
        tokio::select! {
            result=service=>result?,
            signal=tokio::signal::ctrl_c()=>signal?,
        }
        Ok(json!({"stopped":true}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::{Ticket, queue};
    use std::fs;

    fn limit(v: &Vault) -> Result<()> {
        let pages: i64 = v.db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let max: i64 =
            v.db.query_row(&format!("PRAGMA max_page_count={pages}"), [], |r| r.get(0))?;
        ensure!(pages == max, "Database not limited");
        Ok(())
    }
    #[test]
    fn sqlite_full_leaves_no_partial_blocks_and_allows_retry() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let hub = Vault::open(&root.join("hub"))?;
        let client = Vault::open(&root.join("client"))?;
        let manifest =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/oml-review/Project.ml");
        let base = hub.publish(&manifest, None, false)?;
        let dest = root.join("ticket");
        hub.access("person", "alice", true)?;
        access::issue(
            &hub,
            base["revision"].as_str().context("revision")?,
            "data/Sequence.mp4",
            &dest,
            "alice",
            3600,
            Some(blocks::BLOCK),
        )?;
        let t = Ticket::load(&dest)?;
        let draft = root.join("draft");
        let bytes = vec![13u8; 512 * 1024];
        fs::write(&draft, &bytes)?;
        limit(&client)?;
        let failure = queue::add(&client, &t, &draft).unwrap_err();
        assert!(crate::sync::full(&failure));
        assert_eq!(queue::list(&client)?, json!([]));
        assert!(!client.db.prepare("SELECT 1 FROM sync_blocks")?.exists([])?);
        client.db.execute_batch("PRAGMA max_page_count=100000")?;
        queue::add(&client, &t, &draft)?;
        let plan = queue::load(&client, &t.id)?.plan.context("draft")?;
        let mut scope = RequestScope {
            id: t.id.clone(),
            token_hash: files::sha(t.secret.as_bytes()),
            action: Action::Plan,
        };
        let map = serde_json::to_vec(&plan)?;
        scope.execute(&hub, &map)?;
        scope.action = Action::Upload(0);
        limit(&hub)?;
        let failure = scope.execute(&hub, &bytes).unwrap_err();
        assert_eq!(error(&failure).status(), 507);
        assert!(!hub.db.prepare("SELECT 1 FROM sync_blocks")?.exists([])?);
        assert_eq!(scope.authorize(&hub)?["state"], "open");
        hub.db.execute_batch("PRAGMA max_page_count=100000")?;
        scope.execute(&hub, &bytes)?;
        scope.action = Action::Complete;
        assert_eq!(scope.execute(&hub, plan.digest.as_bytes())?.status(), 200);
        assert_eq!(scope.authorize(&hub)?["state"], "current");
        Ok(())
    }
}
