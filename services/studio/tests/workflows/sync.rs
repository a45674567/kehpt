//! Real CLI, database, filesystem and loopback coordinator. No interpreter,
//! certificate fixture or media decoder is available to these processes.
use super::{KEY, REV, call, path, sample, setup, string};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
const BIN: &str = env!("CARGO_BIN_EXE_kehpt-studio");
const MOVIE: &str = "data/Sequence.mp4";

struct Server {
    child: Child,
    port: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn start(vault: &Path) -> Result<Self> {
        let child = Command::new(BIN)
            .env_clear()
            .env("PATH", "")
            .arg("--vault")
            .arg(vault)
            .args(["sync", "serve", "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut server = Self {
            child,
            port: String::new(),
        };
        let mut raw = String::new();
        BufReader::new(server.child.stdout.as_mut().context("stdout")?).read_line(&mut raw)?;
        let info: Value = serde_json::from_str(&raw)?;
        let url = reqwest::Url::parse(string(&info, "url"))?;
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        server.port = url.port().context("port")?.to_string();
        Ok(server)
    }
    fn request(&self, client: &Path, args: &[&str], code: i32) -> Result<Value> {
        sync(client, &[args, &["--port", &self.port]].concat(), code)
    }
}
fn sync(v: &Path, args: &[&str], code: i32) -> Result<Value> {
    call(v, &[&["sync"][..], args].concat(), code)
}

fn issue(hub: &Path, ticket: &Path, media: bool) -> Result<String> {
    let key = if media { MOVIE } else { KEY };
    let mut args = vec!["issue", REV, key, path(ticket), "--editor", "alice"];
    if media {
        args.extend(["--media-limit", "33554432"]);
    }
    let info = sync(hub, &args, 0)?;
    let raw: Value = serde_json::from_slice(&fs::read(ticket)?)?;
    let id = string(&info, "id").to_owned();
    assert_eq!(raw["id"], id);
    assert_eq!(ticket.metadata()?.mode() & 0o777, 0o600);
    let secret = string(&raw, "secret");
    assert!(!info.to_string().contains(secret));
    assert!(!call(hub, &["audit"], 0)?.to_string().contains(secret));
    Ok(id)
}

#[test]
fn offline_recovery_private_outputs_and_expiry() -> Result<()> {
    let (tmp, hub) = setup()?;
    let root = tmp.path();
    let client = root.join("guest");
    let ticket = root.join("ticket");
    let id = issue(&hub, &ticket, false)?;
    let arg = path(&ticket);
    let db = Connection::open(hub.join("workspace.sqlite3"))?;
    sync(&hub, &["issue", REV, KEY, arg, "--editor", "alice"], 1)?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM sync_tickets", [], |r| r
            .get::<_, u32>(0))?,
        1
    );
    call(&hub, &["edit", "recover", &id], 1)?;
    call(&hub, &["edit", "release", &id], 1)?;
    let draft = root.join("draft");
    let args = ["queue", arg, path(&draft)];
    let server = Server::start(&hub)?;
    server.request(&client, &["fetch", arg, path(&draft)], 0)?;
    assert_eq!(fs::read(&draft)?, fs::read(sample().join(KEY))?);
    sync(&client, &args, 1)?;
    fs::write(&draft, b"private proposal")?;
    fs::set_permissions(&ticket, fs::Permissions::from_mode(0o644))?;
    sync(&client, &args, 1)?;
    fs::set_permissions(&ticket, fs::Permissions::from_mode(0o600))?;
    let linked = root.join("copy");
    fs::hard_link(&ticket, &linked)?;
    sync(&client, &args, 1)?;
    fs::remove_file(linked)?;
    sync(&client, &args, 0)?;
    fs::write(&draft, b"different proposal")?;
    sync(&client, &args, 1)?;
    db.execute("UPDATE edits SET expires=0 WHERE id=?", [&id])?;
    let failure = server.request(&client, &["push", arg], 1)?;
    assert!(failure.as_str().unwrap().contains("HTTP 403"));
    drop(server);
    fs::remove_file(&ticket)?;
    sync(&client, &["export", &id, path(&draft)], 1)?;
    assert_eq!(fs::read(&draft)?, b"different proposal");
    fs::remove_file(&draft)?;
    sync(&client, &["export", &id, path(&draft)], 0)?;
    assert_eq!(fs::read(&draft)?, b"private proposal");
    assert!(sync(&client, &["list"], 0)?[0]["receipt"].is_null());
    Ok(())
}

fn queue(
    hub: &Path,
    root: &Path,
    name: &str,
    bytes: &[u8],
    media: bool,
) -> Result<(PathBuf, PathBuf, String)> {
    let ticket = root.join(format!("{name}.ticket"));
    let id = issue(hub, &ticket, media)?;
    let draft = root.join("proposal");
    fs::write(&draft, bytes)?;
    let client = root.join(name);
    sync(&client, &["queue", path(&ticket), path(&draft)], 0)?;
    fs::remove_file(draft)?;
    Ok((client, ticket, id))
}

#[test]
fn changes_after_prepare_block_promotion_and_retry_after_restart() -> Result<()> {
    let (tmp, hub) = setup()?;
    let (client, ticket, id) = queue(&hub, tmp.path(), "alice", b"edited", false)?;
    let server = Server::start(&hub)?;
    let db = Connection::open(hub.join("workspace.sqlite3"))?;
    // This rule is installed by the same transaction that durably records
    // readiness, before the subsequent publication transaction begins.
    db.execute_batch("CREATE TRIGGER new_policy AFTER UPDATE OF state ON edits WHEN NEW.state='ready'
        BEGIN INSERT INTO review_policy(id,subject,guests,permission) VALUES('pause','alice',0,'metadata'); END;")?;
    let args = ["push", path(&ticket)];
    assert!(
        server
            .request(&client, &args, 1)?
            .as_str()
            .unwrap()
            .contains("HTTP 403")
    );
    assert_eq!(call(&hub, &["edit", "status", &id], 0)?["state"], "ready");
    assert_eq!(call(&hub, &["history"], 0)?.as_array().unwrap().len(), 1);
    drop(server);
    db.execute("DELETE FROM review_policy WHERE id='pause'", [])?;
    let restarted = Server::start(&hub)?;
    let saved = restarted.request(&client, &args, 0)?;
    assert_eq!(saved["state"], "current");
    assert_eq!(restarted.request(&client, &args, 0)?, saved);
    assert_eq!(sync(&client, &["list"], 0)?[0]["receipt"], saved);
    assert_eq!(call(&hub, &["history"], 0)?.as_array().unwrap().len(), 2);
    Ok(())
}

#[test]
fn competing_tickets_keep_both_edits_and_respect_local_locks() -> Result<()> {
    let (tmp, hub) = setup()?;
    let root = tmp.path();
    let server = Server::start(&hub)?;
    let (a, t1, _) = queue(&hub, root, "a", b"one", false)?;
    let (b, t2, _) = queue(&hub, root, "b", b"two", false)?;
    let mut children = vec![];
    for (v, t) in [(&a, &t1), (&b, &t2), (&a, &t1), (&b, &t2)] {
        children.push(
            Command::new(BIN)
                .env_clear()
                .env("PATH", "")
                .arg("--vault")
                .arg(v)
                .args(["sync", "push", path(t), "--port", &server.port])
                .stdout(Stdio::piped())
                .spawn()?,
        );
    }
    let mut codes = vec![];
    for child in children {
        let out = child.wait_with_output()?;
        let receipt: Value = serde_json::from_slice(&out.stdout)?;
        let code = out.status.code().context("exit")?;
        ensure!(matches!(code, 0 | 3), "push failed");
        assert_eq!(
            receipt["state"],
            if code == 0 { "current" } else { "conflict" }
        );
        assert!(receipt.get("editor").is_none() && receipt.get("head").is_none());
        codes.push(code);
    }
    codes.sort_unstable();
    assert_eq!(codes, [0, 0, 3, 3]);
    assert_eq!(call(&hub, &["history"], 0)?.as_array().unwrap().len(), 3);
    let (tmp2, other) = setup()?;
    let (client, ticket, id) = queue(&other, tmp2.path(), "locked", b"three", false)?;
    call(&other, &["edit", "begin", REV, KEY, "--editor", "alice"], 0)?;
    let locked = Server::start(&other)?;
    locked.request(&client, &["push", path(&ticket)], 3)?;
    assert_eq!(
        call(&other, &["edit", "status", &id], 0)?["fence"],
        "active file lock"
    );
    Ok(())
}

#[test]
fn media_reuses_blocks_keeps_draft_and_prunes_spent_uploads() -> Result<()> {
    let (tmp, hub) = setup()?;
    let root = tmp.path();
    let mut data = vec![42u8; 8 * 1024 * 1024];
    data.extend_from_slice(b"tail");
    let (client, ticket, id) = queue(&hub, root, "offline", &data, true)?;
    let server = Server::start(&hub)?;
    for (dest, downloaded) in [("movie", 223_993), ("repeated", 0)] {
        let stats = server.request(
            &client,
            &["fetch", path(&ticket), path(&root.join(dest))],
            0,
        )?;
        assert_eq!(stats["downloadedBytes"], downloaded);
        assert_eq!(fs::read(root.join(dest))?, fs::read(sample().join(MOVIE))?);
    }
    assert_eq!(sync(&client, &["trim-cache"], 0)?["removedBlocks"], 1);
    let args = ["push", path(&ticket)];
    let receipt = server.request(&client, &args, 0)?;
    assert_eq!(receipt["uploadedBytes"], 4 * 1024 * 1024 + 4);
    assert_eq!(server.request(&client, &args, 0)?["uploadedBytes"], 0);
    assert_eq!(sync(&hub, &["prune"], 0)?["removedBlocks"], 0);
    let out = root.join("restored");
    call(
        &hub,
        &["checkout", string(&receipt, "revision"), path(&out)],
        0,
    )?;
    assert_eq!(fs::read(out.join(MOVIE))?, data);
    sync(&hub, &["revoke", &id], 0)?;
    assert!(
        server
            .request(&client, &args, 1)?
            .as_str()
            .unwrap()
            .contains("HTTP 403")
    );
    let draft = root.join("draft");
    sync(&client, &["export", &id, path(&draft)], 0)?;
    assert_eq!(fs::read(draft)?, data);
    Ok(())
}

#[test]
fn plaintext_is_local_and_tls_material_is_private() -> Result<()> {
    let (tmp, hub) = setup()?;
    let ticket = tmp.path().join("ticket");
    issue(&hub, &ticket, false)?;
    for ip in [
        "127.0.0.2",
        "192.168.1.1",
        "10.0.0.1",
        "172.16.0.1",
        "0.0.0.0",
    ] {
        let error = sync(&hub, &["status", path(&ticket), "--host", ip], 1)?;
        ensure!(
            error.as_str().unwrap().contains("private IPv4")
                || error.as_str().unwrap().contains("--tls-dir"),
            "Unexpected endpoint acceptance"
        );
    }
    let dir = tmp.path().join("tls");
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
    let failure = sync(&hub, &["status", path(&ticket), "--tls-dir", path(&dir)], 1)?;
    assert!(failure.as_str().unwrap().contains("0700"));
    Ok(())
}
