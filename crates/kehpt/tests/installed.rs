//! Exercise the installed executable with no interpreter or helper on PATH.
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Installation {
    tmp: tempfile::TempDir,
    app: PathBuf,
}
impl Installation {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        let result = Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .env("PATH", "")
            .args(["install", "bin"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let app: Value = serde_json::from_slice(&result.stdout).unwrap();
        let app = PathBuf::from(app["path"].as_str().unwrap());
        fs::create_dir(t.join("shoot")).unwrap();
        image::RgbImage::from_fn(160, 120, |x, y| {
            image::Rgb([(x * 2) as u8, y as u8, (x ^ y) as u8])
        })
        .save(t.join("shoot/portrait.jpg"))
        .unwrap();
        Self { tmp, app }
    }
    fn path(&self) -> &Path {
        self.tmp.path()
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.app);
        let t = self.path();
        cmd.current_dir(t)
            .env("HOME", t)
            .env("USERPROFILE", t)
            .env("PATH", "")
            .env("KEHPT_FACE_BACKEND", "haar")
            .env("KEHPT_CATALOG", t.join("library"))
            .env("KEHPT_CONFIG", t.join("config.json"));
        cmd
    }
    fn run(&self, args: &[&str]) -> Value {
        let o = self.command().args(args).output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn start(&self, args: &[&str]) -> Server {
        let mut child = self
            .command()
            .args(args)
            .args(["--no-browser", "--port", "0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let mut server = Server {
            child,
            host: String::new(),
        };
        let url = line.split_whitespace().nth(1).unwrap();
        server.host = url
            .strip_prefix("http://")
            .unwrap_or_else(|| panic!("{line}"))
            .trim_end_matches('/')
            .into();
        server
    }
}
struct Server {
    child: Child,
    host: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn request(&self, path: &str, data: Option<&Value>, extra: &str, expected: u16) -> Vec<u8> {
        let mut stream = TcpStream::connect(&self.host).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let method = if data.is_some() { "POST" } else { "GET" };
        let body = data.map(Value::to_string).unwrap_or_default();
        write!(stream,"{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",self.host,body.len()).unwrap();
        let mut response = vec![];
        stream.read_to_end(&mut response).unwrap();
        let idx = response.windows(4).position(|v| v == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&response[..idx]);
        assert!(
            head.starts_with(&format!("HTTP/1.1 {expected} ")),
            "{path} {head}"
        );
        assert!(head.to_lowercase().contains("x-frame-options: deny"));
        response[idx + 4..].to_vec()
    }
    fn get(&self, path: &str) -> Vec<u8> {
        self.request(path, None, "", 200)
    }
    fn post(&self, path: &str, v: &Value) -> Vec<u8> {
        self.request(path, Some(v), "", 200)
    }
    fn state(&self) -> Value {
        let html = String::from_utf8(self.get("/edit/1")).unwrap();
        let data = html
            .split_once("const state=")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        serde_json::from_str(data).unwrap()
    }
}

#[test]
fn installed_review_saved_edit_batch_and_proof_return() {
    let pkg = Installation::new();
    let source = pkg.path().join("shoot/portrait.jpg");
    let original = fs::read(&source).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let selections: Value = serde_json::from_slice(&server.get("/api/selections")).unwrap();
    assert!(selections[0]["selected"].as_bool().unwrap());
    assert!(selections[0].get("path").is_none());
    assert!(image::load_from_memory(&server.get("/api/preview/1")).is_ok());
    server.request(
        "/api/rate/1",
        Some(&json!({"star":5})),
        "Origin: https://example.org\r\n",
        403,
    );
    server.request("/api/open/1", Some(&json!({})), "", 403);
    server.post("/api/rate/1", &json!({"star":5}));
    let mut data = server.state();
    data["settings"]["grain"] = json!(32);
    data["settings"]["vignette"] = json!(-42);
    data["settings"]["shadows"] = json!(23);
    let preview = server.post("/edit/1/preview", &data);
    assert!(image::load_from_memory(&preview).is_ok());
    server.post("/edit/1/save", &data);
    server.request("/edit/1/save", Some(&data), "", 409);
    let saved = server.state();
    assert_eq!(saved["settings"], data["settings"]);
    let jpeg = server.post("/edit/1/download", &saved);
    pkg.run(&[
        "develop",
        "shoot",
        "renders",
        "--saved-edits",
        "--min-stars",
        "5",
    ]);
    let batch = fs::read(pkg.path().join("renders/photo-000001.jpg")).unwrap();
    assert!(
        jpeg == batch,
        "saved batch render differs from editor download"
    );
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    let proof: Value =
        serde_json::from_slice(&fs::read(pkg.path().join("proof/manifest.json")).unwrap()).unwrap();
    fs::write(
        pkg.path().join("return.json"),
        json!({"gallery_id":proof["gallery_id"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    pkg.run(&[
        "develop",
        "shoot",
        "selected",
        "--match-edit",
        "1",
        "--favourites",
        "return.json",
    ]);
    assert!(jpeg == fs::read(pkg.path().join("selected/photo-000001.jpg")).unwrap());
    assert_eq!(fs::read(&source).unwrap(), original);
    fs::write(source, b"original changed").unwrap();
    server.request("/edit/1/save", Some(&saved), "", 409);
    server.request("/edit/1/download", Some(&saved), "", 409);
}

#[test]
fn installed_guided_cull_and_disconnected_library() {
    let pkg = Installation::new();
    let mut app = pkg
        .command()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    app.stdin
        .take()
        .unwrap()
        .write_all(b"shoot\n1\nportrait\n100%\ny\nn\n")
        .unwrap();
    assert!(app.wait_with_output().unwrap().status.success());
    assert_eq!(pkg.run(&["status", "shoot"])["kept"], 1);
    pkg.run(&[
        "library", "scan", "shoot", "--name", "Field", "--depth", "deep",
    ]);
    let rows = pkg.run(&["library", "find", "portrait.jpg"]);
    let id = rows[0]["id"].to_string();
    pkg.run(&["library", "label", "album", "Delivered", &id]);
    fs::rename(pkg.path().join("shoot"), pkg.path().join("offline")).unwrap();
    let server = pkg.start(&["library", "browse"]);
    let page = String::from_utf8(server.get("/?album=Delivered")).unwrap();
    assert!(page.contains("Offline") && page.contains("portrait.jpg"));
    assert!(image::load_from_memory(&server.get(&format!("/preview/{id}"))).is_ok());
}

#[test]
fn guided_reconnect_requires_confirmation_and_restores_review() {
    let pkg = Installation::new();
    pkg.run(&["cull", "shoot", "--no-export"]);
    fs::rename(pkg.path().join("shoot"), pkg.path().join("relocated")).unwrap();
    for answer in ["n", "y"] {
        let mut child = pkg
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "relocated\n6\n{answer}").unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        let backups = fs::read_dir(pkg.path().join("relocated"))
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|s| s == "bak")
            })
            .count();
        assert_eq!(backups, usize::from(answer == "y"));
    }
    let server = pkg.start(&["review", "relocated"]);
    assert!(image::load_from_memory(&server.get("/api/preview/1")).is_ok());
    assert!(server.state()["digest"].is_string());
}
