//! Exercise the installed executable with no interpreter or helper on PATH.
mod common;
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
        let app = common::package().unwrap_or_else(|| {
            let result = common::engine()
                .current_dir(t)
                .args(["install", "bin"])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let app: Value = serde_json::from_slice(&result.stdout).unwrap();
            PathBuf::from(app["path"].as_str().unwrap())
        });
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
        if let Some(engine) = common::package() {
            let dir = engine.parent().unwrap();
            let raw = dir.join(if cfg!(windows) {
                "libraw.dll"
            } else if cfg!(target_os = "macos") {
                "../Frameworks/libraw_r.dylib"
            } else {
                "libraw_r.so"
            });
            assert!(
                raw.is_file(),
                "Missing packaged LibRaw at {}",
                raw.display()
            );
            // Match the desktop launcher's library location without accepting
            // a system installation or an override from the build machine.
            cmd.env("KEHPT_LIBRAW", raw);
        }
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

// A small uncompressed, single-strip Bayer negative. The test creates it in
// memory so release checks need neither a camera sample download nor Python.
fn test_negative() -> Vec<u8> {
    const WIDTH: u32 = 160;
    const HEIGHT: u32 = 120;
    const PIXELS: u32 = 1024;
    const MATRIX: u32 = 640;
    const MODEL: u32 = 512;
    // TIFF tag, field type, count, inline value or offset.
    let tags: &[(u16, u16, u32, u32)] = &[
        (254, 4, 1, 0),
        (256, 4, 1, WIDTH),
        (257, 4, 1, HEIGHT),
        (258, 3, 1, 16),
        (259, 3, 1, 1),
        (262, 3, 1, 32803),
        (271, 2, 6, MODEL),
        (272, 2, 10, MODEL + 6),
        (273, 4, 1, PIXELS),
        (274, 3, 1, 1),
        (277, 3, 1, 1),
        (278, 4, 1, HEIGHT),
        (279, 4, 1, WIDTH * HEIGHT * 2),
        (284, 3, 1, 1),
        (33421, 3, 2, 0x0002_0002),
        (33422, 1, 4, 0x0201_0100),
        (50706, 1, 4, 0x0000_0401),
        (50707, 1, 4, 0x0000_0101),
        (50708, 2, 10, MODEL + 6),
        (50714, 3, 1, 0),
        (50717, 4, 1, 4095),
        (50721, 10, 9, MATRIX),
        (50778, 3, 1, 21),
    ];
    let mut bytes = b"II*\0\x08\0\0\0".to_vec();
    bytes.extend((tags.len() as u16).to_le_bytes());
    for &(tag, ty, count, value) in tags {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(ty.to_le_bytes());
        bytes.extend(count.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(0u32.to_le_bytes());
    bytes.resize(MODEL as usize, 0);
    bytes.extend(b"Kehpt\0Test body\0");
    bytes.resize(MATRIX as usize, 0);
    for i in 0..9 {
        bytes.extend(i32::from(i % 4 == 0).to_le_bytes());
        bytes.extend(1i32.to_le_bytes());
    }
    bytes.resize(PIXELS as usize, 0);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            // Red sites have half the sensitivity. With no AsShotNeutral,
            // camera WB should recover a neutral ramp via LibRaw's fallback.
            let signal = (64 + x * 18 + y * 5) as u16;
            let level = if x % 2 == 0 && y % 2 == 0 {
                signal / 2
            } else {
                signal
            };
            bytes.extend(level.to_le_bytes());
        }
    }
    bytes
}

#[test]
#[ignore = "requires the LibRaw shared library from the desktop package"]
fn packaged_raw_import_review_export_and_reconnect() {
    assert!(common::package().is_some(), "Provide KEHPT_TEST_PACKAGE");
    let pkg = Installation::new();
    let t = pkg.path();
    let card = t.join("card/DCIM");
    fs::create_dir_all(&card).unwrap();
    let raw = test_negative();
    fs::write(card.join("capture.dng"), &raw).unwrap();
    let import = ["import", "card", "primary", "--backup", "backup", "--yes"];
    assert_eq!(pkg.run(&import)["copied"], 2);
    assert_eq!(pkg.run(&import)["already_present"], 2);
    assert_eq!(fs::read(t.join("backup/DCIM/capture.dng")).unwrap(), raw);
    assert_eq!(pkg.run(&["cull", "primary", "--no-export"])["kept"], 1);
    let jpeg = {
        let server = pkg.start(&["review", "primary"]);
        server.post("/api/rate/1", &json!({"star":5}));
        let mut data = server.state();
        data["settings"]["shadows"] = json!(20);
        server.post("/edit/1/save", &data);
        server.post("/edit/1/download", &server.state())
    };
    let image = image::load_from_memory(&jpeg).unwrap().into_rgb8();
    assert_eq!(image.dimensions(), (160, 120));
    let [red, green, blue] = image.get_pixel(82, 60).0;
    assert!(
        red.abs_diff(green) < 10 && green.abs_diff(blue) < 10,
        "Missing camera WB fallback, neutral patch rendered as {red}/{green}/{blue}"
    );
    assert!(image.get_pixel(145, 60)[1] > image.get_pixel(15, 60)[1] + 30);
    fs::rename(t.join("primary"), t.join("new location")).unwrap();
    let result = pkg.run(&["relink", "new location"]);
    assert!(Path::new(result["backup"].as_str().unwrap()).is_file());
    pkg.run(&["develop", "new location", "delivery", "--saved-edits"]);
    assert_eq!(fs::read(t.join("delivery/photo-000001.jpg")).unwrap(), jpeg);
    assert_eq!(pkg.run(&["export", "new location"])["written"], 1);
    assert_eq!(
        pkg.run(&["copy-picks", "new location", "originals"])["copied"],
        2
    );
    let packet = fs::read_to_string(t.join("originals/capture.xmp")).unwrap();
    let doc = roxmltree::Document::parse(&packet).unwrap();
    let desc = doc
        .descendants()
        .find(|n| n.has_tag_name(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "Description")))
        .unwrap();
    let xmp = "http://ns.adobe.com/xap/1.0/";
    assert_eq!(desc.attribute((xmp, "Rating")), Some("5"));
    assert_eq!(desc.attribute((xmp, "Label")), Some("Green"));
    assert_eq!(
        desc.attribute(("http://ns.adobe.com/xmp/1.0/DynamicMedia/", "pick")),
        Some("1")
    );
    assert_eq!(fs::read(t.join("originals/capture.dng")).unwrap(), raw);
    assert_eq!(fs::read(card.join("capture.dng")).unwrap(), raw);
}

#[test]
fn proof_preview_serves_only_intact_issued_jpegs() {
    let pkg = Installation::new();
    pkg.run(&["cull", "shoot", "--no-export"]);
    pkg.run(&[
        "gallery",
        "shoot",
        "gallery",
        "--title",
        "A & B <script>unsafe()</script>",
    ]);
    let folder = pkg.path().join("gallery");
    let index = fs::read(folder.join("index.html")).unwrap();
    fs::write(folder.join("index.html"), "replaced page").unwrap();
    fs::write(folder.join("private.txt"), "client notes").unwrap();
    let file = folder.join("photo-000001.jpg");
    let bytes = fs::read(&file).unwrap();
    {
        let server = pkg.start(&["proof", "gallery"]);
        assert_eq!(server.get("/"), index);
        let page = String::from_utf8(server.get("/index.html")).unwrap();
        assert!(!page.contains("<script>unsafe()"));
        assert!(page.contains("A &amp; B"));
        assert_eq!(server.get("/photo-000001.jpg"), bytes);
        for path in [
            "/private.txt",
            "/manifest.json",
            "/photo-000002.jpg",
            "/../private.txt",
            "/%2e%2e%2fprivate.txt",
        ] {
            server.request(path, None, "", 404);
        }
        server.request("/", Some(&json!({})), "", 405);
        let mut changed = bytes.clone();
        changed[10] ^= 1;
        fs::write(&file, changed).unwrap();
        server.request("/photo-000001.jpg", None, "", 409);
        fs::remove_file(&file).unwrap();
        server.request("/photo-000001.jpg", None, "", 404);
    }
    let manifest = folder.join("manifest.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    data.as_object_mut().unwrap().remove("title");
    fs::write(&file, bytes).unwrap();
    fs::write(&manifest, data.to_string()).unwrap();
    let legacy = pkg.start(&["proof", "gallery"]);
    assert!(String::from_utf8(legacy.get("/"))
        .unwrap()
        .contains("Proofs"));
    drop(legacy);
    for invalid in [
        json!({"completed":false}),
        json!({"gallery_id":"invalid"}),
        json!({"entries":[{"id":1,"file":"../private.txt","sha256":"0".repeat(64)}]}),
    ] {
        let mut bad = data.clone();
        bad.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        fs::write(&manifest, bad.to_string()).unwrap();
        let mut child = pkg
            .command()
            .args(["proof", "gallery", "--no-browser", "--port", "0"])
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
        assert!(
            !line.contains("http://"),
            "Invalid gallery started a server"
        );
        assert!(!server.child.wait().unwrap().success());
    }
}
