//! Private HTTP/1 range bridge. Never log the capability URL or send an
//! unchecked byte. After a late block failure the short body signals failure.
use super::Drive;
use crate::{
    files,
    loopback::{accept, interval},
};
use anyhow::{Context, Result, ensure};
use axum::{
    body::{Body, Bytes},
    http::{Method, Request, Response, header},
};
use futures_util::stream;
use hyper::body::Incoming;

use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::Arc,
};
use tokio::{net::TcpListener, process::Command, task::spawn_blocking};

struct Site {
    drive: Arc<Drive>,
    base: String,
    listings: BTreeMap<String, Bytes>,
    manifest: Bytes,
}
impl Site {
    fn new(drive: Arc<Drive>) -> Result<Self> {
        let mut seed = [0_u8; 32];
        getrandom::fill(&mut seed).map_err(|_| anyhow::anyhow!("No secure randomness"))?;
        let base = format!("/{}/", files::sha(&seed));
        let mut dirs =
            BTreeMap::from([(String::new(), BTreeSet::from([String::from("Project.ml")]))]);
        for path in drive.sizes.keys() {
            let mut prefix = String::new();
            let mut segments = path.split('/').peekable();
            while let Some(part) = segments.next() {
                let suffix = if segments.peek().is_some() { "/" } else { "" };
                let name = format!("{part}{suffix}");
                dirs.entry(prefix.clone()).or_default().insert(name.clone());
                prefix.push_str(&name);
            }
        }
        // Only validated OML portable ASCII components reach these listings.
        let listings = dirs
            .into_iter()
            .map(|(dir, names)| {
                use std::fmt::Write;
                let mut html = String::new();
                for name in names {
                    writeln!(html, "<a href=\"{name}\">{name}</a>").expect("String write");
                }
                (dir, Bytes::from(html))
            })
            .collect();
        let manifest = Bytes::copy_from_slice(drive.map.manifest.as_bytes());
        Ok(Self {
            drive,
            base,
            listings,
            manifest,
        })
    }
}

struct Reader {
    drive: Arc<Drive>,
    key: Arc<str>,
    offset: u64,
    stop: u64,
}

impl Reader {
    async fn next(&mut self) -> Result<Bytes> {
        let block = self.drive.map.block_bytes;
        let number = self.offset / block;
        let skip = usize::try_from(self.offset % block)?;
        let drive = Arc::clone(&self.drive);
        let key = Arc::clone(&self.key);
        let data = spawn_blocking(move || drive.block(&key, number, false))
            .await??
            .context("Missing block")?;
        let len = usize::try_from((self.stop - self.offset).min((data.len() - skip) as u64))?;
        self.offset += len as u64;
        if let Some(gate) = &self.drive.prefetch
            && number + 1 < self.drive.sizes[&*self.key].div_ceil(block)
            && let Ok(permit) = Arc::clone(gate).try_acquire_owned()
        {
            let drive = Arc::clone(&self.drive);
            let key = Arc::clone(&self.key);
            spawn_blocking(move || {
                let _permit = permit;
                let _ = drive.block(&key, number + 1, true);
            });
        }
        Ok(Bytes::from(data).slice(skip..skip + len))
    }

    async fn body(mut self) -> Result<Body> {
        if self.offset == self.stop {
            return Ok(Body::empty());
        }
        let first = self.next().await?;
        if self.offset == self.stop {
            return Ok(Body::from(first));
        }
        let stream = stream::try_unfold((Some(first), self), |(first, mut reader)| async move {
            let bytes = if let Some(chunk) = first {
                chunk
            } else if reader.offset < reader.stop {
                reader.next().await.map_err(std::io::Error::other)?
            } else {
                return Ok::<_, std::io::Error>(None);
            };
            Ok(Some((bytes, (None, reader))))
        });
        Ok(Body::from_stream(stream))
    }
}

fn empty(code: u16) -> Response<Body> {
    Response::builder()
        .status(code)
        .header(header::CONTENT_LENGTH, 0)
        .body(Body::empty())
        .expect("static response")
}

async fn handle(bridge: &Site, request: Request<Incoming>) -> Response<Body> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return empty(501);
    }
    let Some(key) = request.uri().path().strip_prefix(&bridge.base) else {
        return empty(404);
    };
    if request.uri().query().is_some() {
        return empty(404);
    }
    let listing = bridge.listings.get(key);
    let data = if key == "Project.ml" {
        Some(&bridge.manifest)
    } else {
        listing
    };
    let size = if let Some(bytes) = data {
        bytes.len() as u64
    } else if let Some(size) = bridge.drive.sizes.get(key) {
        *size
    } else {
        return empty(404);
    };
    let mut ranges = request.headers().get_all(header::RANGE).iter();
    let requested = ranges.next();
    let (start, stop) = if let Some(value) = requested {
        let valid = value
            .to_str()
            .ok()
            .and_then(|s| interval(s, size))
            .filter(|_| ranges.next().is_none());
        let Some(pair) = valid else {
            let mut error = empty(416);
            error.headers_mut().insert(
                header::CONTENT_RANGE,
                format!("bytes */{size}").parse().expect("decimal size"),
            );
            return error;
        };
        pair
    } else {
        (0, size)
    };
    let body = if request.method() == Method::HEAD {
        Body::empty()
    } else if let Some(bytes) = data {
        // This path only uses offsets within the in-memory listing or manifest.
        let (Ok(a), Ok(b)) = (usize::try_from(start), usize::try_from(stop)) else {
            return empty(416);
        };
        Body::from(bytes.slice(a..b))
    } else {
        let reader = Reader {
            drive: Arc::clone(&bridge.drive),
            key: Arc::from(key),
            offset: start,
            stop,
        };
        let Ok(body) = reader.body().await else {
            return empty(503);
        };
        body
    };
    let mut response = Response::builder()
        .header(
            header::CONTENT_TYPE,
            if listing.is_some() {
                "text/html; charset=utf-8"
            } else {
                "application/octet-stream"
            },
        )
        .header(header::CONTENT_LENGTH, stop - start)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        );
    if requested.is_some() {
        response = response.status(206).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{size}", stop - 1),
        );
    }
    response.body(body).unwrap_or_else(|_| empty(500))
}

pub async fn serve(drive: Arc<Drive>, args: Option<Vec<String>>) -> Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let site = Arc::new(Site::new(Arc::clone(&drive))?);
    let url = format!("http://{}{}", listener.local_addr()?, site.base);
    let limit = (256 * 1024 * 1024 / site.drive.map.block_bytes).clamp(4, 32);
    let server = accept(listener, usize::try_from(limit)?, move |req| {
        let site = Arc::clone(&site);
        async move { handle(&site, req).await }
    });
    if let Some(args) = args {
        let mut child = Command::new(&args[0])
            .args(&args[1..])
            .env("RCLONE_HTTP_URL", url)
            .env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1")
            .kill_on_drop(true)
            .spawn()?;
        tokio::select! {
            result=server=>result?,
            status=child.wait()=>ensure!(status?.success(),"Drive mount failed"),
            signal=tokio::signal::ctrl_c()=>{signal?;let _=child.kill().await;}
        }
    } else {
        println!(
            "{}",
            json!({"url":url,"revision":drive.revision,"files":drive.sizes.keys().collect::<Vec<_>>()})
        );
        std::io::stdout().flush()?;
        tokio::select! {result=server=>result?,signal=tokio::signal::ctrl_c()=>signal?}
    }
    Ok(())
}
