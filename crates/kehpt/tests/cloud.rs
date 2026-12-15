//! Use a temporary rclone config without contacting a provider.
mod common;
#[path = "common/session.rs"]
#[allow(dead_code)]
mod session;
use serde_json::{json, Value};
use session::Server;
use std::{
    fs,
    io::{BufRead, BufReader},
    process::Stdio,
};

#[test]
#[ignore = "requires rclone, uses only an isolated local alias"]
fn cloud_session_limits_reads_to_listed_files_and_requested_ranges() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let folder = t.join("remote/Day 01");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("clip 1.mp4");
    let bytes: Vec<u8> = (0..5_000_000).map(|i| (i % 251) as u8).collect();
    fs::write(&file, &bytes).unwrap();
    fs::write(folder.join("note.html"), "<script>bad()</script>").unwrap();
    fs::write(
        t.join("test.conf"),
        format!(
            "[Photos]\ntype = alias\nremote = {}\n",
            t.join("remote").display()
        ),
    )
    .unwrap();
    let mut child = common::engine()
        .current_dir(t)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", t)
        .env("RCLONE_CONFIG", t.join("test.conf"))
        .env("KEHPT_CATALOG", t.join("library"))
        .args(["library", "cloud", "Photos", "--port", "0", "--no-browser"])
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let host = line
        .split_whitespace()
        .nth(1)
        .unwrap()
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches('/')
        .to_owned();
    let server = Server { child, host };
    let list = |target: &str| -> Value {
        serde_json::from_slice(&server.post("/list", &json!({"target":target}))).unwrap()
    };
    let root = list("root");
    let first = &root["files"][0];
    assert_eq!(first["name"], "Day 01");
    server.request("/list", Some(&json!({"target":"../"})), "", 400);
    server.request(
        "/list",
        Some(&json!({"target":"root"})),
        "Origin: https://example.org\r\n",
        403,
    );
    let entries = list(first["id"].as_str().unwrap());
    let url = |name: &str| {
        let row = entries["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["name"] == name)
            .unwrap();
        format!("/media/{}", row["id"].as_str().unwrap())
    };
    server.request(&url("note.html"), None, "", 400);
    let path = url("clip 1.mp4");
    assert_eq!(
        server.request(&path, None, "Range: bytes=109-227\r\n", 206),
        &bytes[109..228]
    );
    assert_eq!(
        server.request(&path, None, "Range: bytes=-33\r\n", 206),
        &bytes[bytes.len() - 33..]
    );
    assert!(server.request(&path, None, "Range: bytes=0-\r\n", 206) == bytes[..4_194_304]);
    assert!(fs::read(&file).unwrap() == bytes);
    fs::write(&file, "changed").unwrap();
    server.request(&path, None, "", 400);
    list("up");
    fs::write(file, "changed again").unwrap();
    let stale = server.request(&path, None, "", 400);
    assert!(String::from_utf8(stale).unwrap().contains("Unknown media"));
    assert!(!t.join("library").exists());
}
