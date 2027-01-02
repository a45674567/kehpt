//! Exercise the installed executable with no interpreter or helper on PATH.
#[path = "installed/camera_preview.rs"]
mod camera_preview;
mod common;
#[path = "../../../../test_data/image/dng.rs"]
mod dng;
#[path = "installed/raw_framing.rs"]
mod raw_framing;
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
    // Studio must retain finer-than-8-bit differences from LibRaw to disk.
    pkg.run(&[
        "studio",
        "develop",
        "--float",
        "--output",
        "master.tif",
        "card/DCIM/capture.dng",
    ]);
    let master = image::open(t.join("master.tif")).unwrap();
    assert_eq!(master.color(), image::ColorType::Rgb32F);
    let pixels = master.into_rgb32f();
    assert_eq!(pixels.dimensions(), (160, 120));
    let levels = pixels
        .pixels()
        .map(|p| p[1].to_bits())
        .collect::<std::collections::HashSet<_>>();
    assert!(
        levels.len() > 256,
        "Unexpected quantisation to {} levels",
        levels.len()
    );
    assert_eq!(fs::read(card.join("capture.dng")).unwrap(), raw);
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

/// Exercise the real CLI decoder, adjustment pipeline and encoder, rather
/// than just the standalone RGB pipe. Process one orientation at a time.
#[test]
#[ignore = "48 MP full-resolution acceptance test for release packages"]
fn full_resolution_delivery_in_both_orientations() {
    for (width, height) in [(8000, 6000), (6000, 8000)] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let pkg = Installation::new(root);
        fs::create_dir(root.join("shoot")).unwrap();
        let photo = root.join("shoot/frame.jpg");
        image::RgbImage::from_pixel(width, height, image::Rgb([112, 162, 178]))
            .save(&photo)
            .unwrap();
        let source = fs::read(&photo).unwrap();
        pkg.run(&["cull", "shoot", "--no-export", "--count", "1"]);
        let start = std::time::Instant::now();
        let result = pkg.run(&[
            "develop",
            "shoot",
            "prints",
            "--vibrance",
            "30",
            "--grain",
            "32",
            "--shadows",
            "65",
            "--vignette",
            "-50",
            "--highlights",
            "-40",
        ]);
        let duration = start.elapsed();
        assert_eq!(result["rendered"], 1);
        assert!(source == fs::read(&photo).unwrap(), "Original modified");
        let output = image::open(root.join("prints/photo-000001.jpg"))
            .unwrap()
            .into_rgb8();
        assert_eq!(output.dimensions(), (width, height));
        // Average small patches so grain and JPEG quantisation don't turn a
        // single pixel into an unstable colour or vignette assertion.
        let patch = |x, y| {
            let mut sum = [0_u32; 3];
            for row in y..y + 64 {
                for col in x..x + 64 {
                    for (total, channel) in sum.iter_mut().zip(output.get_pixel(col, row).0) {
                        *total += u32::from(channel);
                    }
                }
            }
            sum.map(|n| n / 4096)
        };
        let centre = patch(width / 2 - 32, height / 2 - 32);
        let corner = patch(0, 0);
        println!("Delivery {width}x{height} in {duration:?}, centre {centre:?}, corner {corner:?}");
        assert!(
            centre[0] < centre[1] && centre[1] < centre[2],
            "Lost colour channel order"
        );
        for (mid, edge) in centre.into_iter().zip(corner) {
            assert!(mid > edge + 10, "Missing vignette");
        }
    }
}

#[test]
fn offline_duplicates_and_non_destructive_lut_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    fs::create_dir(t.join("backup")).unwrap();
    fs::copy(t.join("shoot/portrait.jpg"), t.join("backup/renamed.jpg")).unwrap();
    fs::write(t.join("backup/portrait.jpg"), b"different bytes").unwrap();
    pkg.run(&[
        "library", "scan", "shoot", "--name", "Card", "--depth", "deep",
    ]);
    let scan = |depth: &str| {
        pkg.run(&[
            "library", "scan", "backup", "--name", "Archive", "--depth", depth,
        ])
    };
    let duplicates = || pkg.run(&["library", "find", "--duplicates"]);
    scan("light");
    assert_eq!(duplicates(), json!([]));
    scan("deep");
    let found = duplicates();
    assert_eq!(found.as_array().unwrap().len(), 2);
    assert_eq!(found[0]["copies"], 2);
    assert_eq!(found[0]["digest"], found[1]["digest"]);
    assert_eq!(found[0]["path"], "renamed.jpg");
    let filtered = pkg.run(&["library", "find", "--duplicates", "--drive", "Card"]);
    assert_eq!(filtered.as_array().unwrap().len(), 1);
    assert_eq!(filtered[0]["copies"], 2);
    fs::rename(t.join("shoot"), t.join("unplugged")).unwrap();
    fs::rename(t.join("backup"), t.join("ejected")).unwrap();
    let lut = t.join("red.cube");
    fs::write(&lut, format!("LUT_3D_SIZE 2\n{}", "1 0 0\n".repeat(8))).unwrap();
    {
        let server = pkg.start(&["library", "browse", "--lut", "red.cube"]);
        let page = String::from_utf8(server.get("/?duplicates=1")).unwrap();
        assert!(page.contains("Preview LUT · 100%") && page.contains("Offline"));
        assert!(
            page.contains("renamed.jpg")
                && page.contains("2 entries")
                && page.contains("portrait.jpg")
        );
        fs::write(lut, "replaced after launch").unwrap();
        let original = server.get("/preview/1");
        let red = server.get("/preview/1?lut=1");
        let pixel = image::load_from_memory(&red).unwrap().to_rgb8()[(0, 0)];
        assert!(pixel[0] > 250 && pixel[1] < 5 && pixel[2] < 5);
        assert_ne!(original, red);
        assert_eq!(original, server.get("/preview/1"));
    }
    fs::rename(t.join("ejected"), t.join("backup")).unwrap();
    fs::remove_file(t.join("backup/renamed.jpg")).unwrap();
    scan("deep");
    assert_eq!(duplicates(), json!([]));
}

#[test]
fn metering_agrees_in_editor_and_delivery_and_respects_saved_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let src = t.join("shoot/portrait.jpg");
    image::RgbImage::from_pixel(300, 200, image::Rgb([75; 3]))
        .save(&src)
        .unwrap();
    let original = fs::read(&src).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let mut state = server.state();
    let response: Value =
        serde_json::from_slice(&server.post("/edit/1/auto-exposure", &state)).unwrap();
    assert!(response["exposure"].as_f64().unwrap() > 1.);
    assert_eq!(server.state()["settings"]["exposure"], 0.);
    let read = |dir: &str| -> Value {
        serde_json::from_slice(&fs::read(t.join(dir).join("manifest.json")).unwrap()).unwrap()
    };
    pkg.run(&[
        "develop",
        "shoot",
        "auto",
        "--auto-exposure",
        "--max-edge",
        "100",
    ]);
    assert_eq!(
        read("auto")["entries"][0]["adjustments"]["exposure"],
        response["exposure"]
    );
    state["settings"]["exposure"] = json!(-0.5);
    server.post("/edit/1/save", &state);
    let cube = "LUT_3D_SIZE 2\n".to_string() + &"0 1 0\n".repeat(8);
    fs::write(t.join("green.cube"), &cube).unwrap();
    for (action, dir) in [("develop", "jpeg"), ("gallery", "proof")] {
        pkg.run(&[
            action,
            "shoot",
            dir,
            "--saved-edits",
            "--auto-exposure",
            "--lut",
            "green.cube",
            "--lut-strength",
            "75",
        ]);
        let m = read(dir);
        assert_eq!(m["lut_strength"], 75);
        assert_eq!(m["lut_sha256"].as_str().unwrap().len(), 64);
        if action == "develop" {
            assert_eq!(m["entries"][0]["adjustments"]["exposure"], -0.5);
        } else {
            assert!(!m.to_string().contains("green.cube"));
        }
        let p = image::open(t.join(dir).join("photo-000001.jpg"))
            .unwrap()
            .to_rgb8()[(0, 0)];
        assert!((10..20).contains(&p[0]) && (200..215).contains(&p[1]));
    }
    assert_eq!(
        fs::read(t.join("jpeg/photo-000001.jpg")).unwrap(),
        fs::read(t.join("proof/photo-000001.jpg")).unwrap()
    );
    assert_eq!(fs::read(&src).unwrap(), original);
    fs::write(src, b"replaced").unwrap();
    server.request("/edit/1/auto-exposure", Some(&state), "", 409);
}

#[test]
fn transfer_adjustments_only_within_review_and_wait_for_explicit_save() {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
    fs::copy(
        tmp.path().join("shoot/portrait.jpg"),
        tmp.path().join("shoot/second.jpg"),
    )
    .unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    {
        let server = pkg.start(&["review", "shoot"]);
        let mut source = server.frame_state(2);
        source["settings"]["grain"] = json!(30);
        source["settings"]["exposure"] = json!(-1.);
        server.post("/edit/2/copy", &source);
        let mut target = server.state();
        target["settings"]["exposure"] = json!(1.);
        let paste =
            |path| -> Value { serde_json::from_slice(&server.post(path, &target)).unwrap() };
        let look = paste("/edit/1/paste");
        assert_eq!(look["settings"]["exposure"], 1.);
        assert_eq!(look["settings"]["grain"], 30);
        assert_eq!(paste("/edit/1/paste-all")["settings"], source["settings"]);
        assert_eq!(server.state()["settings"]["grain"], 0);
    }
    let fresh = pkg.start(&["review", "shoot"]);
    fresh.request("/edit/1/paste", Some(&fresh.state()), "", 409);
}

// Insert a small little-endian EXIF block without using an external tag editor.
fn geotag(jpeg: &[u8], south: bool, longitude: u32) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    let field = |data: &mut Vec<u8>, key: u16, kind: u16, count: u32, value: u32| {
        data.extend(key.to_le_bytes());
        data.extend(kind.to_le_bytes());
        data.extend(count.to_le_bytes());
        data.extend(value.to_le_bytes());
    };
    tiff.extend(2u16.to_le_bytes());
    field(&mut tiff, 272, 2, 7, 38);
    field(&mut tiff, 34853, 4, 1, 46);
    tiff.extend([0; 4]);
    tiff.extend(b"Camera\0\0");
    tiff.extend(4u16.to_le_bytes());
    field(&mut tiff, 1, 2, 2, if south { b'S' } else { b'N' } as u32);
    field(&mut tiff, 2, 5, 3, 100);
    field(&mut tiff, 3, 2, 2, b'W' as u32);
    field(&mut tiff, 4, 5, 3, 124);
    tiff.extend([0; 4]);
    for x in [33, 30, 0, longitude, 15, 0] {
        tiff.extend(x.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
    }
    let mut data = vec![255, 216, 255, 225];
    data.extend(((tiff.len() + 8) as u16).to_be_bytes());
    data.extend(b"Exif\0\0");
    data.extend(tiff);
    data.extend(&jpeg[2..]);
    data
}

#[test]
fn places_upgrade_privacy_offline_search_and_revocation() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let camera = t.join("shoot/portrait.jpg");
    let raw = fs::read(&camera).unwrap();
    let tagged = geotag(&raw, true, 70);
    fs::write(&camera, &tagged).unwrap();
    fs::write(t.join("shoot/other.jpg"), geotag(&raw, false, 151)).unwrap();
    fs::write(t.join("shoot/bad.jpg"), geotag(&raw, false, 180)).unwrap();
    let scan = [
        "library", "scan", "shoot", "--name", "Trip", "--depth", "light",
    ];
    let located = ["library", "find", "--place", "world"];
    assert_eq!(pkg.run(&scan)["located"], 0);
    assert_eq!(pkg.run(&located), json!([]));
    // Reopen a pre-Places catalogue, keeping cached thumbnails and labels.
    pkg.run(&["library", "label", "tag", "Family", "1", "2", "3"]);
    let db = t.join("library/catalog.sqlite3");
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute_batch("DROP TABLE asset_details")
        .unwrap();
    let result = pkg.run(&[&scan[..], &["--places"]].concat());
    assert_eq!(result["cached"], 3);
    assert_eq!(result["located"], 2);
    let rows = pkg.run(&located);
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[1]["latitude"], -33.5);
    assert_eq!(rows[1]["longitude"], -70.25);
    assert_eq!(rows[1]["tags"], "Family");
    assert_eq!(fs::read(&camera).unwrap(), tagged);
    fs::rename(t.join("shoot"), t.join("offline")).unwrap();
    {
        let server = pkg.start(&["library", "browse"]);
        let world = String::from_utf8(server.get("/?place=world&q=Family")).unwrap();
        assert!(
            world.contains("2 located")
                && world.contains("Offline")
                && world.contains("-33.500000°")
        );
        assert!(!world.contains("bad.jpg"));
        let local = String::from_utf8(server.get("/?place=51")).unwrap();
        assert!(local.contains("portrait.jpg") && !local.contains("other.jpg"));
        assert!(local.contains("Zoom out"));
    }
    fs::rename(t.join("offline"), t.join("shoot")).unwrap();
    fs::remove_file(&camera).unwrap();
    pkg.run(&scan);
    assert_eq!(pkg.run(&located), json!([]));
    let stored:i64=rusqlite::Connection::open(db).unwrap().query_row("SELECT count(*) FROM asset_details WHERE latitude IS NOT NULL OR longitude IS NOT NULL OR place IS NOT NULL",[],|r|r.get(0)).unwrap();
    assert_eq!(stored, 0);
}

#[test]
fn keywords_are_opt_in_escaped_and_revision_checked() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let url = "/api/keywords/1";
    let get = || -> Value { serde_json::from_slice(&server.get(url)).unwrap() };
    let mut data = get();
    assert_eq!(data["words"], json!([]));
    data["words"] = json!(["first,second"]);
    server.request(url, Some(&data), "", 400);
    data["words"] = json!(["  Séance ", "séance", "</p><script>bad()</script>"]);
    server.post(url, &data);
    server.request(url, Some(&data), "", 409);
    assert_eq!(
        get()["words"],
        json!(["Séance", "</p><script>bad()</script>"])
    );
    pkg.run(&["gallery", "shoot", "private"]);
    pkg.run(&["gallery", "shoot", "public", "--share-keywords"]);
    for filename in ["index.html", "manifest.json"] {
        let private = fs::read_to_string(t.join("private").join(filename)).unwrap();
        assert!(!private.contains("Séance") && !private.contains("bad()"));
        let public = fs::read_to_string(t.join("public").join(filename)).unwrap();
        assert!(public.contains("Séance") && !public.contains("portrait.jpg"));
        if filename == "index.html" {
            assert!(!public.contains("<script>bad()"));
        }
    }
    let mut updated = get();
    updated["words"] = json!([]);
    server.post(url, &updated);
    assert_eq!(get()["words"], json!([]));
}

#[test]
fn private_people_groups_require_confirmation_and_expire_with_changed_previews() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let scan = [
        "library", "scan", "shoot", "--name", "Studio", "--depth", "deep",
    ];
    pkg.run(&scan);
    let db = t.join("library/catalog.sqlite3");
    let count = || {
        rusqlite::Connection::open(&db)
            .unwrap()
            .query_row("SELECT count(*) FROM face_scans", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap()
    };
    assert_eq!(count(), 0);
    fs::rename(t.join("shoot"), t.join("offline")).unwrap();
    let index = ["library", "faces", "--drive", "Studio"];
    assert_eq!(pkg.run(&index)["indexed"], 1);
    assert_eq!(pkg.run(&index)["indexed"], 0);
    // Seed known rectangles without bundling a person's likeness.
    rusqlite::Connection::open(&db).unwrap().execute_batch("DELETE FROM face_regions;
    INSERT INTO face_regions(id,asset,x,y,width,height,signature) VALUES(1,1,10,10,30,30,314),(2,1,60,10,35,35,315)").unwrap();
    let find = ["library", "find", "--person", "A & B"];
    {
        let server = pkg.start(&["library", "browse"]);
        let page = String::from_utf8(server.get("/people?like=2")).unwrap();
        assert!(
            page.contains("Sorted by visual similarity")
                && page.find("/face/2").unwrap() < page.find("/face/1").unwrap()
        );
        assert!(image::load_from_memory(&server.get("/face/1")).is_ok());
        assert_eq!(pkg.run(&find), json!([]));
        server.post(
            "/people",
            &json!({"name":"A & B","selection":[{"id":1,"revision":0}]}),
        );
        // Stale second row rolls back the entire update.
        server.request(
            "/people",
            Some(
                &json!({"name":"Wrong","selection":[{"id":2,"revision":0},{"id":1,"revision":0}]}),
            ),
            "",
            400,
        );
        let unnamed = String::from_utf8(server.get("/people?unnamed=1")).unwrap();
        assert!(unnamed.contains("/face/2") && !unnamed.contains("/face/1"));
        assert_eq!(pkg.run(&find)[0]["path"], "portrait.jpg");
        let photos = String::from_utf8(server.get("/?person=A%20%26%20B")).unwrap();
        assert!(photos.contains("portrait.jpg") && photos.contains("Offline"));
        server.post(
            "/people",
            &json!({"name":"","selection":[{"id":1,"revision":1}]}),
        );
        assert_eq!(pkg.run(&find), json!([]));
    }
    fs::rename(t.join("offline"), t.join("shoot")).unwrap();
    pkg.run(&scan);
    assert_eq!(count(), 1);
    image::RgbImage::new(100, 100)
        .save(t.join("shoot/portrait.jpg"))
        .unwrap();
    pkg.run(&scan);
    assert_eq!(count(), 0);
    pkg.run(&index);
    pkg.run(&["library", "faces", "--drive", "Studio", "--clear"]);
    assert_eq!(count(), 0);
}

#[test]
fn proof_face_filters_share_only_confirmed_regions_by_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    pkg.run(&["cull", "shoot", "--no-export"]);
    pkg.run(&[
        "library", "scan", "shoot", "--name", "Local", "--depth", "deep",
    ]);
    pkg.run(&["library", "faces"]);
    let gallery = ["gallery", "shoot", "shared", "--face-search"];
    let db = t.join("library/catalog.sqlite3");
    rusqlite::Connection::open(&db).unwrap().execute_batch("DELETE FROM face_regions;
        INSERT INTO face_regions(asset,x,y,width,height,signature,person) VALUES(1,40,30,32,24,5,'Private sitter'),(1,70,30,32,24,7,NULL)").unwrap();
    pkg.run(&["gallery", "shoot", "default"]);
    pkg.run(&gallery);
    for name in ["default", "shared"] {
        let data = fs::read_to_string(t.join(name).join("manifest.json")).unwrap();
        let manifest: Value = serde_json::from_str(&data).unwrap();
        let index = fs::read_to_string(t.join(name).join("index.html")).unwrap();
        let page = String::from_utf8(pkg.start(&["proof", name]).get("/")).unwrap();
        for text in [&data, &index, &page] {
            assert!(!text.contains("Private sitter") && !text.contains("portrait.jpg"));
        }
        let groups = &manifest["entries"][0]["people"];
        if name == "default" {
            assert!(groups.is_null() && !index.contains("data-group="));
        } else {
            assert_eq!(
                groups,
                &json!([{"group":1,"x":0.25,"y":0.25,"w":0.2,"h":0.2}])
            );
            assert!(index.contains("data-group=\"1\"") && page.contains("data-group=\"1\""));
        }
    }
    rusqlite::Connection::open(db)
        .unwrap()
        .execute("UPDATE assets SET digest='changed'", [])
        .unwrap();
    assert!(!pkg
        .command()
        .args(["gallery", "shoot", "stale", "--face-search"])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!t.join("stale").exists());
}

#[test]
fn xmp_editor_and_batch_agree_and_preserve_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
    let source = pkg.path().join("shoot/portrait.jpg");
    let original = fs::read(&source).unwrap();
    let xmp = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/">
    <rdf:Description crs:Exposure2012="+0.31" crs:Saturation="+20" crs:CameraProfile="Camera Standard" crs:EnableEffects="False" crs:GrainAmount="18"/></rdf:RDF>"#;
    fs::write(pkg.path().join("look.xmp"), xmp).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let parsed: Value =
        serde_json::from_slice(&server.post("/api/preset", &json!({"xmp":xmp}))).unwrap();
    assert_eq!(parsed["skipped"], json!(["CameraProfile"]));
    assert_eq!(
        parsed["changes"],
        json!({"exposure":0.31,"saturation":1.2,"grain":18,"enable_grain":false,"enable_vignette":false})
    );
    let html = String::from_utf8(server.get("/edit/1")).unwrap();
    for panel in kehpt_render::panels::ALL {
        let control = format!(r#"type="checkbox" data-switch id="{}""#, panel.key);
        assert_eq!(html.matches(&control).count(), 1, "{}", panel.key);
    }
    let mut state = server.state();
    for (name, value) in parsed["changes"].as_object().unwrap() {
        state["settings"][name] = value.clone();
    }
    let jpeg = server.post("/edit/1/download", &state);
    pkg.run(&["develop", "shoot", "renders", "--preset", "look.xmp"]);
    let manifest: Value =
        serde_json::from_slice(&fs::read(pkg.path().join("renders/manifest.json")).unwrap())
            .unwrap();
    assert!(parsed["sha256"].is_string());
    assert_eq!(manifest["preset_sha256"], parsed["sha256"]);
    assert!(fs::read(pkg.path().join("renders/photo-000001.jpg")).unwrap() == jpeg);
    assert_eq!(server.state()["settings"]["exposure"], 0.);
    server.post("/edit/1/save", &state);
    let mut restored = server.state();
    assert_eq!(restored["settings"]["enable_grain"], false);
    assert_eq!(restored["settings"]["grain"], 18);
    restored["settings"]["enable_grain"] = json!(true);
    assert!(server.post("/edit/1/download", &restored) != jpeg);
    restored["settings"]["grain"] = json!(0);
    assert!(server.post("/edit/1/download", &restored) == jpeg);
    assert!(fs::read(source).unwrap() == original);
}

#[test]
fn repairs_follow_only_the_edited_frame_through_save_and_delivery() {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
    let t = pkg.path();
    let source = t.join("shoot/portrait.jpg");
    let before = fs::read(&source).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let mut data = server.state();
    let original = server.post("/edit/1/download", &data);
    data["spots"] = json!([{"mode":"clone","source_x":0.2,"source_y":0.3,"x":0.6,"y":0.4,"radius":0.08,"opacity":1.}]);
    let mut bad = data.clone();
    bad["spots"][0]["x"] = json!(2);
    server.request("/edit/1/save", Some(&bad), "", 400);
    assert_eq!(server.state()["spots"], json!([]));
    let repaired = server.post("/edit/1/download", &data);
    assert!(repaired != original);
    server.post("/edit/1/save", &data);
    assert_eq!(server.state()["spots"], data["spots"]);
    server.post("/edit/1/copy", &data);
    let pasted: Value = serde_json::from_slice(&server.post("/edit/1/paste-all", &data)).unwrap();
    assert!(pasted.get("spots").is_none());
    pkg.run(&["develop", "shoot", "delivery", "--saved-edits"]);
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    pkg.run(&["develop", "shoot", "match", "--match-edit", "1"]);
    for dir in ["delivery", "proof"] {
        assert!(fs::read(t.join(dir).join("photo-000001.jpg")).unwrap() == repaired);
    }
    assert!(fs::read(t.join("match/photo-000001.jpg")).unwrap() == original);
    assert!(!fs::read_to_string(t.join("proof/manifest.json"))
        .unwrap()
        .contains("source_x"));
    assert!(fs::read(source).unwrap() == before);
}

#[test]
fn variations_split_consistently_explain_why_and_keep_manual_overrides() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = Installation::new(t);
    fs::create_dir(t.join("shoot")).unwrap();
    for (index, colour) in [
        [100, 100, 100],
        [103, 104, 105],
        [160, 160, 160],
        [172, 172, 172],
        [90, 100, 190],
        [100, 100, 100],
    ]
    .into_iter()
    .enumerate()
    {
        image::RgbImage::from_fn(100, 80, |x, _| {
            image::Rgb(colour.map(|c| c + (x / 5) as u8))
        })
        .save(t.join(format!("shoot/IMG_{:04}.jpg", index + 1)))
        .unwrap();
    }
    let mut args = vec![
        "cull",
        "shoot",
        "--target",
        "100",
        "--no-export",
        "--phash-threshold",
        "64",
        "--timestamp-window",
        "8",
    ];
    let initial = pkg.run(&args);
    assert_eq!(initial["total_groups"], 1);
    assert_eq!(initial["variation_groups"], 0);
    args.push("--protect-variations");
    for _ in 0..2 {
        let result = pkg.run(&args);
        assert_eq!(result["total_groups"], 3);
        assert_eq!(result["variation_groups"], 2);
        assert_eq!(result["kept"], 3);
    }
    {
        let server = pkg.start(&["review", "shoot"]);
        let rows: Value = serde_json::from_slice(&server.get("/api/selections")).unwrap();
        let find = |name: &str| {
            rows.as_array()
                .unwrap()
                .iter()
                .find(|r| r["filename"] == name)
                .unwrap()
        };
        assert_eq!(find("IMG_0004.jpg")["variation"], "brightness");
        assert_eq!(find("IMG_0005.jpg")["variation"], "colour");
        assert_eq!(
            find("IMG_0006.jpg")["group_id"],
            find("IMG_0001.jpg")["group_id"]
        );
        server.post(
            &format!("/api/rate/{}", find("IMG_0002.jpg")["id"]),
            &json!({"star":5}),
        );
    }
    args.push("--force");
    assert_eq!(pkg.run(&args)["variation_groups"], 2);
    let server = pkg.start(&["review", "shoot"]);
    let rows: Value = serde_json::from_slice(&server.get("/api/selections")).unwrap();
    assert!(rows
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["filename"] == "IMG_0002.jpg" && r["star"] == 5 && r["human_override"] == true));
}

#[test]
fn tracked_repairs_follow_motion_skip_uncertainty_and_never_update_project_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = Installation::new(t);
    let dir = t.join("shoot");
    fs::create_dir(&dir).unwrap();
    for (i, dx, dy) in [(1, 0, 0), (2, 2, -1), (3, 0, 0), (4, 2, -1), (50, 2, -1)] {
        image::RgbImage::from_fn(160, 120, |x, y| {
            let u = x as i32 - dx + 8;
            let v = y as i32 - dy + 8;
            let n = if i == 3 {
                120
            } else {
                (u * v * 37 + v * v * 13 + u * u * 97) as u8
            };
            image::Rgb([n; 3])
        })
        .save(dir.join(format!("IMG_{i:04}.tif")))
        .unwrap();
    }
    let cull = pkg.run(&[
        "cull",
        "shoot",
        "--no-export",
        "--phash-threshold",
        "64",
        "--timestamp-window",
        "5",
    ]);
    assert_eq!(cull["total_groups"], 2);
    let server = pkg.start(&["review", "shoot"]);
    for i in 1..=5 {
        server.post(&format!("/api/rate/{i}"), &json!({"star":5}));
    }
    let mut source = server.state();
    source["spots"] = json!([{"mode":"heal","source_x":0.25,"source_y":0.5,"x":0.75,"y":0.5,"radius":0.05,"opacity":1.}]);
    server.post("/edit/1/save", &source);
    let mut existing = server.frame_state(4);
    existing["settings"]["grain"] = json!(12);
    server.post("/edit/4/save", &existing);
    let result = pkg.run(&[
        "develop",
        "shoot",
        "tracked",
        "--saved-edits",
        "--track-repairs",
        "1",
    ]);
    assert_eq!(result["tracked_repairs"], 1);
    assert_eq!(result["unmatched_repairs"], 1);
    let manifest: Value =
        serde_json::from_slice(&fs::read(t.join("tracked/manifest.json")).unwrap()).unwrap();
    let entry = |id: i64| {
        manifest["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
    };
    let aligned = &entry(2)["spots"][0];
    assert!((aligned["x"].as_f64().unwrap() - 122. / 160.).abs() < 1e-6);
    assert!((aligned["source_y"].as_f64().unwrap() - 59. / 120.).abs() < 1e-6);
    assert_eq!(entry(3)["matched_repairs"], 0);
    assert_eq!(entry(4)["adjustments"]["grain"], 12);
    assert!(entry(4).get("repair_reference").is_none());
    assert!(entry(5).get("repair_reference").is_none());
    assert_eq!(server.frame_state(2)["spots"], json!([]));
    pkg.run(&[
        "gallery",
        "shoot",
        "proof",
        "--saved-edits",
        "--track-repairs",
        "1",
    ]);
    let proof = fs::read_to_string(t.join("proof/manifest.json")).unwrap();
    assert!(!proof.contains("source_x") && !proof.contains("repair_reference"));
    pkg.run(&["develop", "shoot", "normal", "--saved-edits"]);
    let read =
        |folder: &str, i| fs::read(t.join(folder).join(format!("photo-{i:06}.jpg"))).unwrap();
    for i in 1..=5 {
        assert!(read("tracked", i) == read("proof", i));
        assert_eq!(read("tracked", i) != read("normal", i), i == 2);
    }
}

#[test]
fn rendered_editor_handoff_is_new_equal_to_saved_download_and_outside_shoot() {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
    let t = pkg.path();
    let folder = t.join("Editor Copies");
    fs::create_dir(&folder).unwrap();
    let source = t.join("shoot/portrait.jpg");
    let before = fs::read(&source).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    // A local stand-in records exactly what is passed to the external app.
    #[cfg(unix)]
    let editor = {
        use std::os::unix::fs::PermissionsExt;
        let app = t.join("Mock Editor");
        fs::write(
            &app,
            "#!/bin/sh\n[ \"$#\" = 1 ] || exit 1\nprintf '%s\\n' \"$1\" >> received.txt\n",
        )
        .unwrap();
        fs::set_permissions(&app, fs::Permissions::from_mode(0o755)).unwrap();
        app
    };
    // Use a trusted process with no document handlers for Windows CI.
    #[cfg(windows)]
    let editor = std::path::PathBuf::from(pkg.command().get_program());
    let editor = editor.to_str().unwrap();
    assert!(!pkg
        .command()
        .args([
            "review",
            "shoot",
            "--editor",
            editor,
            "--editor-copies",
            "shoot",
            "--no-browser"
        ])
        .output()
        .unwrap()
        .status
        .success());
    let server = pkg.start(&[
        "review",
        "shoot",
        "--editor",
        editor,
        "--editor-copies",
        "Editor Copies",
    ]);
    assert!(String::from_utf8(server.get("/"))
        .unwrap()
        .contains("Open JPEG copy in editor"));
    let mut edit = server.state();
    edit["settings"]["exposure"] = json!(-1.2);
    edit["spots"] = json!([{"mode":"clone","source_x":0.25,"source_y":0.5,"x":0.75,"y":0.5,"radius":0.05,"opacity":1.}]);
    server.post("/edit/1/save", &edit);
    let rendered = server.post("/edit/1/download", &server.state());
    server.request(
        "/api/open/1",
        Some(&json!({})),
        "Origin: https://example.org\r\n",
        403,
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    for _ in 0..2 {
        server.post(
            "/api/open/1",
            &json!({"path":"untrusted","editor":"ignored"}),
        );
    }
    let paths = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 2);
    for path in &paths {
        assert!(fs::read(path).unwrap() == rendered);
    }
    #[cfg(unix)]
    {
        let mut received = String::new();
        for _ in 0..100 {
            received = fs::read_to_string(t.join("received.txt")).unwrap_or_default();
            if received.lines().count() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for path in &paths {
            let absolute = fs::canonicalize(path).unwrap();
            assert!(received.lines().any(|s| Path::new(s) == absolute));
        }
    }
    assert!(fs::read(&source).unwrap() == before);
    fs::write(source, "changed").unwrap();
    server.request("/api/open/1", Some(&json!({})), "", 400);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
}

#[test]
fn point_curves_roundtrip_across_editor_preset_delivery_and_proof() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let xmp = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description>
    <crs:ToneCurve><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurve>
    <crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 10</rdf:li><rdf:li>128, 160</rdf:li><rdf:li>255, 248</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
    <crs:ToneCurvePV2012Blue><rdf:Seq><rdf:li>0, 255</rdf:li><rdf:li>255, 0</rdf:li></rdf:Seq></crs:ToneCurvePV2012Blue>
    </rdf:Description></rdf:RDF>"#;
    fs::write(t.join("curves.xmp"), xmp).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let parsed = pkg.run(&["inspect-preset", "curves.xmp"]);
    assert_eq!(parsed["skipped"], json!(["ToneCurve"]));
    let points = json!({"rgb":[[0,10],[128,160],[255,248]],"blue":[[0,255],[255,0]]});
    assert_eq!(parsed["changes"]["point_curves"], points);
    for bad in ["0, 200", "-1, 2", "128, 300", "10", "1, 2, 3"] {
        server.request(
            "/api/preset",
            Some(&json!({"xmp":xmp.replace("128, 160",bad)})),
            "",
            400,
        );
    }
    let mut frame = server.state();
    let original = server.post("/edit/1/download", &frame);
    frame["settings"]["point_curves"] = json!({"red":[[1,0],[1,1]]});
    server.request("/edit/1/save", Some(&frame), "", 400);
    frame["settings"]["point_curves"] = points.clone();
    let jpeg = server.post("/edit/1/download", &frame);
    assert!(jpeg != original);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"]["point_curves"], points);
    server.post("/edit/1/copy", &frame);
    let pasted: Value = serde_json::from_slice(&server.post("/edit/1/paste", &frame)).unwrap();
    assert_eq!(pasted["settings"]["point_curves"], points);
    for (mode, folder, option) in [
        ("develop", "saved", vec!["--saved-edits"]),
        ("develop", "match", vec!["--match-edit", "1"]),
        ("gallery", "proof", vec!["--preset", "curves.xmp"]),
    ] {
        let mut args = vec![mode, "shoot", folder];
        args.extend(option);
        pkg.run(&args);
        assert!(fs::read(t.join(folder).join("photo-000001.jpg")).unwrap() == jpeg);
    }
}

#[test]
fn studio_backdrop_is_frame_local_and_the_mask_never_reaches_delivery() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let path = t.join("shoot/portrait.jpg");
    let original = fs::read(&path).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let mut frame = server.state();
    let before = server.post("/edit/1/download", &frame);
    let background = json!({"x":0.1,"y":0.1,"colour":[255,0,10],"tolerance":42,"opacity":100});
    frame["backdrop"] = background.clone();
    frame["backdrop"]["x"] = json!(1.1);
    server.request("/edit/1/save", Some(&frame), "", 400);
    frame["backdrop"] = background.clone();
    frame["show_mask"] = json!(true);
    let mask = server.post("/edit/1/preview", &frame);
    let mask = image::load_from_memory(&mask).unwrap().to_rgb8();
    assert!(mask[(16, 12)].0.iter().all(|c| *c > 240));
    assert!(mask[(144, 108)].0.iter().all(|c| *c < 15));
    let after = server.post("/edit/1/download", &frame);
    let rendered = image::load_from_memory(&after).unwrap().to_rgb8();
    let rgb = rendered[(16, 12)].0;
    assert!(rgb[0] > 240 && rgb[1] < 15 && rgb[2] < 30);
    server.post("/edit/1/save", &frame);
    let saved = server.state();
    assert_eq!(saved["backdrop"], background);
    assert!(saved.get("show_mask").is_none());
    server.post("/edit/1/copy", &saved);
    let pasted: Value = serde_json::from_slice(&server.post("/edit/1/paste", &saved)).unwrap();
    assert!(pasted["settings"].get("backdrop").is_none());
    for (mode, folder, opts, expected) in [
        ("develop", "saved", vec!["--saved-edits"], &after),
        ("gallery", "proof", vec!["--saved-edits"], &after),
        ("develop", "match", vec!["--match-edit", "1"], &before),
    ] {
        let mut args = vec![mode, "shoot", folder];
        args.extend(opts);
        pkg.run(&args);
        assert!(&fs::read(t.join(folder).join("photo-000001.jpg")).unwrap() == expected);
        let manifest = fs::read_to_string(t.join(folder).join("manifest.json")).unwrap();
        assert_eq!(manifest.contains("\"backdrop\""), folder == "saved");
    }
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn evaluate_library_search_on_disconnected_drive_and_reject_invalid_references() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    fs::copy(
        t.join("shoot/portrait.jpg"),
        t.join("shoot/portrait-two.jpg"),
    )
    .unwrap();
    pkg.run(&[
        "library", "scan", "shoot", "--name", "Trial", "--depth", "deep",
    ]);
    let rows = pkg.run(&["library", "find", "portrait"]);
    let first = &rows[0]["id"];
    let second = &rows[1]["id"];
    fs::rename(t.join("shoot"), t.join("offline")).unwrap();
    let args = ["library", "evaluate", "cases.json", "--k", "1"];
    let cases = t.join("cases.json");
    let truth = json!({"drive":"Trial","queries":[{"query":"portrait","relevant":[second]},{"similar":first,"relevant":[second]}]});
    fs::write(&cases, truth.to_string()).unwrap();
    let report = pkg.run(&args);
    assert_eq!(report["assets"], 2);
    assert_eq!(report["search"]["mean_recall"], 0.5);
    assert_eq!(report["search"]["mean_precision"], 0.5);
    assert_eq!(report["search"]["mean_reciprocal_rank"], 0.5);
    assert_eq!(report["speech"], Value::Null);
    for invalid in [
        json!({"drive":"Trial","queries":[{"query":"portrait","relevant":[first,first]}]}),
        json!({"drive":"Trial","queries":[{"query":"portrait","relevant":[99999]}]}),
        json!({"drive":"Trial","queries":[{"similar":first,"relevant":[first]}]}),
        json!({"drive":"Trial","transcripts":[{"asset":first,"text":"Missing"}]}),
        json!({"drive":"Trial","queries":[]}),
    ] {
        fs::write(&cases, invalid.to_string()).unwrap();
        assert!(!pkg.command().args(args).output().unwrap().status.success());
    }
}

#[test]
fn monochrome_mixer_matches_the_saved_editor_preset_command_line_and_proof() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let xml = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"><r:Description c:ConvertToGrayscale="True" c:GrayMixerRed="15" c:GrayMixerOrange="50" c:GrayMixerYellow="-25" c:GrayMixerGreen="7" c:GrayMixerAqua="-12" c:GrayMixerBlue="-80" c:GrayMixerPurple="30" c:GrayMixerMagenta="-16"/></r:RDF>"#;
    fs::write(t.join("mix.xmp"), xml).unwrap();
    let preset = pkg.run(&["inspect-preset", "mix.xmp"]);
    assert_eq!(preset["skipped"], json!([]));
    let bands = [
        ("red", 15),
        ("orange", 50),
        ("yellow", -25),
        ("green", 7),
        ("aqua", -12),
        ("blue", -80),
        ("purple", 30),
        ("magenta", -16),
    ];
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let html = String::from_utf8(server.get("/edit/1")).unwrap();
    let mut frame = server.state();
    frame["settings"]["look"] = json!("mono");
    let plain = server.post("/edit/1/download", &frame);
    let mut cmd = pkg.command();
    cmd.args(["develop", "shoot", "manual", "--look", "mono"]);
    for (band, value) in bands {
        let key = format!("bw_{band}");
        assert!(html.contains(&format!(r#"id="{key}" type="range""#)));
        assert_eq!(preset["changes"][&key], value);
        assert_eq!(frame["defaults"][&key], 0);
        frame["settings"][&key] = json!(value);
        cmd.arg(format!("--bw-{band}")).arg(value.to_string());
    }
    let mixed = server.post("/edit/1/download", &frame);
    assert!(plain != mixed);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"], frame["settings"]);
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    pkg.run(&["develop", "shoot", "preset", "--preset", "mix.xmp"]);
    for folder in ["manual", "proof", "preset"] {
        assert!(
            fs::read(t.join(folder).join("photo-000001.jpg")).unwrap() == mixed,
            "{folder}"
        );
    }
    let invalid = pkg
        .command()
        .args(["develop", "shoot", "ignored", "--bw-red", "22"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("--look mono"));
    assert!(!t.join("ignored").exists());
}

#[test]
fn regional_tone_curve_transfers_to_editor_and_delivery_beside_basic_tones() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Highlights2012="-35" crs:Shadows2012="12" crs:ParametricHighlights="+21" crs:ParametricShadows="-25" crs:ParametricDarks="15" crs:ParametricLights="-10" crs:ParametricShadowSplit="15" crs:ParametricMidtoneSplit="35" crs:ParametricHighlightSplit="64"/></rdf:RDF>"#;
    fs::write(t.join("regions.xmp"), xml).unwrap();
    let preset = pkg.run(&["inspect-preset", "regions.xmp"]);
    assert_eq!(preset["skipped"], json!([]));
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let html = String::from_utf8(server.get("/edit/1")).unwrap();
    assert!(html.contains(r#"id="shadow_split" type="range" min="1" max="99""#));
    let mut frame = server.state();
    frame["settings"]["highlights"] = json!(-35);
    frame["settings"]["shadows"] = json!(12);
    let basic = server.post("/edit/1/download", &frame);
    for (key, value) in preset["changes"].as_object().unwrap() {
        frame["settings"][key] = value.clone();
    }
    let edited = server.post("/edit/1/download", &frame);
    assert!(edited != basic);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"], frame["settings"]);
    pkg.run(&[
        "develop",
        "shoot",
        "manual",
        "--highlights",
        "-35",
        "--shadows",
        "12",
        "--curve-highlights",
        "21",
        "--curve-shadows",
        "-25",
        "--darks",
        "15",
        "--lights",
        "-10",
        "--shadow-split",
        "15",
        "--midtone-split",
        "35",
        "--highlight-split",
        "64",
    ]);
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    pkg.run(&["develop", "shoot", "preset", "--preset", "regions.xmp"]);
    for folder in ["manual", "proof", "preset"] {
        assert!(
            fs::read(t.join(folder).join("photo-000001.jpg")).unwrap() == edited,
            "{folder}"
        );
    }
}

#[test]
fn endpoint_controls_match_the_preset_saved_proof_and_command_line() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Whites2012="-65" crs:Blacks2012="+40"/></rdf:RDF>"#;
    fs::write(t.join("tone.xmp"), xml).unwrap();
    let preset = pkg.run(&["inspect-preset", "tone.xmp"]);
    assert_eq!(preset["changes"], json!({"whites":-65,"blacks":40}));
    assert_eq!(preset["skipped"], json!([]));
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let html = String::from_utf8(server.get("/edit/1")).unwrap();
    let mut frame = server.state();
    let plain = server.post("/edit/1/download", &frame);
    for key in ["whites", "blacks"] {
        assert!(html.contains(&format!(r#"id="{key}" type="range" min="-100""#)));
        assert_eq!(frame["defaults"][key], 0);
        frame["settings"][key] = preset["changes"][key].clone();
    }
    let adjusted = server.post("/edit/1/download", &frame);
    assert!(plain != adjusted);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"], frame["settings"]);
    pkg.run(&[
        "develop", "shoot", "manual", "--whites", "-65", "--blacks", "40",
    ]);
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    pkg.run(&["develop", "shoot", "preset", "--preset", "tone.xmp"]);
    for folder in ["manual", "proof", "preset"] {
        assert!(
            fs::read(t.join(folder).join("photo-000001.jpg")).unwrap() == adjusted,
            "{folder}"
        );
    }
}

#[test]
fn lightcraft_mixer_and_vibrance_roundtrip_in_xmp_and_proof_delivery() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let path = t.join("shoot/portrait.jpg");
    let original = fs::read(&path).unwrap();
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:HueAdjustmentRed="35" crs:SaturationAdjustmentPurple="-52" crs:LuminanceAdjustmentBlue="+72" crs:Vibrance="+80"/></rdf:RDF>"#;
    fs::write(t.join("mix.xmp"), xml).unwrap();
    let preset = pkg.run(&["inspect-preset", "mix.xmp"]);
    assert_eq!(
        preset["changes"],
        json!({"hue_red":35,"saturation_purple":-52,"luminance_blue":72,"vibrance":80})
    );
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let mut frame = server.state();
    let plain = server.post("/edit/1/download", &frame);
    frame["settings"]["vibrance"] = json!(80);
    let vivid = server.post("/edit/1/download", &frame);
    assert!(plain != vivid);
    pkg.run(&["develop", "shoot", "vivid", "--vibrance", "80"]);
    assert!(fs::read(t.join("vivid/photo-000001.jpg")).unwrap() == vivid);
    for (key, value) in preset["changes"].as_object().unwrap() {
        frame["settings"][key] = value.clone();
    }
    let mixed = server.post("/edit/1/download", &frame);
    assert!(mixed != vivid);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"], frame["settings"]);
    for (mode, dir, option) in [
        ("gallery", "proof", vec!["--preset", "mix.xmp"]),
        ("develop", "saved", vec!["--saved-edits"]),
        ("develop", "matched", vec!["--match-edit", "1"]),
    ] {
        let mut args = vec![mode, "shoot", dir];
        args.extend(option);
        pkg.run(&args);
        assert!(fs::read(t.join(dir).join("photo-000001.jpg")).unwrap() == mixed);
    }
    for (key, value) in [
        ("hue_red", json!(101)),
        ("vibrance", json!(-101)),
        ("hue_pink", json!(5)),
        ("luminance_blue", json!(0.5)),
    ] {
        let mut bad = frame.clone();
        bad["settings"][key] = value;
        server.request("/edit/1/preview", Some(&bad), "", 400);
    }
    assert_eq!(fs::read(path).unwrap(), original);
}

// The first IFD points to a camera name and an Exif sub-IFD containing
// exposure time, aperture, ISO and the original capture time.
fn shutter_sample(jpeg: &[u8], denominator: u32) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    let field = |data: &mut Vec<u8>, tag: u16, kind: u16, n: u32, value: u32| {
        data.extend(tag.to_le_bytes());
        data.extend(kind.to_le_bytes());
        data.extend(n.to_le_bytes());
        data.extend(value.to_le_bytes());
    };
    tiff.extend(2u16.to_le_bytes());
    field(&mut tiff, 272, 2, 7, 38);
    field(&mut tiff, 34665, 4, 1, 46);
    tiff.extend([0; 4]);
    tiff.extend(b"Camera\0\0");
    tiff.extend(4u16.to_le_bytes());
    field(&mut tiff, 33434, 5, 1, 100);
    field(&mut tiff, 33437, 5, 1, 108);
    field(&mut tiff, 34855, 3, 1, 100);
    field(&mut tiff, 36867, 2, 20, 116);
    tiff.extend([0; 4]);
    for n in [1, denominator, 4, 1] {
        tiff.extend(n.to_le_bytes());
    }
    tiff.extend(b"2026:03:12 09:10:15\0");
    let mut data = vec![255, 216, 255, 225];
    data.extend(((tiff.len() + 8) as u16).to_be_bytes());
    data.extend(b"Exif\0\0");
    data.extend(tiff);
    data.extend(&jpeg[2..]);
    data
}

#[test]
fn brackets_survive_shortlist_limits_reselection_and_manual_decisions() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let shoot = t.join("shoot");
    let jpeg = fs::read(shoot.join("portrait.jpg")).unwrap();
    for (i, speed) in [125, 250, 60, 125, 250, 60, 125].into_iter().enumerate() {
        fs::write(
            shoot.join(format!("frame{i}.jpg")),
            shutter_sample(&jpeg, speed),
        )
        .unwrap();
    }
    let mut args = vec!["cull", "shoot", "--no-export", "--count", "1"];
    let ordinary = pkg.run(&args);
    assert_eq!(ordinary["kept"], 1);
    assert_eq!(ordinary["bracket_sets"], 0);
    args.extend(["--protect-brackets", "--protect-variations"]);
    for _ in 0..2 {
        let result = pkg.run(&args);
        assert_eq!(result["bracket_sets"], 2);
        assert_eq!(result["kept"], 6);
    }
    let reselect = [
        "cull",
        "shoot",
        "--no-export",
        "--count",
        "1",
        "--stages",
        "select",
    ];
    assert_eq!(pkg.run(&reselect)["kept"], 6);
    fs::write(
        t.join("picks.txt"),
        (0..6)
            .map(|i| format!("frame{i}.jpg\n"))
            .collect::<String>(),
    )
    .unwrap();
    let eval = pkg.run(&["eval", "shoot", "picks.txt", "--strict"]);
    assert_eq!(eval["f1"], 1.);
    assert_eq!(eval["multiple_reference_picks_per_group"], json!([]));
    let manual;
    {
        let server = pkg.start(&["review", "shoot"]);
        let frames: Vec<Value> =
            serde_json::from_slice(&server.get("/api/selections?filter=brackets")).unwrap();
        assert_eq!(frames.len(), 6);
        for f in &frames {
            assert_eq!(f["bracket_size"], 3);
            assert_eq!(f["selected"], true);
            assert_eq!(f["reason"], "exposure bracket");
        }
        let dark = frames
            .iter()
            .find(|r| r["filename"] == "frame1.jpg")
            .unwrap();
        assert_eq!(dark["bracket_ev"], -1.);
        manual = dark["id"].clone();
        server.post(
            &format!("/api/override/{manual}"),
            &json!({"selected":false}),
        );
    }
    assert_eq!(pkg.run(&args)["kept"], 5);
    assert_eq!(pkg.run(&reselect)["kept"], 5);
    {
        let server = pkg.start(&["review", "shoot"]);
        let frames: Vec<Value> =
            serde_json::from_slice(&server.get("/api/selections?filter=brackets")).unwrap();
        assert!(frames
            .iter()
            .any(|r| r["id"] == manual && r["human_override"] == true && r["selected"] == false));
    }
    let plain = pkg.run(&args[..5]);
    assert_eq!(plain["bracket_sets"], 0);
    assert_eq!(plain["kept"], 1);
    assert_eq!(
        fs::read(shoot.join("frame1.jpg")).unwrap(),
        shutter_sample(&jpeg, 250)
    );
}

#[test]
fn local_gradients_survive_reload_and_proofing_without_leaking_masks() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let original = fs::read(t.join("shoot/portrait.jpg")).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let mut frame = server.state();
    let before = server.post("/edit/1/download", &frame);
    let linear = json!({"shape":"linear","start":[0.25,0.5],"end":[0.75,0.5],"exposure":1.0,"saturation":0,"feather":100,"invert":false});
    let radial = json!({"shape":"radial","start":[0.5,0.5],"end":[0.75,0.5],"exposure":0.0,"saturation":-100,"feather":65,"invert":false});
    let brush = json!({"shape":"brush","exposure":1.0,"saturation":0,"feather":60,"invert":false,"strokes":[
        {"radius":100,"erase":false,"points":[[2500,2500],[7500,2500]]},
        {"radius":80,"erase":true,"points":[[5000,2500]]}
    ]});
    let subject = json!({"shape":"subject","refine":true,"pattern":true,"start":[0.5,0.5],"end":[0.9,0.1],"exposure":0.15,"saturation":0,"feather":60,"invert":false});
    frame["gradients"] = json!([linear, radial, brush, subject]);
    let mut invalid = frame.clone();
    invalid["gradients"][3]["refine"] = json!(false);
    server.request("/edit/1/save", Some(&invalid), "", 400);
    invalid = frame.clone();
    invalid["gradients"][2]["refine"] = json!(true);
    server.request("/edit/1/save", Some(&invalid), "", 400);
    frame["gradients"][2]["strokes"][0]["radius"] = json!(200);
    server.request("/edit/1/save", Some(&frame), "", 400);
    frame["gradients"][2]["strokes"][0]["radius"] = json!(100);
    frame["inspect_gradient"] = json!(2);
    let brushed = image::load_from_memory(&server.post("/edit/1/preview", &frame))
        .unwrap()
        .to_rgb8();
    assert!(brushed[(55, 30)][0] > 240);
    assert!(brushed[(80, 30)][0] < 15);
    frame["gradients"][0]["feather"] = json!(0);
    server.request("/edit/1/save", Some(&frame), "", 400);
    frame["gradients"][0]["feather"] = json!(100);
    frame["inspect_gradient"] = json!(3);
    let subject_mask = image::load_from_memory(&server.post("/edit/1/preview", &frame))
        .unwrap()
        .to_rgb8();
    assert!(subject_mask[(80, 60)][0] > 225);
    assert!(subject_mask[(144, 12)][0] < 30);
    let mut solid = frame.clone();
    solid["gradients"][3]["solid"] = json!(true);
    server.request("/edit/1/save", Some(&solid), "", 400);
    solid["gradients"][3]
        .as_object_mut()
        .unwrap()
        .remove("refine");
    server.request("/edit/1/save", Some(&solid), "", 400);
    solid["gradients"][3]
        .as_object_mut()
        .unwrap()
        .remove("pattern");
    let mask = image::load_from_memory(&server.post("/edit/1/preview", &solid))
        .unwrap()
        .to_rgb8();
    assert!(mask[(80, 60)][0] > 225 && mask[(144, 12)][0] < 30);
    server.post("/edit/1/save", &solid);
    let reloaded = server.state();
    assert_eq!(reloaded["gradients"], solid["gradients"]);
    frame["revision"] = reloaded["revision"].clone();
    solid["revision"] = reloaded["revision"].clone();
    solid["gradients"][0]["solid"] = json!(true);
    server.request("/edit/1/save", Some(&solid), "", 400);
    frame["inspect_gradient"] = json!(4);
    server.request("/edit/1/preview", Some(&frame), "", 400);
    frame["inspect_gradient"] = json!(1);
    let mask = image::load_from_memory(&server.post("/edit/1/preview", &frame))
        .unwrap()
        .to_rgb8();
    assert!(mask[(80, 60)].0.iter().all(|c| *c > 240));
    assert!(mask[(20, 60)].0.iter().all(|c| *c < 15));
    let after = server.post("/edit/1/download", &frame);
    let rendered = image::load_from_memory(&after).unwrap().to_rgb8();
    assert!(rendered[(20, 60)][1] > 72);
    let centre = rendered[(80, 60)].0;
    assert!(centre[0].abs_diff(centre[1]) < 6 && centre[1].abs_diff(centre[2]) < 6);
    server.post("/edit/1/save", &frame);
    let saved = server.state();
    assert_eq!(saved["gradients"], frame["gradients"]);
    assert!(saved.get("inspect_gradient").is_none());
    assert!(after == server.post("/edit/1/download", &saved));
    server.post("/edit/1/copy", &saved);
    let pasted: Value = serde_json::from_slice(&server.post("/edit/1/paste-all", &saved)).unwrap();
    assert!(pasted["settings"].get("gradients").is_none());
    for (mode, folder, opts, expected) in [
        ("develop", "saved", vec!["--saved-edits"], &after),
        ("gallery", "proof", vec!["--saved-edits"], &after),
        ("develop", "match", vec!["--match-edit", "1"], &before),
    ] {
        let mut args = vec![mode, "shoot", folder];
        args.extend(opts);
        pkg.run(&args);
        assert!(&fs::read(t.join(folder).join("photo-000001.jpg")).unwrap() == expected);
        let manifest = fs::read_to_string(t.join(folder).join("manifest.json")).unwrap();
        assert_eq!(manifest.contains("\"gradients\""), folder == "saved");
    }
    assert_eq!(fs::read(t.join("shoot/portrait.jpg")).unwrap(), original);
}

#[test]
fn survey_details_use_original_pixels_and_check_the_source() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let file = t.join("shoot/portrait.jpg");
    let small = fs::read(&file).unwrap();
    fs::write(t.join("shoot/small.jpg"), &small).unwrap();
    image::RgbImage::from_fn(1376, 784, |x, y| {
        image::Rgb([x as u8, y as u8, (x ^ y) as u8])
    })
    .save(&file)
    .unwrap();
    let source = image::open(&file).unwrap().to_rgb8();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    for (x, y, left, top) in [
        (0, 0, 0, 0),
        (5000, 5000, 528, 232),
        (10000, 10000, 1056, 464),
    ] {
        let bytes = server.get(&format!("/api/detail/1/{x}/{y}"));
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::Png
        );
        let pixels = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert!(pixels == image::imageops::crop_imm(&source, left, top, 320, 320).to_image());
    }
    let pixels = image::load_from_memory(&server.get("/api/detail/2/5000/5000"))
        .unwrap()
        .to_rgb8();
    assert!(pixels == image::load_from_memory(&small).unwrap().to_rgb8());
    for path in [
        "/api/detail/1/10001/0",
        "/api/detail/1/5000/-1",
        "/api/detail/999/0/0",
    ] {
        server.request(path, None, "", 400);
    }
    fs::write(&file, small).unwrap();
    server.request("/api/detail/1/5000/5000", None, "", 400);
}

#[test]
#[ignore = "requires the LibRaw shared library from the desktop package"]
fn packaged_camera_profile_for_raw_proofs_and_delivery() {
    use moxcms::{ColorProfile, ProfileClass};
    use sha2::{Digest, Sha256};

    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = Installation::new(t);
    fs::create_dir(t.join("shoot")).unwrap();
    let source = t.join("shoot/capture.dng");
    fs::write(&source, test_negative()).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let mut p = ColorProfile::new_srgb();
    fs::write(t.join("display.icc"), p.encode().unwrap()).unwrap();
    p.profile_class = ProfileClass::InputDevice;
    p.cicp = None;
    for (name, gamma) in [("linear.icc", 1.), ("dark.icm", 1.8)] {
        p.red_trc = Some(moxcms::curve_from_gamma(gamma));
        p.green_trc = p.red_trc.clone();
        p.blue_trc = p.red_trc.clone();
        fs::write(t.join(name), p.encode().unwrap()).unwrap();
    }
    let hash = format!(
        "{:x}",
        Sha256::digest(fs::read(t.join("linear.icc")).unwrap())
    );
    for command in ["develop", "gallery"] {
        pkg.run(&[command, "shoot", command, "--camera-icc", "linear.icc"]);
        let manifest = fs::read_to_string(t.join(command).join("manifest.json")).unwrap();
        assert!(!manifest.contains("linear.icc"));
        assert_eq!(
            serde_json::from_str::<Value>(&manifest).unwrap()["camera_icc_sha256"],
            hash
        );
    }
    let output = fs::read(t.join("develop/photo-000001.jpg")).unwrap();
    assert!(output == fs::read(t.join("gallery/photo-000001.jpg")).unwrap());
    let image = image::load_from_memory(&output).unwrap().into_rgb8();
    let [r, g, b] = image.get_pixel(82, 60).0;
    assert!(
        r.abs_diff(g) < 10 && g.abs_diff(b) < 10 && g > 100 && g < 220,
        "linear camera midtone {r}/{g}/{b}"
    );
    pkg.run(&["develop", "shoot", "dark", "--camera-icc", "dark.icm"]);
    let dark = image::open(t.join("dark/photo-000001.jpg"))
        .unwrap()
        .into_rgb8();
    assert!(g.saturating_sub(dark.get_pixel(82, 60)[1]) > 20);
    assert!(fs::read(source).unwrap() == test_negative());

    let reject = |shoot: &str, options: &[&str], expected: &str| {
        let result = pkg
            .command()
            .args(["develop", shoot, "rejected", "--camera-icc"])
            .args(options)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(expected),
            "{error}"
        );
        assert!(!t.join("rejected").exists());
    };
    reject("shoot", &["display.icc"], "input-device");
    reject("shoot", &["linear.icc", "--saved-edits"], "--saved-edits");
    reject(
        "shoot",
        &["linear.icc", "--match-edit", "1"],
        "--match-edit",
    );
    fs::create_dir(t.join("raster")).unwrap();
    image.save(t.join("raster/sample.jpg")).unwrap();
    pkg.run(&["cull", "raster", "--no-export"]);
    reject("raster", &["linear.icc"], "RAW files only");
    let mut other = test_negative();
    other[518] = b'B'; // different EXIF model
    fs::write(t.join("shoot/other.dng"), other).unwrap();
    pkg.run(&["cull", "shoot", "--no-export"]);
    let review = pkg.start(&["review", "shoot"]);
    let frames: Vec<Value> = serde_json::from_slice(&review.get("/api/selections")).unwrap();
    assert_eq!(frames.len(), 2);
    let ids: Vec<_> = frames.iter().map(|r| &r["id"]).collect();
    review.post("/api/rate", &json!({"ids":ids,"star":5}));
    reject("shoot", &["linear.icc"], "each camera model");
}

#[test]
fn recheck_moved_import_without_card_and_report_all_damaged_copies() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let original = fs::read(t.join("shoot/portrait.jpg")).unwrap();
    fs::copy(t.join("shoot/portrait.jpg"), t.join("shoot/second.jpg")).unwrap();
    fs::write(t.join("shoot/portrait.xmp"), b"settings").unwrap();
    let import = pkg.run(&["import", "shoot", "library", "--backup", "mirror", "--yes"]);
    let summary = fs::read(import["manifest"].as_str().unwrap()).unwrap();
    fs::write(t.join("summary.json"), &summary).unwrap();
    fs::rename(t.join("shoot"), t.join("unmounted")).unwrap();
    fs::rename(t.join("library"), t.join("new library")).unwrap();
    fs::rename(t.join("mirror"), t.join("new backup")).unwrap();
    let both = [
        "verify-import",
        "summary.json",
        "--library",
        "new library",
        "--backup",
        "new backup",
    ];
    let checked = pkg.run(&both);
    assert_eq!(checked["library_verified"], 2);
    assert_eq!(checked["backup_verified"], 3);
    assert_eq!(checked["verified"], 5);

    let fail = |args: &[&str]| {
        let o = pkg.command().args(args).output().unwrap();
        assert!(!o.status.success(), "{args:?}");
        String::from_utf8(o.stderr).unwrap()
    };
    let backup = t.join("new backup");
    let mut damaged = original.clone();
    damaged[42] ^= 1;
    fs::write(backup.join("portrait.jpg"), &damaged).unwrap();
    fs::write(backup.join("second.jpg"), b"truncated").unwrap();
    fs::rename(backup.join("portrait.xmp"), backup.join("missing.xmp")).unwrap();
    let errors = fail(&both);
    for msg in [
        "3 file(s) failed",
        "portrait.jpg",
        "SHA-256 changed",
        "Size changed",
        "portrait.xmp",
        "Missing or unreadable",
    ] {
        assert!(errors.contains(msg), "{errors}");
    }
    assert_eq!(pkg.run(&both[..4])["verified"], 2);
    assert_eq!(fs::read(backup.join("portrait.jpg")).unwrap(), damaged);
    assert_eq!(fs::read(t.join("summary.json")).unwrap(), summary);
    assert!(!backup.join("portrait.xmp").exists());

    let recorded: Value = serde_json::from_slice(&summary).unwrap();
    let library = Path::new(recorded["destination"].as_str().unwrap());
    let edit = |key: &str, replacement: Value| {
        let mut data: Value = serde_json::from_slice(&summary).unwrap();
        *data.pointer_mut(key).unwrap() = replacement;
        fs::write(t.join("summary.json"), data.to_string()).unwrap();
        fail(&both)
    };
    assert!(edit("/completed", json!(false)).contains("completed"));
    assert!(edit("/copied", json!(0)).contains("Incomplete transfer"));
    assert!(edit(
        "/entries/0/dest",
        json!(library.join("../unmounted/portrait.jpg"))
    )
    .contains("Unsafe path"));
    assert!(
        edit("/entries/0/dest", json!(t.join("unmounted/portrait.jpg")))
            .contains("Unknown destination")
    );
    assert!(edit("/entries/0/sha256", json!("unknown")).contains("Invalid SHA-256"));
}

#[test]
fn library_only_import_recheck_refuses_unrecorded_backup_and_linked_media() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let import = pkg.run(&["import", "shoot", "library", "--yes"]);
    let summary = import["manifest"].as_str().unwrap();
    let args = ["verify-import", summary, "--library", "library"];
    assert_eq!(pkg.run(&args)["library_verified"], 1);
    let result = pkg
        .command()
        .args(["verify-import", summary, "--backup", "shoot"])
        .output()
        .unwrap();
    assert!(
        !result.status.success() && String::from_utf8_lossy(&result.stderr).contains("no backup")
    );
    #[cfg(unix)]
    {
        let data: Value = serde_json::from_slice(&fs::read(summary).unwrap()).unwrap();
        let file = Path::new(data["entries"][0]["dest"].as_str().unwrap());
        fs::rename(file, t.join("elsewhere.jpg")).unwrap();
        std::os::unix::fs::symlink(t.join("elsewhere.jpg"), file).unwrap();
        let result = pkg.command().args(args).output().unwrap();
        assert!(
            !result.status.success() && String::from_utf8_lossy(&result.stderr).contains("symlink")
        );
    }
}

#[test]
#[ignore = "requires the LibRaw shared library from the desktop package"]
fn cached_raw_scan_restores_plain_camera_name_and_preserves_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = Installation::new(t);
    fs::create_dir(t.join("shoot")).unwrap();
    // A TIFF negative routed through the ORF path exercises the same
    // catalogue repair as the proprietary headers in the parser tests.
    fs::write(t.join("shoot/test.orf"), test_negative()).unwrap();
    let args = [
        "library", "scan", "shoot", "--name", "Test", "--depth", "deep",
    ];
    assert_eq!(pkg.run(&args)["unavailable_previews"], 0);
    let row = || pkg.run(&["library", "find"])[0].clone();
    let first = row();
    assert_eq!(first["camera"], "Test body");
    assert!(first["preview"].is_string() && first["captured"].is_null());
    for old in [None, Some("\"Test body\"")] {
        {
            let db = rusqlite::Connection::open(t.join("library/catalog.sqlite3")).unwrap();
            db.execute("UPDATE assets SET camera=?", [old]).unwrap();
            db.execute("DELETE FROM asset_details", []).unwrap();
        }
        assert_eq!(pkg.run(&args)["cached"], 1);
        let restored = row();
        assert_eq!(restored["camera"], first["camera"]);
        assert_eq!(restored["preview"], first["preview"]);
        assert_eq!(restored["info"], first["info"]);
    }
}

#[test]
#[ignore = "requires the LibRaw shared library from the desktop package"]
fn paired_captures_share_review_and_keep_both_verified_originals() {
    let tmp = tempfile::tempdir().unwrap();
    let pkg = fixture(tmp.path());
    let t = pkg.path();
    let raw = test_negative();
    let jpg = fs::read(t.join("shoot/portrait.jpg")).unwrap();
    fs::write(t.join("shoot/portrait.DNG"), &raw).unwrap();
    let paired = ["cull", "shoot", "--pair-raw-jpeg", "--no-export"];
    let dry = pkg.run(&["cull", "shoot", "--pair-raw-jpeg", "--dry-run"]);
    assert_eq!(dry["captures"], 1);
    assert!(!t.join("shoot/.kehpt.db").exists());
    let result = pkg.run(&paired);
    assert_eq!(result["total_images"], 1);
    assert_eq!(result["total_files"], 2);
    assert_eq!(result["raw_jpeg_pairs"], 1);
    fs::write(t.join("refs.txt"), "portrait.jpg\n").unwrap();
    assert_eq!(
        pkg.run(&["eval", "shoot", "refs.txt", "--strict"])["true_positives"],
        1
    );
    let server = pkg.start(&["review", "shoot"]);
    let list: Value = serde_json::from_slice(&server.get("/api/selections")).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["filename"], "portrait.DNG");
    assert_eq!(list[0]["paired_jpeg"], "portrait.jpg");
    let id = list[0]["id"].as_i64().unwrap();
    server.post(&format!("/api/rate/{id}"), &json!({"star":5}));
    drop(server);
    assert_eq!(
        pkg.run(&["cull", "shoot", "--stages", "select", "--no-export"])["raw_jpeg_pairs"],
        1
    );
    assert_eq!(pkg.run(&paired)["kept"], 1);
    let export = pkg.run(&["export", "shoot"]);
    assert_eq!(export["written"], 1);
    assert_eq!(export["skipped"], 0);
    let sidecar = fs::read_to_string(t.join("shoot/portrait.xmp")).unwrap();
    assert!(sidecar.contains("xmp:Rating=\"5\""));
    fs::write(t.join("shoot/portrait.jpg.xmp"), "JPEG edits").unwrap();
    fs::write(t.join("shoot/portrait.DNG.xmp"), "RAW edits").unwrap();
    assert_eq!(
        pkg.run(&["gallery", "shoot", "proof", "--min-stars", "5"])["rendered"],
        1
    );
    fs::create_dir(t.join("out")).unwrap();
    fs::write(t.join("out/Client-0001.jpg"), "prior photo").unwrap();
    let copy = [
        "copy-picks",
        "shoot",
        "out",
        "--min-stars",
        "5",
        "--rename",
        "Client-{seq}",
    ];
    assert_eq!(pkg.run(&copy)["copied"], 5);
    assert_eq!(pkg.run(&copy)["already_present"], 5);
    for (ext, expected) in [
        ("DNG", raw.as_slice()),
        ("jpg", jpg.as_slice()),
        ("jpg.xmp", b"JPEG edits"),
        ("DNG.xmp", b"RAW edits"),
        ("xmp", sidecar.as_bytes()),
    ] {
        assert_eq!(
            fs::read(t.join(format!("out/Client-0001_1.{ext}"))).unwrap(),
            expected
        );
    }
    assert_eq!(
        fs::read(t.join("out/Client-0001.jpg")).unwrap(),
        b"prior photo"
    );
    let jpeg = t.join("shoot/portrait.jpg");
    let missing = t.join("temporarily-offline.jpg");
    fs::rename(&jpeg, &missing).unwrap();
    assert!(!pkg
        .command()
        .args(["copy-picks", "shoot", "blocked"])
        .output()
        .unwrap()
        .status
        .success());
    fs::rename(missing, &jpeg).unwrap();
    fs::write(&jpeg, vec![0; jpg.len()]).unwrap();
    for args in [
        &["copy-picks", "shoot", "blocked"][..],
        &["export", "shoot"],
    ] {
        assert!(!pkg.command().args(args).output().unwrap().status.success());
    }
    assert!(!t.join("blocked").exists());
    assert_eq!(
        fs::read_to_string(t.join("shoot/portrait.xmp")).unwrap(),
        sidecar
    );
    fs::write(jpeg, &jpg).unwrap();
    // Unpairing exposes the JPEG as a separate file. Pairing again must
    // never hide its subsequent human decision or change the RAW rating.
    assert_eq!(
        pkg.run(&["cull", "shoot", "--no-export"])["total_images"],
        2
    );
    let server = pkg.start(&["review", "shoot"]);
    let j = list[0]["jpeg_id"].as_i64().unwrap();
    server.post(&format!("/api/rate/{j}"), &json!({"star":4}));
    let result = pkg.command().args(paired).output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("manual decision"));
    let list: Vec<Value> = serde_json::from_slice(&server.get("/api/selections")).unwrap();
    assert_eq!(list.len(), 2);
    for (image, stars) in [(id, 5), (j, 4)] {
        assert_eq!(
            list.iter().find(|v| v["id"] == image).unwrap()["star"],
            stars
        );
    }
}

#[test]
fn saved_matte_survives_offline_reopen_without_models() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let mut frame = server.state();
    let baseline = server.post("/edit/1/download", &frame);
    server.request("/edit/1/select-subject", Some(&frame), "", 400);
    // An incompressible alpha plane exercises the larger editor-only body budget.
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::none());
    let data: Vec<u8> = (0..512 * 512)
        .map(|i| if i % 512 < 256 { 255 } else { 0 })
        .collect();
    z.write_all(&data).unwrap();
    let encoded = base64::encode(z.finish().unwrap());
    frame["gradients"] = json!([{"shape":"matte","matte":{"width":512,"height":512,"zlib":encoded},
        "invert":false,"exposure":-2.0,"saturation":0,"feather":60}]);
    let after = server.post("/edit/1/download", &frame);
    assert!(after != baseline);
    server.request("/api/rate", Some(&frame), "", 413);
    server.post("/edit/1/save", &frame);
    drop(server);
    let server = pkg.start(&["review", "shoot"]);
    let saved = server.state();
    assert_eq!(saved["gradients"], frame["gradients"]);
    assert!(server.post("/edit/1/download", &saved) == after);
    let mut broken = saved.clone();
    broken["gradients"][0]["matte"]["zlib"] = json!("invalid");
    server.request("/edit/1/save", Some(&broken), "", 400);
    assert_eq!(server.state()["revision"], saved["revision"]);
    pkg.run(&["develop", "shoot", "out", "--saved-edits"]);
    assert!(fs::read(t.join("out/photo-000001.jpg")).unwrap() == after);
}

#[test]
fn presence_matches_across_editor_cli_proof_and_preset() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let xml = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"><r:Description c:Texture="-65" c:Clarity2012="+42" c:Dehaze="-19" c:Sharpness="117" c:SharpenRadius="1.7" c:SharpenDetail="70" c:SharpenEdgeMasking="4"
        c:ShadowTint="+18" c:RedHue="-27" c:RedSaturation="15" c:GreenHue="46" c:GreenSaturation="-22" c:BlueHue="-44" c:BlueSaturation="+33"
        c:LuminanceSmoothing="70" c:LuminanceNoiseReductionDetail="26" c:LuminanceNoiseReductionContrast="11"
        c:ColorNoiseReduction="64" c:ColorNoiseReductionDetail="43" c:ColorNoiseReductionSmoothness="68"/></r:RDF>"#;
    fs::write(t.join("detail.xmp"), xml).unwrap();
    let preset = pkg.run(&["inspect-preset", "detail.xmp"]);
    assert_eq!(preset["skipped"], json!([]));
    assert_eq!(
        preset["changes"],
        json!({"texture":-65,"clarity":42,"dehaze":-19,"sharpen":117,"sharpen_radius":1.7,"sharpen_detail":70,"sharpen_masking":4,
        "calibration_tint":18,"calibration_red_hue":-27,"calibration_red_sat":15,
        "calibration_green_hue":46,"calibration_green_sat":-22,"calibration_blue_hue":-44,"calibration_blue_sat":33,
        "noise_luma":70,"noise_luma_detail":26,"noise_luma_contrast":11,
        "noise_color":64,"noise_color_detail":43,"noise_color_smoothness":68})
    );
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let html = String::from_utf8(server.get("/edit/1")).unwrap();
    let mut frame = server.state();
    let plain = server.post("/edit/1/download", &frame);
    for key in ["texture", "clarity"] {
        assert!(html.contains(&format!(r#"id="{key}" type="range" min="-100" max="100""#)));
        assert_eq!(frame["defaults"][key], 0);
        frame["settings"][key] = preset["changes"][key].clone();
    }
    let texture = server.post("/edit/1/download", &frame);
    assert!(texture != plain);
    assert!(html.contains(r#"id="dehaze" type="range" min="-100" max="100""#));
    assert_eq!(frame["defaults"]["dehaze"], 0);
    frame["settings"]["dehaze"] = preset["changes"]["dehaze"].clone();
    let presence = server.post("/edit/1/download", &frame);
    assert!(presence != texture);
    assert!(html.contains(r#"id="sharpen_radius" type="range" min="0.5" max="3" step="0.1""#));
    assert!(html.contains(r#"id="sharpen" type="range" min="0" max="150""#));
    for key in kehpt_render::sharpen::KEYS {
        frame["settings"][key] = preset["changes"][key].clone();
    }
    let sharp = server.post("/edit/1/download", &frame);
    assert!(sharp != presence);
    for (key, _, default) in kehpt_render::noise::CONTROLS {
        assert!(html.contains(&format!(r#"id="{key}" type="range" min="0" max="100""#)));
        assert_eq!(frame["defaults"][key], default);
        frame["settings"][key] = preset["changes"][key].clone();
    }
    let reduced = server.post("/edit/1/download", &frame);
    assert!(reduced != sharp);
    for (key, _, _) in kehpt_render::calibration::CONTROLS {
        assert!(html.contains(&format!(r#"id="{key}" type="range" min="-100" max="100""#)));
        assert_eq!(frame["defaults"][key], 0);
        frame["settings"][key] = preset["changes"][key].clone();
    }
    let enhanced = server.post("/edit/1/download", &frame);
    assert!(enhanced != reduced);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"], frame["settings"]);
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    pkg.run(&["develop", "shoot", "preset", "--preset", "detail.xmp"]);
    pkg.run(&[
        "develop",
        "shoot",
        "manual",
        "--texture",
        "-65",
        "--clarity",
        "42",
        "--calibration-tint",
        "18",
        "--calibration-red-hue",
        "-27",
        "--calibration-red-sat",
        "15",
        "--calibration-green-hue",
        "46",
        "--calibration-green-sat",
        "-22",
        "--calibration-blue-hue",
        "-44",
        "--calibration-blue-sat",
        "33",
        "--dehaze",
        "-19",
        "--sharpen",
        "117",
        "--sharpen-radius",
        "1.7",
        "--sharpen-detail",
        "70",
        "--sharpen-masking",
        "4",
        "--noise-luma",
        "70",
        "--noise-luma-detail",
        "26",
        "--noise-luma-contrast",
        "11",
        "--noise-color",
        "64",
        "--noise-color-detail",
        "43",
        "--noise-color-smoothness",
        "68",
    ]);
    for name in ["proof", "preset", "manual"] {
        assert!(
            fs::read(t.join(name).join("photo-000001.jpg")).unwrap() == enhanced,
            "{name}"
        );
    }
}

#[test]
fn grading_transfers_all_four_wheels_to_editor_cli_proof_and_preset() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let pkg = fixture(t);
    let xml = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/">
      <r:Description c:SplitToningShadowHue="225" c:SplitToningShadowSaturation="26" c:ColorGradeShadowLum="-11"
       c:ColorGradeMidtoneHue="136" c:ColorGradeMidtoneSat="12" c:ColorGradeMidtoneLum="3"
       c:SplitToningHighlightHue="28" c:SplitToningHighlightSaturation="42" c:ColorGradeHighlightLum="8"
       c:ColorGradeGlobalHue="318" c:ColorGradeGlobalSat="7" c:ColorGradeGlobalLum="-4"
       c:SplitToningBalance="-21" c:ColorGradeBlending="55"/>
    </r:RDF>"#;
    fs::write(t.join("grade.xmp"), xml).unwrap();
    let preset = pkg.run(&["inspect-preset", "grade.xmp"]);
    assert_eq!(preset["skipped"], json!([]));
    assert_eq!(preset["changes"].as_object().unwrap().len(), 14);
    pkg.run(&["cull", "shoot", "--no-export"]);
    let server = pkg.start(&["review", "shoot"]);
    let html = String::from_utf8(server.get("/edit/1")).unwrap();
    let mut frame = server.state();
    let plain = server.post("/edit/1/download", &frame);
    let mut cmd = pkg.command();
    cmd.args(["develop", "shoot", "manual"]);
    for (field, expected) in kehpt_render::grading::controls()
        .zip([225, 26, -11, 136, 12, 3, 28, 42, 8, 318, 7, -4, -21, 55])
    {
        let k = field.key;
        let needle = format!(
            r#"id="{k}" type="range" min="{}" max="{}""#,
            field.min, field.max
        );
        assert!(html.contains(&needle), "{k}");
        assert_eq!(frame["defaults"][k], field.default);
        assert_eq!(preset["changes"][k], expected);
        frame["settings"][k] = json!(expected);
        cmd.arg(format!("--{}", k.replace('_', "-")))
            .arg(expected.to_string());
    }
    let graded = server.post("/edit/1/download", &frame);
    assert!(graded != plain);
    server.post("/edit/1/save", &frame);
    assert_eq!(server.state()["settings"], frame["settings"]);
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    pkg.run(&["develop", "shoot", "preset", "--preset", "grade.xmp"]);
    pkg.run(&["gallery", "shoot", "proof", "--saved-edits"]);
    for name in ["proof", "preset", "manual"] {
        assert!(
            fs::read(t.join(name).join("photo-000001.jpg")).unwrap() == graded,
            "{name}"
        );
    }
}
