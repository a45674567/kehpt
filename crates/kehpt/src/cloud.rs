//! One explicit, read-only rclone session. Browser requests can refer only to
//! opaque IDs from the current folder. No provider credentials in the UI.
use crate::{browse, photo::ext, web::*};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

const IMAGE_LIMIT: u64 = 24 * 1024 * 1024;

fn command(args: &[&str], limit: u64) -> Result<Vec<u8>> {
    let mut child = Command::new("rclone")
        .args(args)
        .args([
            "--ask-password=false",
            "--contimeout",
            "10s",
            "--timeout",
            "20s",
            "--retries",
            "1",
            "--low-level-retries",
            "1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Install rclone and make it available on PATH")?;
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(limit + 1).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > Duration::from_secs(45) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Cloud request timed out. Check the connection and retry.");
        }
        thread::sleep(Duration::from_millis(15));
    };
    let data = reader
        .join()
        .map_err(|_| anyhow::anyhow!("Cloud read failed"))??;
    ensure!(
        data.len() as u64 <= limit,
        "Cloud response too large. Use a smaller folder or file."
    );
    ensure!(
        status.success(),
        "Cloud read failed. Check the remote, connection and rclone configuration."
    );
    Ok(data)
}

fn valid_remote(name: &str) -> bool {
    (2..=128).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.trim() == name
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _.-".contains(c))
}
fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() <= 1024
        && name.trim() == name
        && !name.chars().any(|c| c.is_control() || "/\\:".contains(c))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    name: String,
    size: i64,
    is_dir: bool,
    #[serde(default)]
    mod_time: String,
    #[serde(default)]
    path: String,
}
impl Item {
    fn mime(&self) -> Option<&'static str> {
        if self.is_dir || self.size <= 0 {
            return None;
        }
        let path = Path::new(&self.name);
        if let Ok(mime) = browse::media_type(path) {
            return Some(mime);
        }
        if self.size as u64 > IMAGE_LIMIT {
            return None;
        }
        match ext(path).as_str() {
            "jpg" | "jpeg" => Some("image/jpeg"),
            "png" => Some("image/png"),
            "webp" => Some("image/webp"),
            _ => None,
        }
    }

    fn open(&self, folder: &str, range: Option<&str>) -> Result<Reply> {
        let mime = self.mime().context("Preview unavailable")?;
        let file = format!("{folder}{}", self.name);
        let now: Item = serde_json::from_slice(&command(
            &["lsjson", "--stat", "--no-mimetype", &file],
            65536,
        )?)?;
        ensure!(
            !now.is_dir
                && now.name == self.name
                && now.size == self.size
                && now.mod_time == self.mod_time,
            "File changed. Refresh the folder."
        );
        let fetch = |offset: u64, count: u64| {
            command(
                &[
                    "cat",
                    "--offset",
                    &offset.to_string(),
                    "--count",
                    &count.to_string(),
                    &file,
                ],
                count,
            )
        };
        let size = self.size as u64;
        if mime.starts_with("image/") {
            let bytes = fetch(0, size)?;
            ensure!(bytes.len() as u64 == size, "Incomplete photo");
            Ok(reply(mime, bytes))
        } else {
            browse::media_reply(mime, size, range, fetch)
        }
    }
}

struct Session<'a> {
    remote: &'a str,
    parts: Vec<String>,
    entries: HashMap<String, Item>,
}
impl Session<'_> {
    fn path(&self, parts: &[String]) -> String {
        if parts.is_empty() {
            format!("{}:", self.remote)
        } else {
            format!("{}:{}/", self.remote, parts.join("/"))
        }
    }
    fn list(&mut self, target: &str) -> Result<Reply> {
        let mut next = self.parts.clone();
        match target {
            "root" => next.clear(),
            "refresh" => {}
            "up" => {
                next.pop();
            }
            id => {
                let item = self
                    .entries
                    .get(id)
                    .filter(|i| i.is_dir)
                    .context("Unknown folder. Refresh the page.")?;
                next.push(item.name.clone());
            }
        }
        let path = self.path(&next);
        ensure!(next.len() <= 64 && path.len() <= 4096, "Folder too deep");
        let data = command(
            &["lsjson", "--no-mimetype", "--max-depth", "1", &path],
            8 * 1024 * 1024,
        )?;
        let items: Vec<Item> = serde_json::from_slice(&data)?;
        ensure!(
            items.len() <= 20000,
            "Use a folder with at most 20,000 entries"
        );
        let mut seen = std::collections::HashSet::new();
        let mut entries = HashMap::new();
        let mut files = Vec::new();
        let mut skipped = 0;
        for item in items {
            if !component(&item.name) || item.name != item.path {
                skipped += 1;
                continue;
            }
            ensure!(
                seen.insert(item.name.clone()),
                "Duplicate names in this folder. Choose another folder."
            );
            let id = Uuid::new_v4().simple().to_string();
            files.push(json!({"id":id,"name":item.name,"folder":item.is_dir,"size":item.size,"mime":item.mime()}));
            entries.insert(id, item);
        }
        self.parts = next;
        self.entries = entries;
        json(json!({"remote":self.remote,"parts":self.parts,"files":files,"skipped":skipped}))
    }
}

pub fn run(remote: &str, server: &ServerArgs) -> Result<Value> {
    ensure!(
        valid_remote(remote),
        "Use an existing rclone remote name (2–128 characters, without a colon)"
    );
    let names = String::from_utf8(command(&["listremotes"], 65536)?)?;
    ensure!(
        names.lines().any(|s| s.strip_suffix(':') == Some(remote)),
        "Unknown remote. Run rclone config to connect storage first."
    );
    let mut session = Session {
        remote,
        parts: vec![],
        entries: HashMap::new(),
    };
    serve(server, |req, url, data| {
        match (req.method().as_str(), url.path()) {
            ("GET", "/") => html(include_str!("../../../kehpt/ui/templates/cloud.html").to_owned()),
            ("POST", "/list") => session.list(data["target"].as_str().context("Choose a folder")?),
            ("GET", path) if path.starts_with("/media/") => {
                let item = session
                    .entries
                    .get(&path[7..])
                    .context("Unknown media. Refresh the folder.")?;
                item.open(&session.path(&session.parts), header(req, "Range"))
            }
            _ => problem(404, "Unknown route"),
        }
    })
}

#[test]
fn cloud_restricts_remote_names_and_relative_paths() {
    assert!(valid_remote("Work Drive_1"));
    for invalid in [
        "",
        "-remote",
        ":local:",
        "a:",
        "x",
        "store:/data",
        "store,token=x",
        "store\nname",
    ] {
        assert!(!valid_remote(invalid));
    }
    assert!(component("旅 01 #1.jpg"));
    for invalid in ["", ".", "..", ".. ", "a:b", "/a", "b\\c", "foo/bar", "\0"] {
        assert!(!component(invalid));
    }
}
