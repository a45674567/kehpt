//! Fetch verifies every byte against the ticket. Push always checks status
//! first so a lost acknowledgement never creates a second revision.
use super::{
    LIMIT, Ticket,
    blocks::{self, LOCAL, Plan},
    private_file, queue,
    transport::Endpoint,
};
use crate::{files, vault::Vault};
use anyhow::{Context, Result, ensure};
use reqwest::{blocking::Client as Http, header::CONTENT_TYPE};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{Read, Write},
    path::Path,
};

pub struct Client {
    t: Ticket,
    http: Http,
    url: String,
}
#[derive(Deserialize)]
struct Missing {
    missing: Vec<usize>,
}

impl Client {
    pub fn open(path: &Path, endpoint: &Endpoint) -> Result<Self> {
        let t = Ticket::load(path)?;
        let (http, url) = endpoint.client()?;
        Ok(Self { t, http, url })
    }

    fn request(&self, path: &str, content: Option<Vec<u8>>) -> Result<Vec<u8>> {
        let url = format!("{}{path}", self.url);
        let cap = match path {
            "source" => LIMIT,
            "plan" => blocks::MAP_LIMIT,
            p if p.starts_with("blocks/") && content.is_none() => blocks::BLOCK,
            _ => 4096,
        };
        let req = if let Some(data) = content {
            self.http
                .put(url)
                .header(CONTENT_TYPE, "application/octet-stream")
                .header("X-Content-SHA256", files::sha(&data))
                .body(data)
        } else {
            self.http.get(url)
        };
        let response = req
            .bearer_auth(&self.t.secret)
            .header("X-Edit-ID", &self.t.id)
            .send()
            .map_err(|_| {
                if self.url.starts_with("https:") {
                    anyhow::anyhow!(
                        "Secure sync failed. Check the connection, IP address and certificates before retrying."
                    )
                } else {
                    anyhow::anyhow!("Connection interrupted. Check the coordinator and retry.")
                }
            })?;
        let status = response.status().as_u16();
        ensure!(
            status != 507,
            "Coordinator storage full (HTTP 507). Keep the draft, check status and retry after freeing space."
        );
        ensure!(status == 200, "Sync request rejected (HTTP {status})");
        let mut data = vec![];
        response.take(cap + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= cap, "Response too large");
        Ok(data)
    }
    fn receipt(&self, data: &[u8]) -> Result<Value> {
        let r: Value = serde_json::from_slice(data)?;
        let t = &self.t;
        ensure!(
            r["id"] == t.id && r["base"] == t.base && r["path"] == t.path,
            "Wrong receipt scope"
        );
        let state = r["state"].as_str().context("Missing state")?;
        ensure!(
            matches!(state, "open" | "ready" | "current" | "conflict"),
            "Invalid receipt state"
        );
        if state == "open" {
            ensure!(
                r["digest"].is_null() && r["revision"].is_null(),
                "Invalid open ticket"
            );
        } else {
            ensure!(
                r["digest"].as_str().is_some_and(|d| blocks::valid(d, 64))
                    && r["revision"].as_str().is_some_and(oml_rust::wire::identity),
                "Invalid receipt"
            );
        }
        // Do not persist unexpected coordinator metadata in the local queue.
        Ok(json!({"id":t.id,"base":t.base,"path":t.path,"state":state,
            "revision":r["revision"],"digest":r["digest"]}))
    }
    pub fn status(&self) -> Result<Value> {
        self.receipt(&self.request("submission", None)?)
    }
    pub fn fetch(&self, v: &Vault, path: &Path) -> Result<Value> {
        let t = &self.t;
        if let Some(m) = &t.media {
            self.status()?;
            let mut downloaded = 0;
            for (i, key) in m.source.blocks.iter().enumerate() {
                if blocks::get(&v.db, LOCAL, key)?.is_none() {
                    let data = self.request(&format!("blocks/{i}"), None)?;
                    ensure!(data.len() as u64 == m.source.part(i)?.1, "Wrong block size");
                    blocks::put(&v.db, LOCAL, key, &data)?;
                    downloaded += data.len() as u64;
                }
            }
            self.status()?;
            m.source.export(&v.db, path)?;
            Ok(
                json!({"id":t.id,"path":t.path,"bytes":m.source.size,"downloadedBytes":downloaded,"reusedBytes":m.source.size-downloaded}),
            )
        } else {
            let bytes = self.request("source", None)?;
            ensure!(files::sha(&bytes) == t.source_sha256, "Wrong source bytes");
            private_file(path, |out| Ok(out.write_all(&bytes)?))?;
            Ok(json!({"id":t.id,"path":t.path,"bytes":bytes.len()}))
        }
    }
    fn upload(&self, v: &Vault, plan: &Plan) -> Result<u64> {
        let media = self.t.media.as_ref().context("Expected media ticket")?;
        plan.validate(media.limit)?;
        let mut seen: HashSet<_> = media.source.blocks.iter().map(String::as_str).collect();
        let reply = self.request("plan", Some(serde_json::to_vec(plan)?))?;
        let Missing { missing } = serde_json::from_slice(&reply)?;
        let mut uploaded = 0;
        for i in missing {
            let (key, size) = plan.part(i)?;
            ensure!(seen.insert(key), "Unexpected block request");
            let bytes =
                blocks::get(&v.db, LOCAL, key)?.context("Missing or damaged queued block")?;
            ensure!(bytes.len() as u64 == size, "Wrong block size");
            self.request(&format!("blocks/{i}"), Some(bytes))?;
            uploaded += size;
        }
        Ok(uploaded)
    }
    pub fn push(&self, v: &Vault) -> Result<Value> {
        let t = &self.t;
        let draft = queue::load(v, &t.id)?;
        ensure!(
            draft.base == t.base
                && draft.path == t.path
                && draft.plan.is_some() == t.media.is_some(),
            "Ticket scope changed"
        );
        let mut result = self.status()?;
        let mut uploaded = 0;
        if result["state"] == "open" || result["state"] == "ready" {
            ensure!(
                result["digest"].is_null() || result["digest"] == draft.digest,
                "Ticket already used"
            );
            let raw = if let Some(p) = &draft.plan {
                if result["state"] == "open" {
                    uploaded = self.upload(v, p)?;
                }
                self.request("complete", Some(p.digest.as_bytes().to_vec()))?
            } else {
                self.request("submission", Some(draft.data))?
            };
            result = self.receipt(&raw)?;
        }
        ensure!(
            matches!(result["state"].as_str(), Some("current" | "conflict"))
                && result["digest"] == draft.digest,
            "Receipt does not match queued edit"
        );
        queue::record(v, &t.id, &result)?;
        if t.media.is_some() {
            result["uploadedBytes"] = json!(uploaded);
        }
        Ok(result)
    }
}
