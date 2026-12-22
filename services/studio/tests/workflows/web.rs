//! Test the actual loopback process, with no Python environment or codecs.
use super::{REV, call, setup, string};
use anyhow::{Context, Result, ensure};
use reqwest::{
    blocking::{Client, RequestBuilder},
    header,
};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

const FILE: &str = "urn:uuid:16c27a45-bb89-48f0-8e4c-3efb8b2bb55b";
struct Server {
    child: Child,
    url: String,
    client: Client,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn start(v: &Path) -> Result<Self> {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(12))
            .build()?;
        let child = Command::new(env!("CARGO_BIN_EXE_kehpt-studio"))
            .arg("--vault")
            .arg(v)
            .args(["serve", "--port", "0"])
            .env_clear()
            .env("PATH", "")
            .stdout(Stdio::piped())
            .spawn()?;
        let mut server = Self {
            child,
            client,
            url: String::new(),
        };
        let mut raw = String::new();
        BufReader::new(server.child.stdout.as_mut().context("stdout")?).read_line(&mut raw)?;
        string(&serde_json::from_str(&raw)?, "url").clone_into(&mut server.url);
        ensure!(
            server.url.starts_with("http://127.0.0.1:"),
            "Non-local server"
        );
        Ok(server)
    }
    fn post(&self, path: &str, value: &Value) -> RequestBuilder {
        self.client
            .post(format!("{}{path}", self.url))
            .header("x-kehpt", "1")
            .header(header::CONTENT_TYPE, "application/json")
            .body(value.to_string())
    }
    fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(format!("{}{path}", self.url))
    }
    fn login(&self, v: &Path) -> Result<String> {
        let grant = call(
            v,
            &[
                "invite",
                REV,
                "--files",
                FILE,
                "--original",
                "--attachments",
                "--role",
                "approver",
                "--account",
                "alice",
            ],
            0,
        )?;
        let token = &string(&grant, "fragment")[1..];
        let result = self
            .post("session", &json!({"token":token}))
            .send()?
            .error_for_status()?;
        let raw = result.headers()[header::SET_COOKIE].to_str()?;
        assert!(raw.contains("HttpOnly") && raw.contains("SameSite=Strict"));
        Ok(raw.split_once(';').context("missing cookie")?.0.to_owned())
    }
}
fn catalogue(v: &Path) -> Result<Connection> {
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    db.execute("UPDATE assets SET info=? WHERE fid=?",params![
        json!({"mode":"video","render":"a".repeat(64),"artifacts":{},"duration":"6.000000","waveform":true}).to_string(),FILE])?;
    Ok(db)
}

#[test]
fn review_http_boundary_restart_and_revocation() -> Result<()> {
    let (_tmp, v) = setup()?;
    let db = catalogue(&v)?;
    let server = Server::start(&v)?;
    let page = server.get("").send()?;
    assert_eq!(page.headers()[header::CACHE_CONTROL], "private, no-store");
    assert!(
        page.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()?
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(page.text()?, include_str!("../../review.html"));
    assert_eq!(
        server.get("client.js").send()?.text()?,
        include_str!("../../client.js")
    );
    assert_eq!(
        server
            .get("")
            .header("host", "other.invalid")
            .send()?
            .status(),
        400
    );
    assert_eq!(server.get("scim/v2/Users/alice").send()?.status(), 404);
    assert_eq!(
        server
            .client
            .post(format!("{}session", server.url))
            .body("{}")
            .send()?
            .status(),
        403
    );
    assert_eq!(
        server
            .post("session", &json!({}))
            .header("Sec-Fetch-Site", "cross-site")
            .send()?
            .status(),
        403
    );
    assert_eq!(
        server
            .post("session", &json!("a".repeat(32768)))
            .send()?
            .status(),
        413
    );
    let sid = server.login(&v)?;
    drop(server);
    let next = Server::start(&v)?;
    let request = |p| next.get(p).header(header::COOKIE, &sid);
    assert_eq!(request("collection").send()?.status(), 200);
    assert_eq!(request("collection?review=stale").send()?.status(), 403);
    let path = format!("media/{FILE}/original");
    let range = request(&path).header(header::RANGE, "bytes=-9").send()?;
    let clip = std::fs::read(super::sample().join("data/Sequence.mp4"))?;
    assert_eq!(range.status(), 206);
    assert_eq!(range.bytes()?.as_ref(), &clip[clip.len() - 9..]);
    assert_eq!(
        request(&path)
            .header(header::RANGE, "bytes=-0")
            .send()?
            .status(),
        416
    );
    call(&v, &["access", "person", "alice", "disable"], 0)?;
    assert_eq!(request(&path).send()?.status(), 403);
    assert_eq!(
        db.query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, u32>(0))?,
        0
    );
    Ok(())
}

#[test]
fn competing_feedback_is_atomic_and_survives_retries() -> Result<()> {
    let (tmp, v) = setup()?;
    let db = catalogue(&v)?;
    let server = Server::start(&v)?;
    let sid = server.login(&v)?;
    let path = format!("notes/{FILE}");
    let id = "11002233445566778899aabbccddeeff";
    let event = json!({"id":id,"kind":"comment","body":"Review this frame","start_ms":6000,
        "end_ms":6050,"region":[0,0,0.25,1],"attachment":{"name":"reference.txt","data":"dGVzdA=="}});
    let post = |note: &Value| server.post(&path, note).header(header::COOKIE, &sid).send();
    let mut invalid = event.clone();
    invalid["end_ms"] = json!(6051);
    assert_eq!(post(&invalid)?.status(), 422);
    let mut approval = event.clone();
    approval["kind"] = json!("approve");
    approval["attachment"] = Value::Null;
    assert_eq!(post(&approval)?.status(), 412);
    std::thread::scope(|scope| {
        let jobs = (0..6)
            .map(|_| scope.spawn(|| post(&event)))
            .collect::<Vec<_>>();
        for job in jobs {
            assert_eq!(job.join().unwrap().unwrap().status(), 200);
        }
    });
    let mut changed = event.clone();
    changed["body"] = json!("changed");
    assert_eq!(post(&changed)?.status(), 409);
    assert_eq!(
        db.query_row("SELECT count(*) FROM outbox", [], |r| r.get::<_, u32>(0))?,
        1
    );
    let delivery = tmp.path().join("handover");
    let receipt = call(
        &v,
        &["handover", REV, super::path(&delivery), "--attachments"],
        0,
    )?;
    assert_eq!(receipt["events"], 1);
    assert_eq!(receipt["attachments"], 1);
    db.execute("UPDATE attachments SET data=zeroblob(4) WHERE note=?", [id])?;
    assert_eq!(
        server
            .get(&format!("attachments/{FILE}/{id}"))
            .header(header::COOKIE, &sid)
            .send()?
            .status(),
        403
    );
    assert_eq!(
        server
            .post("logout", &json!({}))
            .header(header::COOKIE, &sid)
            .send()?
            .status(),
        200
    );
    assert_eq!(post(&event)?.status(), 403);
    Ok(())
}
