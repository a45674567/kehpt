//! A loopback-only review server. Keep credentials out of URLs, logs and
//! errors. Reevaluate account, session and file restrictions on every call.
mod access;
mod identity;
mod media;
mod notes;

use super::delivery::MAX_FILE;
use crate::{
    loopback,
    vault::{Vault, now},
};
use anyhow::{Context, Result, ensure};
use axum::{
    body::{Body, Bytes, to_bytes},
    http::{HeaderValue, Request, Response, header, request::Parts},
};
use hyper::body::Incoming;
use percent_encoding::percent_decode_str;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{io::Write, path::PathBuf, sync::Arc};
use tokio::{net::TcpListener, sync::Semaphore, task::spawn_blocking};

type Reply = Response<Body>;
const DENIED: Failure = Failure(403, "Unavailable or access expired");
const INVALID: Failure = Failure(422, "Invalid request");
const LARGE: Failure = Failure(413, "Request too large");
const MISSING: Failure = Failure(404, "Not found");
const BUSY: Failure = Failure(503, "Review unavailable");

#[derive(Debug, Clone, Copy)]
struct Failure(u16, &'static str);
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::error::Error for Failure {}

fn json_reply(code: u16, data: &Value) -> Result<Reply> {
    Ok(Response::builder()
        .status(code)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(data)?))?)
}
fn ok(data: &Value) -> Result<Reply> {
    json_reply(200, data)
}
fn decode<T: DeserializeOwned>(input: &[u8]) -> Result<T> {
    serde_json::from_slice(input).context(INVALID)
}

struct Server {
    root: PathBuf,
    profile: identity::Profile,
    logins: Arc<Semaphore>,
}

fn header<'a>(req: &'a Parts, name: &str) -> Result<Option<&'a str>> {
    let mut values = req.headers.get_all(name).iter();
    let value = values
        .next()
        .map(|v| v.to_str())
        .transpose()
        .context(DENIED)?;
    ensure!(values.next().is_none(), DENIED);
    Ok(value)
}

fn query(req: &Parts, name: &str) -> Result<Option<String>> {
    let mut value = None;
    for term in req.uri.query().unwrap_or_default().split('&') {
        let (key, raw) = term.split_once('=').unwrap_or((term, ""));
        if percent_decode_str(key).decode_utf8().context(INVALID)? == name {
            ensure!(value.is_none(), DENIED);
            value = Some(
                percent_decode_str(&raw.replace('+', " "))
                    .decode_utf8()
                    .context(INVALID)?
                    .into_owned(),
            );
        }
    }
    Ok(value)
}

fn static_file(content_type: &str, data: &'static str) -> Result<Reply> {
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(data))?)
}

fn dispatch(server: &Server, req: &Parts, body: &[u8]) -> Result<Reply> {
    let path = percent_decode_str(req.uri.path())
        .decode_utf8()
        .context(INVALID)?;
    let segments = path
        .strip_prefix('/')
        .context(MISSING)?
        .split('/')
        .collect::<Vec<_>>();
    let method = req.method.as_str();
    match (method, segments.as_slice()) {
        ("GET", [""]) => {
            return static_file(
                "text/html; charset=utf-8",
                include_str!("../../../review.html"),
            );
        }
        ("GET", ["client.js"]) => {
            return static_file("text/javascript", include_str!("../../../client.js"));
        }
        _ => {}
    }
    let v = Vault::reopen(&server.root).context(BUSY)?;
    let profile = &server.profile;
    match (method, segments.as_slice()) {
        (_, ["scim", "v2", "Users", tail @ ..]) => {
            identity::provision(&v, profile, req, tail, body)
        }
        ("POST", ["session"]) => access::login(&v, profile, req, body),
        ("POST", ["logout"]) => access::logout(&v, profile, req),
        ("GET", ["collection"]) => media::collection(&v, profile, req),
        ("GET" | "HEAD", ["media", fid, kind]) => media::read(&v, profile, req, fid, kind, None),
        ("GET" | "HEAD", ["reference", fid, slot]) => media::read(
            &v,
            profile,
            req,
            fid,
            "reference",
            Some(slot.parse().context(DENIED)?),
        ),
        ("GET", ["mentions"]) => notes::inbox(&v, profile, req),
        ("GET", ["attachments", fid, id]) => notes::download(&v, profile, req, fid, id),
        ("GET", ["notes", fid]) => notes::entries(&v, profile, req, fid),
        ("POST", ["notes", fid]) => notes::post(&v, profile, req, fid, body),
        _ => Err(MISSING.into()),
    }
}

async fn request(server: Arc<Server>, req: Request<Incoming>) -> Result<Reply> {
    let (req, body) = req.into_parts();
    let host = header(&req, "host")?
        .context(DENIED)?
        .parse::<axum::http::uri::Authority>()
        .context(DENIED)?;
    ensure!(
        matches!(host.host(), "127.0.0.1" | "localhost")
            && !host.as_str().contains('@')
            && req.uri.authority().is_none(),
        Failure(400, "Invalid host")
    );
    let path = req.uri.path();
    let data = if matches!(req.method.as_str(), "POST" | "PUT") {
        if !path.starts_with("/scim/") {
            ensure!(
                header(&req, "x-kehpt")? == Some("1")
                    && matches!(
                        header(&req, "sec-fetch-site")?,
                        None | Some("same-origin" | "none")
                    ),
                DENIED
            );
        }
        let max = if path.starts_with("/notes/") {
            MAX_FILE.div_ceil(3) * 4 + 32768
        } else {
            32768
        };
        let length = header(&req, "content-length")?
            .context(LARGE)?
            .parse::<u64>()
            .context(LARGE)?;
        ensure!(length <= max, LARGE);
        to_bytes(Body::new(body), usize::try_from(max)?)
            .await
            .context(LARGE)?
    } else {
        Bytes::default()
    };
    // Bound concurrent password verifications independently from media reads.
    let login =
        if req.method == "POST" && !path.starts_with("/notes/") && !path.starts_with("/scim/") {
            Some(Arc::clone(&server.logins).acquire_owned().await?)
        } else {
            None
        };
    spawn_blocking(move || {
        let _slot = login;
        dispatch(&server, &req, &data)
    })
    .await
    .context(BUSY)?
}

async fn handle(server: Arc<Server>, req: Request<Incoming>) -> Reply {
    let mut result = request(server, req).await.unwrap_or_else(|err| {
        let Failure(code, detail) = err.downcast_ref::<Failure>().copied().unwrap_or(DENIED);
        json_reply(code, &json!({"detail":detail})).expect("static response")
    });
    let headers = result.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(concat!(
            "default-src 'self'; object-src 'none'; frame-ancestors 'none'; ",
            "base-uri 'none'; style-src 'self' 'unsafe-inline'"
        )),
    );
    result
}

pub(super) fn serve(v: &Vault, port: u16) -> Result<Value> {
    let server = Arc::new(Server {
        root: v.root.clone(),
        profile: identity::Profile::load()?,
        logins: Arc::new(Semaphore::new(2)),
    });
    v.db.execute("DELETE FROM sessions WHERE expires<=?", [now()])?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        println!(
            "{}",
            json!({"url":format!("http://{}/",listener.local_addr()?)})
        );
        std::io::stdout().flush()?;
        let service = loopback::accept(listener, 32, move |req| handle(Arc::clone(&server), req));
        tokio::select! {
            result = service => result?,
            signal = tokio::signal::ctrl_c() => signal?,
        }
        Ok(json!({"stopped":true}))
    })
}
