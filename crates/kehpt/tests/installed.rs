//! Exercise the installed executable with no interpreter or helper on PATH.
mod common;
#[path = "common/dng.rs"]
mod dng;
#[path = "common/session.rs"]
mod session;
use dng::test_negative;
use serde_json::{json, Value};
use session::{Installation, Server};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::Stdio,
};

fn fixture(t: &Path) -> Installation {
    fs::create_dir(t.join("shoot")).unwrap();
    image::RgbImage::from_fn(160, 120, |x, y| {
        image::Rgb([(x * 2) as u8, y as u8, (x ^ y) as u8])
    })
    .save(t.join("shoot/portrait.jpg"))
    .unwrap();
    Installation::new(t)
}

#[test]
fn installed_review_saved_edit_batch_and_proof_return() {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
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
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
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
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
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

#[test]
#[ignore = "requires the LibRaw shared library from the desktop package"]
fn packaged_raw_import_review_export_and_reconnect() {
    assert!(common::package().is_some(), "Provide KEHPT_TEST_PACKAGE");
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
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
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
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
