//! Black-box checks on the packaged interface. No interpreter, models or network.
mod common;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::{tempdir, TempDir};

fn fixture(n: u8) -> TempDir {
    let t = tempdir().unwrap();
    let path = t.path().join("shoot");
    fs::create_dir(&path).unwrap();
    for i in 1..=n {
        let im = image::RgbImage::from_fn(96, 72, |x, y| {
            image::Rgb([(x * i as u32) as u8, (y * 2) as u8, i * 23])
        });
        im.save(path.join(format!("frame-{i}.jpg"))).unwrap();
    }
    t
}
fn invoke(t: &Path, args: &[&str]) -> Output {
    common::engine()
        .current_dir(t)
        .args(args)
        .env("HOME", t)
        .env("USERPROFILE", t)
        .env("KEHPT_CATALOG", t.join("store"))
        .env("KEHPT_CONFIG", t.join("config.json"))
        .output()
        .unwrap()
}
fn run(t: &Path, args: &[&str]) -> Value {
    let out = invoke(t, args);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn import_stop_signal_is_job_scoped_and_never_reports_a_false_completion() {
    let tmp = fixture(2);
    let dir = tmp.path();
    let marker = dir.join("stop");
    fs::write(&marker, b"").unwrap();
    let check_stopped = |args: &[&str]| {
        let result = common::engine()
            .current_dir(dir)
            .env("HOME", dir)
            .env("USERPROFILE", dir)
            .env("KEHPT_CONFIG", dir.join("config.json"))
            .env("KEHPT_IMPORT_PROGRESS", "1")
            .env("KEHPT_IMPORT_CANCEL", &marker)
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr)
            .lines()
            .filter_map(|s| s.strip_prefix("KEHPT_PROGRESS "))
            .any(|s| serde_json::from_str::<Value>(s).unwrap()["stopped"] == true));
    };
    for flag in ["--dry-run", "--yes"] {
        check_stopped(&["import", "shoot", "primary", "--backup", "backup", flag]);
        assert!(!dir.join("primary").exists() && !dir.join("backup").exists());
    }
    let result = run(dir, &["import", "shoot", "primary", "--yes"]);
    assert_eq!(result["completed"], true);
    let verify = [
        "verify-import",
        result["manifest"].as_str().unwrap(),
        "--library",
        "primary",
    ];
    check_stopped(&verify);
    assert_eq!(run(dir, &verify)["library_verified"], 2);
}

#[test]
fn card_backup_idempotence_and_containment() {
    let tmp = fixture(2);
    let t = tmp.path();
    let args = ["import", "shoot", "primary", "--backup", "backup", "--yes"];
    assert_eq!(run(t, &args)["copied"], 4);
    assert_eq!(run(t, &args)["already_present"], 4);
    assert!(!invoke(t, &["import", "shoot", "shoot/nested", "--yes"])
        .status
        .success());
    assert!(!invoke(
        t,
        &[
            "import",
            "shoot",
            "outside",
            "--folder-format",
            "../%Y",
            "--yes"
        ]
    )
    .status
    .success());
    assert!(!t.join("shoot/nested").exists());
}

#[test]
fn foreign_xmp_protection_verified_backup_and_reexport() {
    let tmp = fixture(1);
    let t = tmp.path();
    let p = t.join("shoot/frame-1.xmp");
    fs::write(&p, "third party editor").unwrap();
    assert_eq!(run(t, &["cull", "shoot"])["export"]["protected"], 1);
    assert_eq!(fs::read_to_string(&p).unwrap(), "third party editor");
    assert_eq!(
        run(t, &["export", "shoot", "--overwrite-sidecars"])["backed_up"],
        1
    );
    assert_eq!(
        fs::read_to_string(t.join("shoot/frame-1.xmp.kehpt-bak")).unwrap(),
        "third party editor"
    );
    assert_eq!(run(t, &["export", "shoot"])["written"], 1);
    let altered = fs::read_to_string(&p).unwrap().replace(
        "<rdf:Description",
        "<rdf:Description xmp:CreatorTool=\"Other\"",
    );
    fs::write(&p, &altered).unwrap();
    assert_eq!(run(t, &["export", "shoot"])["protected"], 1);
    assert_eq!(fs::read_to_string(&p).unwrap(), altered);
}
#[test]
fn training_ratings_recull_delivery_and_eval() {
    let tmp = fixture(8);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute_batch(
        "UPDATE selections SET human_override=1, selected=image_id%2, star=5*(image_id%2);",
    )
    .unwrap();
    let model = run(t, &["taste", "train", "shoot", "--project"]);
    assert_eq!(model["stats"]["human_samples"], 8);
    assert_eq!(
        run(t, &["cull", "shoot", "--count", "1", "--no-export"])["kept"],
        4
    );
    let n: i64 = db
        .query_row(
            "SELECT count(*) FROM scores WHERE taste_score BETWEEN 0 AND 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 8);
    assert_eq!(
        run(
            t,
            &["copy-picks", "shoot", "delivery", "--tiers", "--by-scene"]
        )["copied"],
        4
    );
    assert!(t.join("delivery/Tier_A/Scene_001/frame-1.jpg").exists());
    assert_eq!(
        run(t, &["eval", "shoot", "delivery", "--min-stars", "5"])["f1"],
        1.
    );
}
#[test]
fn proof_return_and_stale_original() {
    let tmp = fixture(1);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    run(
        t,
        &[
            "gallery",
            "shoot",
            "proof",
            "--title",
            "<script>evil()</script>",
            "--shadows",
            "15",
            "--vignette",
            "-50",
            "--grain",
            "31",
        ],
    );
    let index = fs::read_to_string(t.join("proof/index.html")).unwrap();
    assert!(!index.contains("<script>evil()") && !index.contains("frame-1.jpg"));
    let v: Value =
        serde_json::from_slice(&fs::read(t.join("proof/manifest.json")).unwrap()).unwrap();
    let fav = json!({"gallery_id":v["gallery_id"],"favourites":[v["entries"][0]["file"]]});
    fs::write(t.join("picks.json"), fav.to_string()).unwrap();
    let mut args = ["develop", "shoot", "final", "--favourites", "picks.json"];
    let blocked = invoke(t, &args);
    assert!(!blocked.status.success() && !t.join("final").exists());
    let err = String::from_utf8(blocked.stderr).unwrap();
    let token = err
        .split("--accept-changes ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let mut approve = args.to_vec();
    approve.extend(["--accept-changes", token]);
    let mut stale = approve.clone();
    stale.extend(["--exposure", "0.5"]);
    assert!(!invoke(t, &stale).status.success() && !t.join("final").exists());
    assert_eq!(run(t, &approve)["rendered"], 1);
    assert!(image::open(t.join("final/photo-000001.jpg")).is_ok());
    // Simulate a proof issued by an older installation.
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    let key = format!("proof:v1:{}", v["gallery_id"].as_str().unwrap());
    let issued: String = db
        .query_row("SELECT value FROM project_meta WHERE key=?", [&key], |r| {
            r.get(0)
        })
        .unwrap();
    let mut issued: Value = serde_json::from_str(&issued).unwrap();
    let first = issued["photo-000001.jpg"].as_object_mut().unwrap();
    assert!(first.remove("recipe").is_some());
    assert!(v["entries"][0].get("recipe").is_none() && !index.contains("recipe"));
    db.execute(
        "UPDATE project_meta SET value=? WHERE key=?",
        [issued.to_string(), key],
    )
    .unwrap();
    drop(db);
    args[2] = "older";
    let legacy = invoke(t, &args);
    assert!(!legacy.status.success() && !t.join("older").exists());
    let notice = String::from_utf8(legacy.stderr).unwrap();
    assert!(notice.contains("older proof"));
    let mut accept = args.to_vec();
    accept.extend([
        "--accept-changes",
        notice.split_once("--accept-changes ").unwrap().1.trim(),
    ]);
    assert_eq!(run(t, &accept)["unverified_edits"], 1);
    args[2] = "changed";
    fs::write(t.join("shoot/frame-1.jpg"), "replaced").unwrap();
    assert!(!invoke(t, &args).status.success());
    assert!(!t.join("changed").exists());
}
#[test]
fn library_offline_search_stable_identity_and_gather() {
    let tmp = fixture(2);
    let t = tmp.path();
    let scan = [
        "library", "scan", "shoot", "--name", "Test", "--depth", "deep",
    ];
    assert_eq!(run(t, &scan)["files"], 2);
    assert_eq!(run(t, &scan)["cached"], 2);
    run(t, &["library", "label", "album", "Clients", "1", "2"]);
    run(t, &["library", "label", "tag", "Portrait", "1"]);
    assert_eq!(
        run(t, &["library", "find", "portrait", "--save", "People"])[0]["id"],
        1
    );
    assert_eq!(run(t, &["library", "find", "--similar", "1"])[0]["id"], 2);
    fs::rename(t.join("shoot"), t.join("disconnected")).unwrap();
    assert_eq!(run(t, &["library", "find", "--bin", "People"])[0]["id"], 1);
    let gather = ["library", "gather", "Clients", "output"];
    assert!(!invoke(t, &gather).status.success());
    assert!(!t.join("output").exists());
    fs::rename(t.join("disconnected"), t.join("shoot")).unwrap();
    assert_eq!(run(t, &gather)["copied"], 2);
    assert_eq!(run(t, &gather)["already_present"], 2);
    fs::write(t.join("shoot/frame-2.jpg"), "gone").unwrap();
    assert!(!invoke(t, &gather).status.success());
}
#[cfg(unix)]
#[test]
fn symlinked_cache_and_database_rejected() {
    use std::os::unix::fs::symlink;
    for path in [".kehpt.db", ".kehpt_previews"] {
        let tmp = fixture(1);
        let t = tmp.path();
        let out = t.join("outside");
        fs::create_dir(&out).unwrap();
        symlink(&out, t.join("shoot").join(path)).unwrap();
        assert!(!invoke(t, &["cull", "shoot"]).status.success());
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    }
}

#[test]
fn individual_stages_do_not_publish_partial_picks() {
    let tmp = fixture(3);
    let t = tmp.path();
    let stage = |id: &str| {
        run(
            t,
            &[
                "cull",
                "shoot",
                "--stages",
                id,
                "--workers",
                "1",
                "--score-workers",
                "2",
            ],
        )
    };
    let init = stage("ingest");
    assert_eq!(init["total_images"], 3);
    assert_eq!(init["kept"], 0);
    assert_eq!(stage("cluster")["total_groups"], 3);
    assert_eq!(stage("score")["kept"], 0);
    assert!(!t.join("shoot/kehpt_selections.csv").exists());
    assert_eq!(stage("select")["kept"], 1);
    assert!(t.join("shoot/kehpt_selections.csv").is_file());
}

#[test]
fn backup_keeps_card_tree_and_xmp_option() {
    let tmp = fixture(1);
    let t = tmp.path();
    fs::create_dir_all(t.join("shoot/DCIM/100TEST")).unwrap();
    fs::rename(
        t.join("shoot/frame-1.jpg"),
        t.join("shoot/DCIM/100TEST/card.jpg"),
    )
    .unwrap();
    fs::write(t.join("shoot/DCIM/100TEST/card.xmp"), "foreign").unwrap();
    let outcome = run(
        t,
        &[
            "import",
            "shoot",
            "primary",
            "--backup",
            "secondary",
            "--yes",
            "--rename",
            "new-{seq}",
            "--no-xmp",
        ],
    );
    assert_eq!(outcome["copied"], 2);
    assert!(t.join("secondary/DCIM/100TEST/card.jpg").is_file());
    assert!(!t.join("secondary/DCIM/100TEST/card.xmp").exists());
}

#[test]
fn tagged_display_p3_converts_to_srgb() {
    use image::ImageEncoder;
    let tmp = fixture(1);
    let t = tmp.path();
    let input = t.join("shoot/frame-1.jpg");
    let mut encoder =
        image::codecs::jpeg::JpegEncoder::new_with_quality(fs::File::create(&input).unwrap(), 100);
    encoder
        .set_icc_profile(moxcms::ColorProfile::new_display_p3().encode().unwrap())
        .unwrap();
    encoder
        .encode(
            &[200u8, 100, 50].repeat(64 * 64),
            64,
            64,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    run(t, &["cull", "shoot", "--no-export"]);
    run(t, &["develop", "shoot", "developed"]);
    let out = image::open(t.join("developed/photo-000001.jpg"))
        .unwrap()
        .into_rgb8();
    let pixel = out.get_pixel(30, 30);
    assert!(
        pixel[0] > 207 && pixel[1] < 99 && pixel[2] < 45,
        "{pixel:?}"
    );
}

#[test]
fn installed_command_runs_without_interpreter_or_checkout() {
    let tmp = tempdir().unwrap();
    let t = tmp.path();
    let install = run(t, &["install", "standalone"]);
    assert_eq!(install["changed"], true);
    let result = Command::new(install["path"].as_str().unwrap())
        .current_dir(t)
        .env("PATH", "")
        .arg("--version")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains(env!("CARGO_PKG_VERSION")));
    assert_eq!(run(t, &["install", "standalone"])["changed"], false);
}

#[test]
fn selection_explains_each_decision_and_preserves_overrides() {
    let tmp = fixture(5);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute_batch("UPDATE scores SET composite=0.4,sharpness=1,exposure=1,blink_flag=0,face_count=0;
        UPDATE scores SET composite=0.8,blink_flag=1,sharpness=0.2 WHERE image_id=1;
        UPDATE scores SET blink_flag=1 WHERE image_id=2;
        UPDATE scores SET sharpness=0.1 WHERE image_id=3;
        UPDATE scores SET exposure=0.1 WHERE image_id=4;
        UPDATE selections SET human_override=1,reason='chosen manually',selected=0 WHERE image_id=5;").unwrap();
    run(
        t,
        &[
            "cull",
            "shoot",
            "--stages",
            "select",
            "--count",
            "1",
            "--no-export",
        ],
    );
    let reasons: Vec<String> = db
        .prepare("SELECT reason FROM selections ORDER BY image_id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        reasons,
        [
            "blink-detected (kept — group best), soft-focus (kept — group best), no faces",
            "blink-detected",
            "too-soft",
            "bad-exposure",
            "chosen manually"
        ]
    );
}

#[test]
fn old_project_retains_ratings_and_five_control_edits_after_recull() {
    use sha2::{Digest, Sha256};
    let tmp = fixture(1);
    let t = tmp.path();
    let original = fs::read(t.join("shoot/frame-1.jpg")).unwrap();
    let args = ["cull", "shoot", "--no-export"];
    run(t, &args);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute_batch(
        "ALTER TABLE scores DROP COLUMN taste_score;
        DELETE FROM project_meta WHERE key LIKE 'native:%';
        UPDATE selections SET selected=1, human_override=1, star=5, reason='client pick';",
    )
    .unwrap();
    let old = json!({
        "revision": "original",
        "sha256": format!("{:x}", Sha256::digest(&original)),
        "settings": {"look":"mono","exposure":0.25,"saturation":1,"contrast":1,"soften":0}
    })
    .to_string();
    db.execute(
        "INSERT INTO project_meta(key,value) VALUES('develop:v1:1',?)",
        [&old],
    )
    .unwrap();
    assert_eq!(run(t, &args)["kept"], 1);
    assert!(db
        .prepare("SELECT taste_score FROM scores")
        .unwrap()
        .exists([])
        .unwrap());
    assert!(db
        .prepare(
            "SELECT 1 FROM selections WHERE star=5 AND human_override=1 AND reason='client pick'"
        )
        .unwrap()
        .exists([])
        .unwrap());
    run(
        t,
        &[
            "develop",
            "shoot",
            "delivery",
            "--min-stars",
            "5",
            "--saved-edits",
        ],
    );
    let manifest: Value =
        serde_json::from_slice(&fs::read(t.join("delivery/manifest.json")).unwrap()).unwrap();
    let settings = &manifest["entries"][0]["adjustments"];
    assert_eq!(settings["look"], "mono");
    assert_eq!(settings["exposure"], 0.25);
    assert_eq!(settings["grain"], 0);
    assert_eq!(settings["midpoint"], 50);
    let record: String = db
        .query_row(
            "SELECT value FROM project_meta WHERE key='develop:v1:1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(record, old);
    assert_eq!(fs::read(t.join("shoot/frame-1.jpg")).unwrap(), original);
}

#[test]
fn import_keeps_both_sidecar_styles_and_leaves_edited_duplicates_alone() {
    let tmp = tempdir().unwrap();
    let t = tmp.path();
    fs::create_dir_all(t.join("card/DCIM")).unwrap();
    fs::create_dir_all(t.join("backup/DCIM")).unwrap();
    fs::write(t.join("card/DCIM/frame.CR3"), "camera bytes").unwrap();
    fs::write(t.join("card/DCIM/frame.XMP"), "stem edits").unwrap();
    fs::write(t.join("card/DCIM/frame.CR3.xmp"), "full edits").unwrap();
    fs::write(t.join("backup/DCIM/frame.CR3.xmp"), "other card").unwrap();
    let args = [
        "import",
        "card",
        "library",
        "--backup",
        "backup",
        "--rename",
        "pic-{seq}",
        "--yes",
    ];
    let result = run(t, &args);
    assert_eq!(result["copied"], 6);
    let primary = walkdir::WalkDir::new(t.join("library"))
        .into_iter()
        .map(Result::unwrap)
        .find(|entry| entry.file_name() == "pic-0001.CR3")
        .unwrap()
        .into_path();
    for (parent, stem) in [
        (primary.parent().unwrap(), "pic-0001"),
        (t.join("backup/DCIM").as_path(), "frame_1"),
    ] {
        for (ext, text) in [
            ("CR3", "camera bytes"),
            ("XMP", "stem edits"),
            ("CR3.xmp", "full edits"),
        ] {
            assert_eq!(
                fs::read_to_string(parent.join(format!("{stem}.{ext}"))).unwrap(),
                text
            );
        }
    }
    let check_retry = |matching: u64| {
        let retry = run(t, &args);
        assert_eq!(retry["copied"], 0);
        assert_eq!(retry["matching_sidecars"], matching);
        let check = run(
            t,
            &[
                "verify-import",
                retry["manifest"].as_str().unwrap(),
                "--library",
                "library",
            ],
        );
        assert_eq!(check["library_verified"], 1 + matching);
        retry
    };
    check_retry(2);
    fs::write(primary.with_extension("XMP"), "later edits").unwrap();
    assert_eq!(check_retry(1)["omitted_sidecars"], 1);
    assert_eq!(
        fs::read_to_string(primary.with_extension("XMP")).unwrap(),
        "later edits"
    );
    assert_eq!(
        fs::read_to_string(t.join("backup/DCIM/frame.CR3.xmp")).unwrap(),
        "other card"
    );
    assert!(!t.join("backup/DCIM/frame.CR3").exists());
}

#[test]
fn delivery_resolves_sidecar_collision_before_copying_the_photo() {
    let tmp = fixture(1);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    fs::write(t.join("shoot/frame-1.xmp"), "current edit").unwrap();
    fs::write(t.join("shoot/frame-1.jpg.xmp"), "other editor").unwrap();
    fs::create_dir(t.join("delivery")).unwrap();
    fs::write(t.join("delivery/pick.XMP"), "prior edit").unwrap();
    let args = ["copy-picks", "shoot", "delivery", "--rename", "pick"];
    assert_eq!(run(t, &args)["copied"], 3);
    assert_eq!(run(t, &args)["already_present"], 3);
    assert_eq!(
        fs::read_to_string(t.join("delivery/pick.XMP")).unwrap(),
        "prior edit"
    );
    assert!(!t.join("delivery/pick.jpg").exists());
    for ext in ["jpg", "xmp", "jpg.xmp"] {
        assert_eq!(
            fs::read(t.join(format!("delivery/pick_1.{ext}"))).unwrap(),
            fs::read(t.join(format!("shoot/frame-1.{ext}"))).unwrap()
        );
    }
}

#[test]
fn project_move_preserves_edits_decisions_proofs_and_restorable_database() {
    use sha2::{Digest, Sha256};
    let tmp = fixture(2);
    let t = tmp.path();
    let shoot = t.join("shoot");
    fs::create_dir(shoot.join("camera B")).unwrap();
    fs::rename(
        shoot.join("frame-2.jpg"),
        shoot.join("camera B/frame-2.jpg"),
    )
    .unwrap();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(shoot.join(".kehpt.db")).unwrap();
    db.execute_batch(
        "UPDATE selections SET selected=1,human_override=1,star=5;
        DELETE FROM project_meta WHERE key LIKE 'native:sha256:%';",
    )
    .unwrap();
    let original: String = db
        .query_row("SELECT path FROM images WHERE id=1", [], |r| r.get(0))
        .unwrap();
    let edit = json!({"sha256":format!("{:x}",Sha256::digest(fs::read(&original).unwrap())),
        "revision":"sample","settings":{"look":"mono","exposure":0.25,"contrast":1,"saturation":1,"soften":0}});
    db.execute(
        "INSERT INTO project_meta VALUES('develop:v1:1',?)",
        [edit.to_string()],
    )
    .unwrap();
    drop(db);
    run(t, &["gallery", "shoot", "proofs", "--saved-edits"]);
    let proof: Value =
        serde_json::from_slice(&fs::read(t.join("proofs/manifest.json")).unwrap()).unwrap();
    fs::write(
        t.join("return.json"),
        json!({"gallery_id":proof["gallery_id"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let moved = t.join("new shoot");
    fs::rename(&shoot, &moved).unwrap();
    // Never trust an unverified original just because its name and size match.
    assert!(!invoke(t, &["relink", "new shoot"]).status.success());
    fs::rename(&moved, &shoot).unwrap();
    assert_eq!(
        run(t, &["verify", "shoot", "--dry-run"])["new_checksums"],
        1
    );
    assert_eq!(run(t, &["verify", "shoot"])["new_checksums"], 1);
    assert_eq!(run(t, &["verify", "shoot"])["new_checksums"], 0);
    fs::rename(&shoot, &moved).unwrap();
    fs::remove_dir_all(moved.join(".kehpt_previews")).unwrap();
    let dry = run(t, &["relink", "new shoot", "--dry-run"]);
    assert_eq!(dry["files"], 2);
    assert!(dry["backup"].is_null());
    assert!(!moved.join(".kehpt_previews").exists());
    let file = moved.join("frame-1.jpg");
    let bytes = fs::read(&file).unwrap();
    fs::write(&file, vec![1; bytes.len()]).unwrap();
    assert!(!invoke(t, &["relink", "new shoot"]).status.success());
    fs::write(&file, &bytes).unwrap();
    let token = dry["planToken"].as_str().unwrap();
    let alternate = t.join("other location");
    fs::rename(&moved, &alternate).unwrap();
    let stale = invoke(t, &["relink", "other location", "--expect", token]);
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("changed since review"));
    assert!(!alternate.join(".kehpt_previews").exists());
    fs::rename(&alternate, &moved).unwrap();
    let result = run(t, &["relink", "new shoot", "--expect", token]);
    assert_eq!(result["planToken"], dry["planToken"]);
    assert_eq!(result["relinked"], true);
    let previous = Connection::open(result["backup"].as_str().unwrap()).unwrap();
    assert_eq!(
        previous
            .query_row("SELECT path FROM images WHERE id=1", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        original
    );
    let db = Connection::open(moved.join(".kehpt.db")).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM selections WHERE human_override=1 AND star=5",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    let preview: String = db
        .query_row("SELECT preview_path FROM images WHERE id=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(image::open(preview).is_ok());
    drop(db);
    assert_eq!(
        run(
            t,
            &[
                "develop",
                "new shoot",
                "delivery",
                "--saved-edits",
                "--favourites",
                "return.json"
            ]
        )["rendered"],
        1
    );
    let manifest: Value =
        serde_json::from_slice(&fs::read(t.join("delivery/manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["entries"][0]["adjustments"]["look"], "mono");
    assert_eq!(run(t, &["cull", "new shoot", "--no-export"])["kept"], 2);
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn replaced_original_with_same_size_and_time_cannot_inherit_decisions() {
    let tmp = fixture(2);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute_batch("UPDATE selections SET selected=1,human_override=1,star=5;")
        .unwrap();
    let p = t.join("shoot/frame-2.jpg");
    let mtime = p.metadata().unwrap().modified().unwrap();
    let mut bytes = fs::read(&p).unwrap();
    bytes[9] ^= 1;
    fs::write(&p, &bytes).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    for args in [
        &["verify", "shoot"][..],
        &["cull", "shoot", "--force"],
        &["export", "shoot"],
        &["copy-picks", "shoot", "delivery"],
        &["develop", "shoot", "renders"],
        &["gallery", "shoot", "proofs"],
    ] {
        let out = invoke(t, args);
        assert!(!out.status.success(), "{args:?}");
    }
    for path in [
        "delivery",
        "renders",
        "proofs",
        "shoot/frame-1.xmp",
        "shoot/frame-2.xmp",
        "shoot/kehpt_selections.csv",
    ] {
        assert!(!t.join(path).exists(), "{path}");
    }
    assert_eq!(fs::read(p).unwrap(), bytes);
}

#[test]
fn relink_check_reports_progress_and_can_stop_without_a_backup() {
    let tmp = fixture(2);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let moved = t.join("relocated");
    fs::rename(t.join("shoot"), &moved).unwrap();
    let marker = t.join("stop");
    let check = || {
        common::engine()
            .current_dir(t)
            .args(["relink", "relocated", "--dry-run"])
            .env("KEHPT_IMPORT_PROGRESS", "1")
            .env("KEHPT_IMPORT_CANCEL", &marker)
            .output()
            .unwrap()
    };
    fs::write(&marker, b"").unwrap();
    let stopped = check();
    assert!(!stopped.status.success());
    assert!(String::from_utf8_lossy(&stopped.stderr).contains(r#""stopped":true"#));
    fs::remove_file(&marker).unwrap();
    let result = check();
    assert!(result.status.success());
    let events = String::from_utf8(result.stderr).unwrap();
    assert!(!events.contains("frame-"));
    let updates: Vec<Value> = events
        .lines()
        .filter_map(|line| line.strip_prefix("KEHPT_PROGRESS "))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(updates.len(), 3);
    assert_eq!(updates[2]["done"], 2);
    assert_eq!(updates[2]["total"], 2);
    assert!(updates[2]["bytes"].as_u64().unwrap() > 0);
    assert!(fs::read_dir(&moved).unwrap().all(|item| !item
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".bak")));
}

#[test]
fn library_relink_requires_matching_deep_hashes_and_preserves_offline_records() {
    let tmp = fixture(2);
    let t = tmp.path();
    let mut scan = [
        "library", "scan", "shoot", "--name", "Travel", "--depth", "light",
    ];
    run(t, &scan);
    let new = t.join("new volume");
    let src = t.join("shoot");
    let args = ["library", "relink", "Travel", "new volume"];
    fs::rename(&src, &new).unwrap();
    assert!(!invoke(t, &args).status.success());
    fs::rename(&new, &src).unwrap();
    scan[6] = "deep";
    run(t, &scan);
    run(t, &["library", "label", "album", "Print", "1", "2"]);
    run(t, &["library", "label", "tag", "Landscape", "1"]);
    let before = run(t, &["library", "find", "landscape", "--save", "Prints"]);
    fs::rename(&src, &new).unwrap();
    let p = new.join("frame-2.jpg");
    let bytes = fs::read(&p).unwrap();
    fs::remove_file(&p).unwrap();
    assert!(!invoke(t, &args).status.success());
    fs::write(&p, vec![0; bytes.len()]).unwrap();
    assert!(!invoke(t, &args).status.success());
    let find = ["library", "find", "--bin", "Prints"];
    assert_eq!(run(t, &find), before);
    fs::write(&p, &bytes).unwrap();
    let mut check = args.to_vec();
    check.push("--dry-run");
    let checked = run(t, &check);
    assert_eq!(checked["files"], 2);
    assert_eq!(checked["offline"], 0);
    assert_eq!(run(t, &find), before);
    let mut apply = args.to_vec();
    apply.extend(["--expect", checked["planToken"].as_str().unwrap()]);
    // A later rescan can drop an asset even though every remaining file
    // still passes the checksum check.
    let catalogue = t.join("store");
    let db = Connection::open(catalogue.join("catalog.sqlite3")).unwrap();
    db.execute("UPDATE assets SET present=0 WHERE id=2", [])
        .unwrap();
    let stale = invoke(t, &apply);
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("changed since review"));
    let reduced = run(t, &check);
    assert_eq!(reduced["offline"], 1);
    assert_eq!(reduced["files"], 1);
    assert_ne!(reduced["planToken"], checked["planToken"]);
    assert!(fs::read_dir(&catalogue).unwrap().all(|item| !item
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".bak")));
    assert_eq!(run(t, &find), before);
    db.execute("UPDATE assets SET present=1 WHERE id=2", [])
        .unwrap();
    drop(db);
    let res = run(t, &apply);
    assert_eq!(res["planToken"], checked["planToken"]);
    let backup = Connection::open(res["backup"].as_str().unwrap()).unwrap();
    assert_eq!(
        backup
            .query_row("SELECT root FROM drives", [], |r| r.get::<_, String>(0))
            .unwrap(),
        before[0]["root"]
    );
    let found = run(t, &find);
    assert_ne!(before[0]["root"], found[0]["root"]);
    for key in ["id", "preview", "tags", "digest"] {
        assert_eq!(found[0][key], before[0][key]);
    }
    assert_eq!(
        run(t, &["library", "gather", "Print", "delivery"])["copied"],
        2
    );
}

#[test]
fn library_empty_mount_preserves_offline_records_until_reconnected() {
    let tmp = fixture(2);
    let t = tmp.path();
    let scan = [
        "library", "scan", "shoot", "--name", "Travel", "--depth", "deep",
    ];
    run(t, &scan);
    run(t, &["library", "label", "album", "Print", "1", "2"]);
    let before = run(
        t,
        &["library", "find", "--album", "Print", "--save", "Prints"],
    );
    assert_eq!(before.as_array().unwrap().len(), 2);
    let overview = ["library", "overview"];
    let previous = run(t, &overview);
    assert_eq!(previous["frames"].as_array().unwrap().len(), 2);

    let source = t.join("shoot");
    let unplugged = t.join("unplugged");
    fs::rename(&source, &unplugged).unwrap();
    fs::create_dir(&source).unwrap();
    fs::write(source.join(".DS_Store"), "hidden").unwrap();
    let failure = invoke(t, &["library", "scan", "shoot", "--name", "Travel"]);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("previously populated"));
    assert_eq!(run(t, &overview), previous);
    assert_eq!(run(t, &["library", "find", "--bin", "Prints"]), before);

    fs::rename(&source, t.join("empty")).unwrap();
    fs::rename(unplugged, &source).unwrap();
    assert_eq!(run(t, &scan)["cached"], 2);
    assert_eq!(
        run(t, &["library", "gather", "Print", "delivery"])["copied"],
        2
    );
    // A normal partial removal must still be reflected in the next scan.
    fs::remove_file(source.join("frame-2.jpg")).unwrap();
    let after = run(t, &scan);
    assert_eq!(after["files"], 1);
    assert_eq!(after["missing"], 1);
}

#[test]
fn library_replacement_needs_a_verified_reconnect_even_at_the_same_path() {
    let tmp = fixture(2);
    let t = tmp.path();
    let src = t.join("shoot");
    let original = t.join("original");
    let scan = [
        "library", "scan", "shoot", "--name", "Travel", "--depth", "deep",
    ];
    let check = ["library", "relink", "Travel", "shoot", "--dry-run"];
    run(t, &scan);
    run(t, &["library", "label", "album", "Print", "1", "2"]);
    let query = ["library", "find", "--album", "Print"];
    let before = run(t, &query);
    assert!(!invoke(t, &check).status.success());
    fs::rename(&src, &original).unwrap();
    let restore = || {
        fs::create_dir(&src).unwrap();
        for name in ["frame-1.jpg", "frame-2.jpg"] {
            fs::copy(original.join(name), src.join(name)).unwrap();
        }
    };
    restore();
    let name = "frame-2.jpg";
    let changed = src.join(name);
    let mut data = fs::read(&changed).unwrap();
    data[9] ^= 1;
    fs::write(&changed, data).unwrap();
    fs::File::options()
        .write(true)
        .open(&changed)
        .unwrap()
        .set_modified(original.join(name).metadata().unwrap().modified().unwrap())
        .unwrap();
    for depth in ["metadata", "light", "deep"] {
        let mut attempt = scan;
        attempt[6] = depth;
        let refused = invoke(t, &attempt);
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("Reconnect"));
    }
    let mismatch = invoke(t, &check);
    assert!(!mismatch.status.success());
    assert!(String::from_utf8_lossy(&mismatch.stderr).contains("Content mismatch"));
    assert_eq!(run(t, &query), before);
    fs::copy(original.join(name), changed).unwrap();
    let review = run(t, &check);
    assert_eq!(review["previous"], review["directory"]);
    assert_eq!(review["files"], 2);
    assert!(!invoke(t, &scan).status.success());

    // Identical files in a third folder still require a new review.
    fs::rename(&src, t.join("checked")).unwrap();
    restore();
    let apply = |review: &Value| {
        invoke(
            t,
            &[
                "library",
                "relink",
                "Travel",
                "shoot",
                "--expect",
                review["planToken"].as_str().unwrap(),
            ],
        )
    };
    let stale = apply(&review);
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("changed since review"));
    assert_eq!(run(t, &query), before);
    let next = run(t, &check);
    assert_ne!(review["planToken"], next["planToken"]);
    let applied = apply(&next);
    assert!(
        applied.status.success(),
        "{}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let result: Value = serde_json::from_slice(&applied.stdout).unwrap();
    assert!(Path::new(result["backup"].as_str().unwrap()).is_file());
    assert_eq!(run(t, &scan)["cached"], 2);
    let after = run(t, &query);
    for i in 0..2 {
        for field in ["id", "preview", "digest"] {
            assert_eq!(after[i][field], before[i][field]);
        }
    }
    assert_eq!(
        run(t, &["library", "gather", "Print", "copies"])["copied"],
        2
    );
    assert_eq!(fs::read_dir(src).unwrap().count(), 2);
}

#[test]
fn library_quick_scan_does_not_adopt_a_different_drive_or_write_a_marker() {
    let tmp = fixture(1);
    let t = tmp.path();
    let scan = [
        "library", "scan", "shoot", "--name", "Card", "--depth", "light",
    ];
    let src = t.join("shoot");
    let offline = t.join("unplugged");
    run(t, &scan);
    assert_eq!(fs::read_dir(&src).unwrap().count(), 1);
    fs::rename(&src, &offline).unwrap();
    fs::create_dir(&src).unwrap();
    fs::write(src.join("new.jpg"), b"unrelated").unwrap();
    assert!(!invoke(t, &scan).status.success());
    assert!(!invoke(t, &["library", "relink", "Card", "shoot"])
        .status
        .success());
    assert_eq!(run(t, &["library", "find"])[0]["path"], "frame-1.jpg");
    fs::rename(&src, t.join("other")).unwrap();
    fs::rename(offline, src).unwrap();
    assert_eq!(run(t, &scan)["cached"], 1);
}

#[test]
fn library_legacy_scan_checks_originals_before_remembering_a_folder() {
    let tmp = fixture(1);
    let t = tmp.path();
    let scan = [
        "library", "scan", "shoot", "--name", "Travel", "--depth", "deep",
    ];
    run(t, &scan);
    let store = t.join("store/catalog.sqlite3");
    let db = Connection::open(&store).unwrap();
    db.execute_batch("DROP TABLE drive_identity").unwrap();
    let original = t.join("shoot/frame-1.jpg");
    let old = fs::read(&original).unwrap();
    fs::write(&original, vec![0; old.len()]).unwrap();
    let refused = invoke(t, &scan);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("No files match"));
    fs::write(&original, old).unwrap();
    let check = ["library", "relink", "Travel", "shoot", "--dry-run"];
    assert_eq!(run(t, &check)["files"], 1);
    assert!(!db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name='drive_identity'")
        .unwrap()
        .exists([])
        .unwrap());
    assert_eq!(run(t, &scan)["files"], 1);
    assert!(!invoke(t, &check).status.success());
    db.execute_batch("DROP TABLE drive_identity").unwrap();
    assert_eq!(
        run(t, &["library", "relink", "Travel", "shoot"])["relinked"],
        true
    );
    assert_eq!(run(t, &scan)["cached"], 1);
}

#[test]
fn library_stop_and_large_file_progress_are_job_scoped() {
    let tmp = fixture(0);
    let t = tmp.path();
    let size = 16 * 1024 * 1024 + 7;
    fs::File::create(t.join("shoot/private.bin"))
        .unwrap()
        .set_len(size)
        .unwrap();
    let marker = t.join("stop");
    let scan = || {
        common::engine()
            .current_dir(t)
            .args([
                "library", "scan", "shoot", "--name", "Travel", "--depth", "deep",
            ])
            .env("KEHPT_CATALOG", t.join("store"))
            .env("KEHPT_IMPORT_PROGRESS", "1")
            .env("KEHPT_IMPORT_CANCEL", &marker)
            .output()
            .unwrap()
    };
    fs::write(&marker, b"").unwrap();
    let stopped = scan();
    assert!(!stopped.status.success());
    assert!(String::from_utf8_lossy(&stopped.stderr).contains(r#""stopped":true"#));
    assert_eq!(run(t, &["library", "overview"])["drives"], json!([]));
    fs::remove_file(&marker).unwrap();
    let done = scan();
    let log = String::from_utf8(done.stderr).unwrap();
    assert!(done.status.success(), "{log}");
    assert!(!log.contains("private.bin"));
    let events: Vec<Value> = log
        .lines()
        .filter_map(|line| line.strip_prefix("KEHPT_PROGRESS "))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(events
        .iter()
        .any(|e| e["done"] == 0 && e["bytes"] == size - 7));
    let saved = events.last().unwrap();
    assert_eq!(saved["stage"], "Saving catalogue");
    assert_eq!(saved["done"], 1);
    assert_eq!(saved["bytes"], size);
}

#[test]
fn deep_scan_rechecks_cached_files_with_preserved_timestamps() {
    let tmp = fixture(1);
    let t = tmp.path();
    let p = t.join("shoot/frame-1.jpg");
    let modified = p.metadata().unwrap().modified().unwrap();
    let scan = [
        "library", "scan", "shoot", "--name", "Media", "--depth", "deep",
    ];
    let query = ["library", "find", "frame-1"];
    run(t, &scan);
    let first = run(t, &query);
    let mut bytes = fs::read(&p).unwrap();
    bytes[9] ^= 1;
    fs::write(&p, bytes).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(run(t, &scan)["cached"], 0);
    let second = run(t, &query);
    assert_eq!(first[0]["mtime"], second[0]["mtime"]);
    assert_ne!(first[0]["digest"], second[0]["digest"]);
    assert_ne!(first[0]["preview"], second[0]["preview"]);
}

#[test]
fn mid_move_failure_rolls_back_every_record_and_preserves_wal_snapshot() {
    let tmp = fixture(2);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    fs::rename(t.join("shoot"), t.join("relocated")).unwrap();
    let db = Connection::open(t.join("relocated/.kehpt.db")).unwrap();
    db.execute_batch(
        "UPDATE selections SET star=5,human_override=1;
        CREATE TRIGGER abort_second BEFORE UPDATE OF path ON images
        WHEN NEW.id=2 BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
    )
    .unwrap();
    let paths = |c: &Connection| -> Vec<String> {
        c.prepare("SELECT path FROM images ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let before = paths(&db);
    let result = invoke(t, &["relink", "relocated"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("simulated failure"));
    assert_eq!(paths(&db), before);
    let snapshot = fs::read_dir(t.join("relocated"))
        .unwrap()
        .map(|d| d.unwrap().path())
        .find(|p| p.extension().is_some_and(|s| s == "bak"))
        .unwrap();
    let saved = Connection::open(snapshot).unwrap();
    assert_eq!(paths(&saved), before);
    assert_eq!(
        saved
            .query_row(
                "SELECT count(*) FROM selections WHERE star=5 AND human_override=1",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
    db.execute_batch("DROP TRIGGER abort_second").unwrap();
    assert_eq!(run(t, &["relink", "relocated"])["relinked"], true);
    assert_ne!(paths(&db), before);
}

#[test]
fn import_preflights_the_whole_card_and_logs_verified_pairs() {
    let tmp = fixture(2);
    let t = tmp.path();
    fs::copy(t.join("shoot/frame-1.jpg"), t.join("shoot/repeat.jpg")).unwrap();
    let base = [
        "import", "shoot", "library", "--backup", "backup", "--rename", "same",
    ];
    let check = run(t, &[&base[..], &["--dry-run"]].concat());
    assert_eq!(check["new"], 2);
    assert_eq!(check["duplicates_in_source"], 1);
    assert_eq!(check["duplicates"], 0);
    assert_eq!(
        check["bytes"],
        (1..=2)
            .map(|id| t
                .join(format!("shoot/frame-{id}.jpg"))
                .metadata()
                .unwrap()
                .len())
            .sum::<u64>()
    );
    assert!(!t.join("library").exists() && !t.join("backup").exists());
    let args = [&base[..], &["--yes"]].concat();
    let result = run(t, &args);
    assert_eq!(result["copied"], 5);
    assert_eq!(result["already_present"], 1);
    let manifest = Path::new(result["manifest"].as_str().unwrap());
    let dir = manifest.parent().unwrap();
    let data: Value = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
    assert_eq!(data["completed"], true);
    assert_eq!(data["aborted"], false);
    assert_eq!(data["images_copied"], 2);
    assert_eq!(data["backed_up"], 3);
    assert_eq!(data["skipped_duplicates"], 1);
    assert_eq!(data["bytes"], check["bytes"]);
    assert_eq!(data["entries"].as_array().unwrap().len(), 6);
    let read_csv = |name: &str| {
        csv::Reader::from_path(dir.join(name))
            .unwrap()
            .deserialize::<std::collections::HashMap<String, String>>()
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    let scan = read_csv("scan_manifest.csv");
    let log = read_csv("copy_log.csv");
    assert_eq!(scan.len(), 3);
    assert_eq!(log.len(), 3);
    let mut names = vec![];
    for (planned, actual) in scan.iter().zip(log) {
        assert_eq!(planned["source"], actual["source"]);
        assert_eq!(planned["sha256"], actual["sha256"]);
        assert!(actual["error"].is_empty());
        let src = fs::read(&actual["source"]).unwrap();
        assert_eq!(fs::read(&actual["backup"]).unwrap(), src);
        assert_eq!(fs::read(&actual["destination"]).unwrap(), src);
        match planned["status"].as_str() {
            "new" => {
                assert_eq!(actual["status"], "copied");
                assert_eq!(planned["planned_destination"], actual["destination"]);
                names.push(
                    Path::new(&actual["destination"])
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            "duplicate-in-source" => {
                assert_eq!(actual["status"], "skipped-duplicate");
                assert_eq!(planned["duplicate_of"], actual["destination"]);
            }
            _ => panic!("Unexpected scan status"),
        }
    }
    names.sort();
    assert_eq!(names, ["same.jpg", "same_1.jpg"]);
    let retry = run(t, &args);
    assert_eq!(retry["duplicates"], 3);
    assert_eq!(retry["copied"], 0);
    assert_eq!(retry["already_present"], 6);
    assert_ne!(result["manifest"], retry["manifest"]);
}

#[test]
fn invalid_import_plan_writes_nothing() {
    let tmp = fixture(2);
    let t = tmp.path();
    for flag in ["--yes", "--dry-run"] {
        assert!(!invoke(
            t,
            &[
                "import",
                "shoot",
                "library",
                "--backup",
                "backup",
                "--rename",
                "{invalid}",
                flag
            ]
        )
        .status
        .success());
        assert!(!t.join("library").exists());
        assert!(!t.join("backup").exists());
    }
}

#[test]
fn renamed_photos_do_not_inherit_another_frames_planned_sidecar() {
    for sidecar in ["first", "second"] {
        let tmp = tempdir().unwrap();
        let t = tmp.path();
        let card = t.join("card");
        fs::create_dir(&card).unwrap();
        fs::write(card.join("first.CR3"), "raw bytes").unwrap();
        fs::write(card.join("second.JPG"), "other photo").unwrap();
        fs::write(card.join(format!("{sidecar}.xmp")), "private edits").unwrap();
        let result = run(
            t,
            &["import", "card", "primary", "--rename", "shared", "--yes"],
        );
        let manifest: Value =
            serde_json::from_slice(&fs::read(result["manifest"].as_str().unwrap()).unwrap())
                .unwrap();
        let entries = manifest["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 3);
        for row in entries {
            let dest = Path::new(row["dest"].as_str().unwrap());
            if dest.extension().unwrap() != "xmp" {
                let source = Path::new(row["source"].as_str().unwrap());
                assert_eq!(
                    dest.with_extension("xmp").exists(),
                    source.file_stem().unwrap() == sidecar
                );
            }
        }
    }
}

#[test]
fn export_preflights_all_destinations_before_backups_or_writes() {
    let tmp = fixture(2);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute_batch("UPDATE selections SET selected=(image_id=1)")
        .unwrap();
    let first = t.join("shoot/frame-1.xmp");
    fs::write(&first, b"client edits").unwrap();
    let second = t.join("shoot/frame-2.XMP");
    fs::create_dir(&second).unwrap();
    for mode in [&["--dry-run"][..], &[]] {
        let mut args = vec!["export", "shoot", "--overwrite-sidecars"];
        args.extend_from_slice(mode);
        let result = invoke(t, &args);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("Not a sidecar"));
        assert_eq!(fs::read(&first).unwrap(), b"client edits");
        assert!(!first.with_extension("xmp.kehpt-bak").exists());
        assert!(!t.join("shoot/kehpt_selections.csv").exists());
    }
    fs::remove_dir(&second).unwrap();
    fs::write(&second, b"another edit").unwrap();
    let report = run(t, &["export", "shoot", "--overwrite-sidecars", "--dry-run"]);
    assert_eq!(report["backed_up"], 2);
    assert_eq!(fs::read(&first).unwrap(), b"client edits");
    assert_eq!(fs::read(&second).unwrap(), b"another edit");
    assert!(!t.join("shoot/frame-2.XMP.kehpt-bak").exists());
    let report = run(t, &["export", "shoot", "--overwrite-sidecars"]);
    assert_eq!(report["backed_up"], 2);
    assert_eq!(
        fs::read(t.join("shoot/frame-2.XMP.kehpt-bak")).unwrap(),
        b"another edit"
    );
}

#[test]
fn distinct_upper_and_lower_case_sidecars_are_ambiguous() {
    let tmp = fixture(1);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let lower = t.join("shoot/frame-1.xmp");
    let upper = t.join("shoot/frame-1.XMP");
    fs::write(&lower, "lower").unwrap();
    if upper.exists() {
        return;
    } // Case-insensitive volume.
    fs::write(&upper, "upper").unwrap();
    let out = invoke(t, &["export", "shoot", "--overwrite-sidecars"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Ambiguous XMP files"));
    assert_eq!(fs::read(&lower).unwrap(), b"lower");
    assert_eq!(fs::read(&upper).unwrap(), b"upper");
}

#[test]
fn desktop_strip_only_reads_cached_project_frames() {
    let tmp = fixture(7);
    let t = tmp.path();
    let db_path = t.join("shoot/.kehpt.db");
    assert!(!invoke(t, &["previews", "shoot"]).status.success());
    assert!(!db_path.exists());
    run(t, &["cull", "shoot", "--no-export", "--count", "2"]);
    let before = run(t, &["status", "shoot"]);
    let frames = run(t, &["previews", "shoot"]);
    assert_eq!(frames.as_array().unwrap().len(), 6);
    for item in frames.as_array().unwrap() {
        let p = Path::new(item["preview_path"].as_str().unwrap());
        assert!(p.is_file() && p.parent().unwrap().ends_with(".kehpt_previews"));
    }
    assert_eq!(before, run(t, &["status", "shoot"]));
    let db = Connection::open(db_path).unwrap();
    db.execute("UPDATE images SET preview_path=path", [])
        .unwrap();
    assert_eq!(run(t, &["previews", "shoot"]), json!([]));
    db.execute("UPDATE images SET preview_path=NULL", [])
        .unwrap();
    assert_eq!(run(t, &["previews", "shoot"]), json!([]));
}

#[test]
fn invalid_delivery_controls_leave_no_partial_folder() {
    let tmp = fixture(1);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    fs::write(t.join("bad.cube"), "LUT_3D_SIZE 65\n0 0 0\n").unwrap();
    for flags in [
        &["--lut", "bad.cube"][..],
        &["--auto-exposure", "--exposure", "1"],
        &["--auto-exposure", "--match-edit", "1"],
        &["--lut-strength", "70"],
        &["--lut", "bad.cube", "--lut-strength", "101"],
    ] {
        let args = [&["develop", "shoot", "out"][..], flags].concat();
        assert!(!invoke(t, &args).status.success(), "{args:?}");
        assert!(!t.join("out").exists());
    }
}

#[test]
fn adaptive_style_generalises_to_nearby_tones_and_rejects_invalid_profiles() {
    let tmp = fixture(0);
    let t = tmp.path();
    for (path, base) in [
        ("dark.jpg", 20),
        ("lifted.jpg", 50),
        ("light.jpg", 145),
        ("lowered.jpg", 115),
        ("shoot/a.jpg", 24),
        ("shoot/b.jpg", 141),
        ("check-a.jpg", 54),
        ("check-b.jpg", 111),
    ] {
        image::RgbImage::from_fn(128, 96, |x, _| image::Rgb([base + (x * 80 / 127) as u8; 3]))
            .save(t.join(path))
            .unwrap();
    }
    let pairs = [
        "--pair",
        "dark.jpg",
        "lifted.jpg",
        "--pair",
        "light.jpg",
        "lowered.jpg",
    ];
    let bad = [
        "learn-style",
        "invalid.json",
        "--adaptive",
        "--pair",
        "dark.jpg",
        "lifted.jpg",
    ];
    assert!(!invoke(t, &bad).status.success());
    assert!(!t.join("invalid.json").exists());
    run(t, &["cull", "shoot", "--no-export"]);
    Connection::open(t.join("shoot/.kehpt.db"))
        .unwrap()
        .execute_batch("UPDATE selections SET selected=1, human_override=1")
        .unwrap();
    let mut errors = Vec::new();
    for (style, dest, version) in [("all.json", "all", 1), ("adaptive.json", "adaptive", 2)] {
        let mut args = vec!["learn-style", style];
        if version == 2 {
            args.push("--adaptive");
        }
        args.extend(pairs);
        assert_eq!(run(t, &args)["samples"], 2);
        let mut profile: Value = serde_json::from_slice(&fs::read(t.join(style)).unwrap()).unwrap();
        assert_eq!(profile["version"], version);
        assert!(!profile.to_string().contains("dark.jpg"));
        assert_eq!(
            run(t, &["develop", "shoot", dest, "--style", style])["rendered"],
            2
        );
        let manifest: Value =
            serde_json::from_slice(&fs::read(t.join(dest).join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["style_sha256"].as_str().unwrap().len(), 64);
        let check = run(
            t,
            &[
                "evaluate-style",
                style,
                "--pair",
                "shoot/a.jpg",
                "check-a.jpg",
                "--pair",
                "shoot/b.jpg",
                "check-b.jpg",
            ],
        );
        assert_eq!(check["style_sha256"], manifest["style_sha256"]);
        assert_eq!(check["pairs"], 2);
        assert_eq!(check["metric"], "CIEDE2000");
        assert!(!check.to_string().contains(".jpg"));
        assert_eq!(check["entries"][0]["sample_count"], 128 * 96);
        assert!(check["entries"][1]["style_p95"].is_number());
        if version == 2 {
            assert_eq!(check["improved_pairs"], 2);
            assert!(check["style_mean"].as_f64().unwrap() < check["global_mean"].as_f64().unwrap());
        } else {
            assert_eq!(check["style_mean"], check["global_mean"]);
        }
        image::RgbImage::new(128, 72)
            .save(t.join("crop.png"))
            .unwrap();
        assert!(!invoke(
            t,
            &["evaluate-style", style, "--pair", "shoot/a.jpg", "crop.png"]
        )
        .status
        .success());
        let mut error = 0;
        for entry in manifest["entries"].as_array().unwrap() {
            let image = image::open(t.join(dest).join(entry["file"].as_str().unwrap()))
                .unwrap()
                .to_rgb8();
            let target = if entry["source"] == "a.jpg" { 94 } else { 151 };
            error += image.get_pixel(64, 48)[0].abs_diff(target) as u32;
        }
        errors.push(error);
        if version == 2 {
            profile["examples"][0]["tones"][0] = json!(255);
            fs::write(t.join("invalid.json"), profile.to_string()).unwrap();
            assert!(
                !invoke(t, &["gallery", "shoot", "bad", "--style", "invalid.json"])
                    .status
                    .success()
            );
            assert!(!t.join("bad").exists());
        }
    }
    assert!(errors[1] < 10 && errors[1] < errors[0], "{errors:?}");
}

#[test]
fn offline_order_validates_issued_prices_quantities_and_originals() {
    let temp = fixture(1);
    let t = temp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let list = t.join("list.json");
    let request = t.join("request.json");
    let mut prices: Value =
        serde_json::from_str(include_str!("../../../../examples/prices.json")).unwrap();
    prices["products"][0]["name"] = json!("A <script>unsafe()</script>");
    fs::write(&list, prices.to_string()).unwrap();
    run(
        t,
        &["gallery", "shoot", "proof", "--price-list", "list.json"],
    );
    let html = fs::read_to_string(t.join("proof/index.html")).unwrap();
    assert!(!html.contains("<script>unsafe()"));
    assert!(html.contains("id=\"orders\""));
    let manifest: Value =
        serde_json::from_slice(&fs::read(t.join("proof/manifest.json")).unwrap()).unwrap();
    let order = json!({"gallery_id":manifest["gallery_id"],"currency":"USD","subtotal_cents":6200,"items":[
        {"file":"photo-000001.jpg","code":"digital","quantity":1},
        {"file":"photo-000001.jpg","code":"print-8x10","quantity":2}
    ]});
    let args = ["quote", "shoot", "request.json", "quote.json"];
    fs::write(&request, order.to_string()).unwrap();
    fs::write(&list, "{}").unwrap();
    assert_eq!(run(t, &args)["quote"], "USD 62.00");
    let quote: Value = serde_json::from_slice(&fs::read(t.join("quote.json")).unwrap()).unwrap();
    assert_eq!(quote["items"][1]["amount_cents"], 3700);
    assert_eq!(quote["favourites"], json!(["photo-000001.jpg"]));
    assert!(!invoke(t, &args).status.success());
    assert_eq!(
        run(
            t,
            &["develop", "shoot", "delivery", "--favourites", "quote.json"]
        )["rendered"],
        1
    );
    let mut print = order.clone();
    print["items"].as_array_mut().unwrap().remove(0);
    print["subtotal_cents"] = json!(3700);
    fs::write(&request, print.to_string()).unwrap();
    run(t, &["quote", "shoot", "request.json", "print.json"]);
    assert!(!invoke(
        t,
        &["develop", "shoot", "digital", "--favourites", "print.json"]
    )
    .status
    .success());
    assert!(!t.join("digital").exists());
    let reject = |invalid: Value| {
        fs::write(&request, invalid.to_string()).unwrap();
        assert!(!invoke(t, &["quote", "shoot", "request.json", "bad.json"])
            .status
            .success());
        assert!(!t.join("bad.json").exists());
    };
    for (pointer, new) in [
        ("/subtotal_cents", json!(1)),
        ("/currency", json!("EUR")),
        ("/items/1/code", json!("unknown")),
        ("/items/0/file", json!("photo-123456.jpg")),
        ("/items/1/quantity", json!(100)),
        ("/items/1/quantity", json!(-1)),
        ("/gallery_id", json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
    ] {
        let mut bad = order.clone();
        *bad.pointer_mut(pointer).unwrap() = new;
        reject(bad);
    }
    let mut duplicate = print.clone();
    duplicate["items"]
        .as_array_mut()
        .unwrap()
        .push(print["items"][0].clone());
    duplicate["subtotal_cents"] = json!(7400);
    reject(duplicate);
    let mut digital = order.clone();
    digital["items"][0]["quantity"] = json!(2);
    digital["subtotal_cents"] = json!(8700);
    reject(digital);
    fs::write(t.join("shoot/frame-1.jpg"), "changed").unwrap();
    reject(order);
}

#[test]
fn strict_cull_evaluation_reports_group_conflicts_and_ambiguous_references() {
    let temp = fixture(0);
    let t = temp.path();
    let shot = t.join("shoot");
    let im = image::RgbImage::from_fn(80, 80, |x, y| image::Rgb([x as u8, y as u8, 110]));
    for n in 1..=3 {
        im.save(shot.join(format!("IMG_{n:04}.jpg"))).unwrap();
    }
    let cull = ["cull", "shoot", "--no-export", "--target", "100"];
    assert_eq!(run(t, &cull)["total_groups"], 1);
    let truth = t.join("picks.txt");
    fs::write(&truth, "IMG_0001.jpg\nIMG_0002.jpg").unwrap();
    let eval = ["eval", "shoot", "picks.txt", "--strict"];
    let report = run(t, &eval);
    assert_eq!(report["automatic_comparison"], true);
    assert_eq!(report["recall"], 0.5);
    assert_eq!(report["missed_frame_reasons"]["duplicate-inferior"], 1);
    assert_eq!(
        report["multiple_reference_picks_per_group"],
        json!([["img_0001", "img_0002"]])
    );
    assert_eq!(
        report["grouping_ceiling"],
        json!({"max_hits":1,"ceiling_recall":0.5,"group_limit_misses":1,"other_misses":0})
    );
    fs::write(&truth, "IMG_0002.jpg\nIMG_0003.jpg").unwrap();
    let miss = run(t, &eval);
    assert_eq!(miss["recall"], 0.);
    assert_eq!(miss["grouping_ceiling"]["ceiling_recall"], 0.5);
    assert_eq!(miss["grouping_ceiling"]["other_misses"], 1);
    fs::write(&truth, "img_0001.tif\nIMG_0001.jpg\nunknown.jpg").unwrap();
    assert!(!invoke(t, &eval).status.success());
    let regular = run(t, &eval[..3]);
    assert!(regular["grouping_ceiling"].is_null());
    assert_eq!(regular["reference_coverage"], 0.5);
    assert_eq!(regular["duplicate_reference_stems"], json!(["img_0001"]));
    fs::write(&truth, "IMG_0001.jpg").unwrap();
    fs::create_dir(shot.join("other")).unwrap();
    im.save(shot.join("other/IMG_0001.jpg")).unwrap();
    run(t, &cull);
    assert!(!invoke(t, &eval).status.success());
    assert_eq!(
        run(t, &eval[..3])["ambiguous_project_stems"],
        json!(["img_0001"])
    );
}

#[test]
fn filtered_searches_refresh_preserve_scope_and_leave_albums_when_removed() {
    let temp = fixture(2);
    let t = temp.path();
    let folder = t.join("shoot/Wedding day");
    fs::create_dir(&folder).unwrap();
    fs::copy(t.join("shoot/frame-1.jpg"), folder.join("first.jpg")).unwrap();
    let scan = [
        "library", "scan", "shoot", "--name", "Drive A", "--depth", "deep",
    ];
    run(t, &scan);
    let filter = [
        "library",
        "find",
        "--drive",
        "Drive A",
        "--folder",
        "Wedding day/",
        "--duplicates",
        "--save",
        "Copies",
    ];
    let first = run(t, &filter);
    assert_eq!(first.as_array().unwrap().len(), 1);
    let saved = ["library", "find", "--bin", "copies"];
    assert_eq!(run(t, &saved), first);
    assert!(!invoke(
        t,
        &["library", "find", "--bin", "Copies", "--drive", "Elsewhere"]
    )
    .status
    .success());
    fs::copy(t.join("shoot/frame-2.jpg"), folder.join("second.jpg")).unwrap();
    run(t, &scan);
    let refreshed = run(t, &saved);
    assert_eq!(refreshed.as_array().unwrap().len(), 2);
    let id = first[0]["id"].to_string();
    run(t, &["library", "label", "album", "Keeps", &id]);
    run(
        t,
        &["library", "find", "--album", "Keeps", "--save", "Copies"],
    );
    assert_eq!(run(t, &saved)[0]["id"], first[0]["id"]);
    assert_eq!(run(t, &saved).as_array().unwrap().len(), 1);
    run(t, &["library", "find", "second", "--save", "Copies"]);
    assert_eq!(run(t, &saved)[0]["path"], "Wedding day/second.jpg");
    run(t, &["library", "forget-search", "COPIES"]);
    assert!(!invoke(t, &saved).status.success());
    assert_eq!(
        run(t, &["library", "find", "--album", "Keeps"])[0]["id"],
        first[0]["id"]
    );
}

#[test]
fn selection_rejects_ambiguous_groups_without_erasing_existing_picks() {
    let tmp = fixture(4);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute("INSERT INTO groups(group_id,image_id) VALUES(99,1)", [])
        .unwrap();
    let decisions = || {
        db.query_row("SELECT group_concat(image_id || '-' || selected, ',') FROM (SELECT image_id,selected FROM selections ORDER BY image_id)",[],|r|r.get::<_,String>(0)).unwrap()
    };
    let before = decisions();
    let outcome = invoke(t, &["cull", "shoot", "--stages", "select", "--no-export"]);
    assert!(!outcome.status.success());
    assert!(String::from_utf8_lossy(&outcome.stderr).contains("multiple groups"));
    assert_eq!(decisions(), before);
    run(t, &["cull", "shoot", "--no-export"]);
    run(t, &["cull", "shoot", "--stages", "select", "--no-export"]);
    assert_eq!(decisions(), before);
}

#[test]
fn library_batches_reject_ambiguous_requests_and_skip_known_silent_video() {
    let tmp = fixture(1);
    let t = tmp.path();
    fs::write(t.join("shoot/no-audio.mp4"), "sample").unwrap();
    run(
        t,
        &[
            "library", "scan", "shoot", "--name", "Trial A", "--depth", "deep",
        ],
    );
    let db = Connection::open(t.join("store/catalog.sqlite3")).unwrap();
    let changed=db.execute("UPDATE media SET info=? WHERE asset IN (SELECT id FROM assets WHERE path='no-audio.mp4')",[r#"{"Video":"h264"}"#]).unwrap();
    assert_eq!(changed, 1);
    drop(db);
    let result = run(
        t,
        &[
            "library",
            "transcribe",
            "--batch-size",
            "2",
            "--",
            "Trial A",
        ],
    );
    assert_eq!(
        result,
        json!({"cached":0,"remaining":0,"transcribed":0,"no_audio":1})
    );
    for args in [
        &["setup", "--library-only"][..],
        &["library", "transcribe", "Trial A", "--batch-size", "0"],
        &[
            "library",
            "transcribe",
            "Trial A",
            "--force",
            "--batch-size",
            "1",
        ],
        &[
            "library",
            "index-photos",
            "--drive=Trial A",
            "--batch-size",
            "0",
        ],
        &[
            "library",
            "index-photos",
            "--drive=Missing",
            "--batch-size",
            "1",
        ],
    ] {
        assert!(!invoke(t, args).status.success(), "{args:?}");
    }
    assert!(!t.join(".kehpt/models").exists());
}

#[test]
fn album_rescan_never_silently_approves_a_replacement() {
    let tmp = fixture(2);
    let t = tmp.path();
    let scan = [
        "library", "scan", "shoot", "--name", "External", "--depth", "deep",
    ];
    run(t, &scan);
    let label = ["library", "label", "album", "Print", "1", "2"];
    run(t, &label);
    let first = t.join("shoot/frame-1.jpg");
    let second = t.join("shoot/frame-2.jpg");
    let old = fs::read(&first).unwrap();
    fs::copy(&second, &first).unwrap();
    fs::write(&second, old).unwrap();
    run(t, &scan);
    run(t, &label);
    let gather = ["library", "gather", "print", "dest"];
    let blocked = invoke(t, &gather);
    assert!(!blocked.status.success());
    assert_eq!(
        String::from_utf8_lossy(&blocked.stderr)
            .matches("replaced")
            .count(),
        2
    );
    assert!(!t.join("dest").exists());
    assert!(!invoke(
        t,
        &["library", "pin", "Print", "1", "--digest", "111111111111"]
    )
    .status
    .success());
    for asset in run(t, &["library", "find", "--album", "print"])
        .as_array()
        .unwrap()
    {
        run(
            t,
            &[
                "library",
                "pin",
                "Print",
                &asset["id"].to_string(),
                "--digest",
                asset["digest"].as_str().unwrap(),
            ],
        );
    }
    assert_eq!(run(t, &gather)["copied"], 2);
}

#[test]
fn selected_copy_requires_the_reviewed_bytes_and_targets() {
    let tmp = fixture(0);
    let t = tmp.path();
    let card = t.join("shoot");
    let selected = card.join("one.NEF");
    let edits = card.join("one.xmp");
    fs::write(&selected, "abcd").unwrap();
    fs::write(&edits, "first").unwrap();
    fs::write(t.join("list"), "one.NEF").unwrap();
    let args = [
        "import", "shoot", "lib", "--select", "list", "--backup", "backup", "--yes",
    ];
    let mut check = args.to_vec();
    check.push("--dry-run");
    let report = run(t, &check);
    let id = report["plan_id"].as_str().unwrap();
    let mut copy = args.to_vec();
    copy.extend(["--expect-plan", id]);
    let reject = |cmd: &[&str]| {
        let output = invoke(t, cmd);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Check Import again"));
        assert!(!t.join("lib").exists() && !t.join("backup").exists());
    };
    let stamp = selected.metadata().unwrap().modified().unwrap();
    fs::write(&selected, "abce").unwrap();
    fs::File::options()
        .write(true)
        .open(&selected)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    reject(&copy);
    fs::write(&selected, "abcd").unwrap();
    fs::File::options()
        .write(true)
        .open(&selected)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    fs::write(&edits, "other").unwrap();
    reject(&copy);
    fs::write(&edits, "first").unwrap();
    let mut changed = copy.clone();
    changed.extend(["--rename", "{date}_{name}"]);
    reject(&changed);
    fs::write(card.join("two.JPG"), "extra").unwrap();
    fs::write(t.join("list"), "one.NEF\ntwo.JPG").unwrap();
    reject(&copy);
    fs::write(t.join("list"), "one.NEF").unwrap();
    let done = run(t, &copy);
    assert_eq!(done["plan_id"], id);
    assert_eq!(done["copied"], 4);
    assert!(!t.join("backup/two.JPG").exists());
}

#[test]
fn selective_import_preserves_pairs_and_resume_destinations() {
    let tmp = fixture(0);
    let t = tmp.path();
    let card = t.join("shoot");
    fs::create_dir(card.join("sub")).unwrap();
    for name in [
        "A.NEF",
        "A.JPG",
        "A.xmp",
        "A.NEF.xmp",
        "A.JPG.xmp",
        "sub/A.JPG",
    ] {
        fs::write(card.join(name), name).unwrap();
    }
    let list = t.join("list");
    let args = [
        "import",
        "shoot",
        "lib",
        "--select",
        "list",
        "--backup",
        "b",
        "--skip-paired-jpegs",
        "--yes",
    ];
    for invalid in ["", "../A.JPG", "A.JPG\nA.JPG", "missing.jpg", "A.xmp"] {
        fs::write(&list, invalid).unwrap();
        assert!(!invoke(t, &args).status.success());
    }
    assert!(!t.join("lib").exists());
    fs::write(&list, "A.JPG").unwrap();
    let mut dry = args.to_vec();
    dry.push("--dry-run");
    let jpg = run(t, &dry);
    assert_eq!(jpg["files"], 1);
    assert_eq!(jpg["paired_jpegs_skipped"], 0);
    assert_eq!(jpg["sidecars"], 2);
    assert!(!t.join("lib").exists());
    fs::write(&list, "A.NEF\nA.JPG").unwrap();
    let result = run(t, &args);
    assert_eq!(result["copied"], 6);
    assert_eq!(result["excluded"]["paired"], json!(["A.JPG"]));
    assert_eq!(result["excluded"]["companions"], json!(["A.JPG.xmp"]));
    assert!(!t.join("b/A.JPG").exists());
    let frozen = result["selection_manifest"].as_str().unwrap();
    let retry = [
        "import", "shoot", "lib", "--resume", frozen, "--backup", "b", "--yes",
    ];
    let original = fs::read(result["manifest"].as_str().unwrap()).unwrap();
    let backup = t.join("b/A.NEF");
    fs::remove_file(&backup).unwrap();
    fs::write(card.join("A.NEF"), "B.NEF").unwrap();
    assert!(!invoke(t, &retry).status.success());
    assert!(!backup.exists());
    fs::write(card.join("A.NEF"), "A.NEF").unwrap();
    fs::write(&backup, "block").unwrap();
    assert!(!invoke(t, &retry).status.success());
    assert_eq!(fs::read(&backup).unwrap(), b"block");
    fs::remove_file(&backup).unwrap();
    let mut checked_retry = retry.to_vec();
    checked_retry.push("--dry-run");
    let preview = run(t, &checked_retry);
    assert_eq!(preview["resumed"], true);
    assert!(!backup.exists());
    checked_retry.pop();
    checked_retry.extend(["--expect-plan", preview["plan_id"].as_str().unwrap()]);
    let resumed = run(t, &checked_retry);
    assert_eq!(resumed["copied"], 1);
    assert_eq!(resumed["completed"], true);
    let verified = run(
        t,
        &[
            "verify-import",
            resumed["manifest"].as_str().unwrap(),
            "--library",
            "lib",
            "--backup",
            "b",
        ],
    );
    assert_eq!(verified["library_verified"], 3);
    assert_eq!(verified["backup_verified"], 3);
    let edit = Path::new(result["folders"][0].as_str().unwrap()).join("A.xmp");
    fs::write(&edit, "new edit").unwrap();
    let review = run(t, &retry);
    assert_eq!(review["needs_review"], true);
    assert_eq!(review["completed"], false);
    assert_eq!(fs::read(&edit).unwrap(), b"new edit");
    assert_eq!(
        fs::read(result["manifest"].as_str().unwrap()).unwrap(),
        original
    );
}

#[test]
fn film_fractional_rates_round_at_cuts_and_keep_exact_preview_timing() {
    let tmp = fixture(1);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    Connection::open(t.join("shoot/.kehpt.db"))
        .unwrap()
        .execute_batch("UPDATE selections SET selected=1;")
        .unwrap();
    let order = ["1"; 20].join(",");
    let made = run(
        t,
        &[
            "film",
            "create",
            "shoot",
            "ntsc",
            "--size",
            "64x36",
            "--fps",
            "29.97",
            "--seconds",
            "1",
            "--order",
            &order,
            "--dissolve",
            "4",
            "--zoom",
            "10",
        ],
    );
    assert_eq!(made["rate"], "30000/1001");
    assert_eq!(made["frames"], 599 - 19 * 4);
    let project = "ntsc/film.json";
    let check = run(t, &["film", "check", project]);
    assert_eq!(made["spans"], check["spans"]);
    let spans = check["spans"].as_array().unwrap();
    for (i, span) in spans.iter().enumerate() {
        let frame = |n: usize| (n * 30000 + 500) / 1001;
        assert_eq!(*span, json!([frame(i) - 4 * i, frame(i + 1) - 4 * i, i]));
    }
    let preview = invoke(t, &["film", "stream", project, "522", "523", "523"]);
    assert!(preview.status.success());
    let pic = kehpt_render::playback::Picture::read(&preview.stdout[..], 522, 523).unwrap();
    assert_eq!(pic.fps.to_string(), "30000/1001");
    let mut film: Value = serde_json::from_slice(&fs::read(t.join(project)).unwrap()).unwrap();
    film["clips"].as_array_mut().unwrap().truncate(1);
    for (frames, allowed) in [(107892, true), (107893, false)] {
        film["clips"][0]["duration"] = json!(frames);
        fs::write(t.join("ntsc/long.json"), film.to_string()).unwrap();
        assert_eq!(
            invoke(t, &["film", "check", "ntsc/long.json"])
                .status
                .success(),
            allowed
        );
    }
}

#[test]
fn film_develops_only_ordered_keepers_and_rejects_changed_media() {
    let tmp = fixture(4);
    let t = tmp.path();
    run(t, &["cull", "shoot", "--no-export"]);
    let db = Connection::open(t.join("shoot/.kehpt.db")).unwrap();
    db.execute_batch("UPDATE selections SET selected=image_id%2, star=5*(image_id%2);")
        .unwrap();
    for forbidden in [
        &["film", "create", "shoot", "shoot/out"][..],
        &["film", "create", "shoot", "cut", "--order", "2"],
        &["film", "create", "shoot", "cut", "--size", "127x72"],
        &["film", "create", "shoot", "cut", "--dissolve", "500"],
    ] {
        assert!(!invoke(t, forbidden).status.success());
    }
    assert!(!t.join("cut").exists());
    let create = [
        "film",
        "create",
        "shoot",
        "cut",
        "--min-stars",
        "5",
        "--order",
        "3,1",
        "--size",
        "128x72",
        "--seconds",
        "1",
        "--fps",
        "12",
        "--zoom",
        "5",
        "--dissolve",
        "4",
    ];
    let made = run(t, &create);
    assert_eq!(made["clips"], 2);
    assert_eq!(made["frames"], 20);
    assert!(!invoke(t, &create).status.success());
    let p = "cut/film.json";
    let project = fs::read_to_string(t.join(p)).unwrap();
    assert!(!project.contains("shoot"));
    let check = run(t, &["film", "check", p]);
    assert_eq!(check["checksums"], true);
    assert_eq!(check["spans"], json!([[0, 12, 0], [8, 20, 1]]));
    assert_eq!(made["spans"], check["spans"]);
    assert_eq!(made["revision"], check["revision"]);
    let changes = json!({"revision": check["revision"], "shots": [
        {"shot":1,"at":14,"duration":6,"track":2},
        {"shot":2,"at":0,"duration":14,"track":2}
    ]});
    fs::write(t.join("changes.json"), changes.to_string()).unwrap();
    let draft = invoke(
        t,
        &[
            "film",
            "stream",
            p,
            "0",
            "20",
            "20",
            "--changes",
            "changes.json",
        ],
    );
    assert!(draft.status.success());
    let revision = "cut/revision.json";
    let revise = ["film", "revise", p, "changes.json", revision];
    let saved = run(t, &revise);
    assert_eq!(saved["film"], "revised");
    let reopened = invoke(t, &["film", "stream", revision, "0", "20", "20"]);
    assert!(reopened.status.success());
    assert!(!draft.stdout.is_empty());
    assert_eq!(draft.stdout, reopened.stdout);
    assert_eq!(saved["spans"], json!([[0, 14, 2], [14, 20, 2]]));
    assert_ne!(saved["revision"], check["revision"]);
    assert_eq!(
        run(t, &["film", "check", revision])["revision"],
        saved["revision"]
    );
    let mut expected: Value = serde_json::from_str(&project).unwrap();
    for (i, edit) in changes["shots"].as_array().unwrap().iter().enumerate() {
        for key in ["at", "duration", "track"] {
            expected["clips"][i][key] = edit[key].clone();
        }
    }
    let updated: Value = serde_json::from_slice(&fs::read(t.join(revision)).unwrap()).unwrap();
    assert_eq!(updated, expected);
    assert_eq!(fs::read_to_string(t.join(p)).unwrap(), project);
    assert!(!invoke(t, &revise).status.success());
    let export = run(t, &["film", "package", revision, "alternate", "--dry-run"]);
    run(
        t,
        &[
            "film",
            "package",
            revision,
            "alternate",
            "--expect",
            export["planToken"].as_str().unwrap(),
        ],
    );
    assert!(t.join("alternate/data/revision.json").is_file());
    assert!(!t.join("alternate/data/film.json").exists());
    assert_eq!(
        run(t, &["film", "check", "alternate/data/revision.json"])["revision"],
        saved["revision"]
    );
    fs::write(t.join("cut/private.txt"), "private").unwrap();
    let plan = run(t, &["film", "package", p, "handover", "--dry-run"]);
    assert!(!t.join("handover").exists());
    assert!(
        !invoke(t, &["film", "package", p, "handover", "--expect", "stale"])
            .status
            .success()
    );
    run(
        t,
        &[
            "film",
            "package",
            p,
            "handover",
            "--expect",
            plan["planToken"].as_str().unwrap(),
        ],
    );
    assert!(!t.join("handover/data/private.txt").exists());
    run(
        t,
        &[
            "oml",
            "restore",
            "handover/Project.ml",
            "restored",
            "--select",
            "data/film.json",
        ],
    );
    assert_eq!(run(t, &["film", "check", "restored/data/film.json"]), check);
    let a = run(t, &["film", "still", p, "a.png", "--at", "10"]);
    run(t, &["film", "still", p, "b.png", "--at", "0"]);
    let b = run(t, &["film", "still", p, "c.png", "--at", "10"]);
    assert_eq!(a["sha256"], b["sha256"]);
    assert!(!invoke(t, &["film", "still", p, "a.png"]).status.success());
    assert!(!invoke(t, &["film", "still", p, "end.png", "--at", "20"])
        .status
        .success());
    assert!(!t.join("end.png").exists());
    let original = t.join("cut/media/photo1.png");
    fs::copy(t.join("cut/media/photo2.png"), original).unwrap();
    assert!(!invoke(t, &["film", "check", p]).status.success());
    assert!(!invoke(
        t,
        &["film", "revise", p, "changes.json", "cut/damaged.json"]
    )
    .status
    .success());
    assert!(!t.join("cut/damaged.json").exists());
    assert!(!invoke(t, &["film", "package", p, "damaged"])
        .status
        .success());
    assert!(!t.join("damaged").exists());
    assert!(!invoke(t, &["film", "still", p, "changed.png"])
        .status
        .success());
    assert!(!t.join("changed.png").exists());
}

#[test]
fn film_revisions_check_the_snapshot_and_resolve_shots_before_reordering() {
    let tmp = fixture(0);
    let t = tmp.path();
    image::RgbImage::new(16, 16).save(t.join("a.png")).unwrap();
    let timeline = json!({"version":1,"rate":"24","size":[16,16],"media":{"a":"a.png"},
        "markers":{"intro":1},
        "clips":[{"id":"late","track":0,"src":"a","at":8,"in":0,"duration":6},
        {"id":"early","track":1,"src":"a","at":0,"in":0,"duration":12,
        "transform":{"tx":[{"at":0,"value":0.5},{"at":4,"value":1.0}]}}]});
    fs::write(t.join("film.json"), timeline.to_string()).unwrap();
    let original = run(t, &["film", "check", "film.json"]);
    let edit = json!({"shot":1,"at":3,"duration":12,"track":2});
    let change = |shots: Value, out: &str| {
        fs::write(
            t.join("changes.json"),
            json!({"revision":original["revision"],"shots":shots}).to_string(),
        )
        .unwrap();
        invoke(t, &["film", "revise", "film.json", "changes.json", out])
    };
    for bad in [
        json!([]),
        json!([edit, edit]),
        json!([{"shot":3,"at":0,"duration":3,"track":0}]),
        json!([{"shot":1,"at":3,"duration":12,"track":0}]),
        json!([{"shot":1,"at":3,"duration":0,"track":2}]),
        json!([{"shot":1,"at":86400,"duration":1,"track":2}]),
        json!([{"shot":1,"at":3,"duration":12,"track":2,"src":"new"}]),
    ] {
        assert!(!change(bad, "bad.json").status.success());
        assert!(!t.join("bad.json").exists());
    }
    for out in [
        "media.sha256.json",
        "MEDIA.SHA256.JSON",
        "film.json",
        "shoot/cut.json",
        "cut.png",
    ] {
        assert!(!change(json!([edit]), out).status.success());
    }
    assert!(change(json!([edit]), "cut.json").status.success());
    let saved: Value = serde_json::from_slice(&fs::read(t.join("cut.json")).unwrap()).unwrap();
    let mut expected = timeline.clone();
    expected["clips"][1]["at"] = json!(3);
    expected["clips"][1]["track"] = json!(2);
    assert_eq!(saved, expected);
    expected["clips"][1]["id"] = json!("replacement");
    expected["clips"][1]["at"] = json!(0);
    expected["clips"][1]["track"] = json!(1);
    fs::write(t.join("film.json"), expected.to_string()).unwrap();
    assert!(!change(json!([edit]), "stale.json").status.success());
    assert!(!t.join("stale.json").exists());
}

#[test]
fn film_samples_layers_and_fails_closed_on_unsupported_edits() {
    let tmp = fixture(0);
    let t = tmp.path();
    for (file, rgb) in [("red.png", [255u8, 0, 0]), ("blue.png", [0, 0, 255])] {
        image::RgbImage::from_pixel(16, 16, image::Rgb(rgb))
            .save(t.join(file))
            .unwrap();
    }
    let timeline = json!({"version":1,"rate":"24","size":[16,16],"media":{"a":"red.png","b":"blue.png"},
        "clips":[{"id":"a","track":0,"src":"a","at":0,"in":0,"duration":6},
        {"id":"b","track":1,"src":"b","at":2,"in":0,"duration":6,
        "transform":{"opacity":[{"at":0,"value":0.0},{"at":4,"value":1.0}]}}]});
    let save = |v: &Value| fs::write(t.join("film.json"), v.to_string()).unwrap();
    save(&timeline);
    let play = |from: &str, end: &str| invoke(t, &["film", "stream", "film.json", from, end, "8"]);
    let stream = play("0", "8");
    assert!(stream.status.success(), "{:?}", stream.stderr);
    let mut bytes = &stream.stdout[..];
    for (start, until, rgb) in [
        (0, 2, [255, 0, 0]),
        (2, 3, [255, 0, 0]),
        (3, 4, [191, 0, 64]),
        (4, 5, [128, 0, 128]),
        (5, 6, [64, 0, 191]),
        (6, 8, [0, 0, 255]),
    ] {
        let pic = kehpt_render::playback::Picture::read(&mut bytes, start, 8).unwrap();
        assert_eq!(
            (pic.size, pic.fps, pic.until),
            ([16, 16], kehpt_render::frame_rate::FrameRate::CINEMA, until)
        );
        assert!(pic.rgb.as_chunks::<3>().0.iter().all(|p| *p == rgb));
    }
    assert!(bytes.is_empty());
    assert!(!play("4", "4").status.success());
    assert!(!play("0", "9").status.success());
    let mut wide = timeline.clone();
    wide["size"] = json!([1280, 640]);
    wide["clips"][0]["transform"] = json!({"tx":[{"at":0,"value":320.0}]});
    save(&wide);
    let part = play("1", "2");
    let pic = kehpt_render::playback::Picture::read(&part.stdout[..], 1, 2).unwrap();
    assert_eq!(pic.size, [640, 320]);
    assert_eq!(&pic.rgb[319 * 3..321 * 3], &[0, 0, 0, 255, 0, 0]);
    save(&timeline);
    let sheet = run(
        t,
        &["film", "sheet", "film.json", "sheet.png", "--count", "4"],
    );
    assert_eq!(sheet["samples"], json!([0, 2, 4, 7]));
    let grid = image::open(t.join("sheet.png")).unwrap().into_rgb8();
    assert_eq!(grid.dimensions(), (1296, 324));
    assert_eq!(grid.get_pixel(162, 162).0, [255, 0, 0]);
    assert_eq!(grid.get_pixel(810, 162).0, [128, 0, 128]);
    assert_eq!(grid.get_pixel(1134, 162).0, [0, 0, 255]);
    let single = run(
        t,
        &["film", "sheet", "film.json", "one.png", "--count", "1"],
    );
    assert_eq!(single["samples"], json!([0]));
    for (at, rgb) in [("4", [128, 0, 128]), ("6", [0, 0, 255]), ("2", [255, 0, 0])] {
        let dest = format!("out{at}.png");
        run(t, &["film", "still", "film.json", &dest, "--at", at]);
        let im = image::open(t.join(dest)).unwrap().into_rgb8();
        assert!(im.pixels().all(|p| p.0 == rgb));
    }
    for (pointer, value) in [
        ("/clips/1/track", json!(0)),
        ("/clips/1/at", json!(4294967295u32)),
        ("/media/a", json!("../red.png")),
        ("/rate", json!("0")),
        ("/clips/1/transform/opacity/1/at", json!(0)),
        ("/clips/1/transform", json!({"blur":[]})),
    ] {
        let mut bad = timeline.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        save(&bad);
        assert!(
            !invoke(t, &["film", "check", "film.json"]).status.success(),
            "{pointer}"
        );
    }
    let mut advanced = timeline;
    advanced["clips"][0]["effects"] = json!([{"type":"lut"}]);
    save(&advanced);
    assert!(!play("0", "8").status.success());
    assert!(!invoke(t, &["film", "check", "film.json"]).status.success());
}

#[test]
fn renamed_recovery_is_unique_verified_and_transactional() {
    let t = fixture(2);
    let base = t.path();
    let shoot = base.join("shoot");
    run(base, &["cull", "shoot", "--no-export"]);
    run(base, &["verify", "shoot"]);
    let db = Connection::open(shoot.join(".kehpt.db")).unwrap();
    db.execute_batch("UPDATE selections SET human_override=1,star=5,selected=1 WHERE image_id=1")
        .unwrap();
    let name = || {
        db.query_row("SELECT filename FROM images WHERE id=1", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap()
    };
    fs::create_dir(shoot.join("edits")).unwrap();
    let new = shoot.join("edits/renamed.jpg");
    fs::rename(shoot.join("frame-1.jpg"), &new).unwrap();
    let args = ["relink-renamed", "shoot"];
    let other = shoot.join("another.jpg");
    fs::copy(&new, &other).unwrap();
    assert!(!invoke(base, &args).status.success());
    fs::rename(other, base.join("duplicate.jpg")).unwrap();
    let checked = run(base, &["relink-renamed", "shoot", "--dry-run"]);
    assert_eq!(checked["files"], 1);
    assert!(checked["backup"].is_null());
    assert_eq!(name(), "frame-1.jpg");
    fs::rename(shoot.join("frame-2.jpg"), base.join("missing.jpg")).unwrap();
    assert!(!invoke(base, &args).status.success());
    assert_eq!(name(), "frame-1.jpg");
    fs::rename(base.join("missing.jpg"), shoot.join("frame-2.jpg")).unwrap();
    let token = checked["planToken"].as_str().unwrap();
    let approved = ["relink-renamed", "shoot", "--expect", token];
    let moved = shoot.join("edits/second-name.jpg");
    fs::rename(&new, &moved).unwrap();
    assert!(!invoke(base, &approved).status.success());
    assert_eq!(name(), "frame-1.jpg");
    fs::rename(moved, &new).unwrap();
    let repaired = run(base, &approved);
    assert!(Path::new(repaired["backup"].as_str().unwrap()).is_file());
    assert_eq!(name(), "renamed.jpg");
    assert_eq!(
        db.query_row("SELECT star FROM selections WHERE image_id=1", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        5
    );
    assert_eq!(
        fs::read(new).unwrap(),
        fs::read(base.join("duplicate.jpg")).unwrap()
    );
    run(base, &["verify", "shoot"]);
}

#[test]
fn exact_copy_scores_keep_distinct_previews_groups_and_overrides() {
    let tmp = fixture(1);
    let d = tmp.path();
    let folder = d.join("shoot");
    let first = folder.join("0001.jpg");
    fs::rename(folder.join("frame-1.jpg"), &first).unwrap();
    for name in ["0002.jpg", "0030.jpg", "0031.jpg"] {
        fs::copy(&first, folder.join(name)).unwrap();
    }
    let args = ["cull", "shoot", "--protect-variations", "--no-export"];
    let mut forced = args.to_vec();
    forced.extend(["--force", "--score-workers", "1"]);
    assert_eq!(run(d, &args)["shared_scores"], 3);
    let db = Connection::open(folder.join(".kehpt.db")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT COUNT(DISTINCT preview_path) FROM images"), 4);
    assert_eq!(count("SELECT COUNT(DISTINCT group_id) FROM groups"), 2);
    db.execute_batch("UPDATE selections SET selected=(image_id=1), star=CASE image_id WHEN 1 THEN 5 ELSE 0 END, human_override=1 WHERE image_id IN (1,2);").unwrap();
    assert_eq!(run(d, &args)["shared_scores"], 0);
    assert_eq!(run(d, &forced)["shared_scores"], 3);
    assert_eq!(
        run(d, &["cull", "shoot", "--stages", "select", "--no-export"])["shared_scores"],
        0
    );
    assert_eq!(count("SELECT COUNT(*) FROM selections WHERE image_id=1 AND selected=1 AND star=5 AND human_override=1"),1);
    assert_eq!(count("SELECT COUNT(*) FROM selections WHERE image_id=2 AND selected=0 AND star=0 AND human_override=1"),1);

    let preview: String = db
        .query_row("SELECT preview_path FROM images WHERE id=1", [], |r| {
            r.get(0)
        })
        .unwrap();
    image::RgbImage::from_pixel(96, 72, image::Rgb([245; 3]))
        .save(&preview)
        .unwrap();
    assert_eq!(run(d, &forced)["shared_scores"], 2);
    assert_eq!(
        count("SELECT COUNT(DISTINCT mean_luminance) FROM scores"),
        2
    );
    // A bad preview must still abort before committing any new results.
    fs::write(&preview, b"truncated").unwrap();
    assert!(!invoke(d, &forced).status.success());
    assert_eq!(
        count("SELECT COUNT(DISTINCT mean_luminance) FROM scores"),
        2
    );
    assert_eq!(
        count("SELECT COUNT(*) FROM selections WHERE human_override=1"),
        2
    );
}

#[test]
#[ignore = "requires Bloodshot, FFmpeg with reset_sar, libx264 and FFprobe"]
fn linked_mixed_rate_camera_clips_keep_cuts_across_a_partial_export() {
    let temp = tempdir().unwrap();
    let t = temp.path();
    let tool = |program: &str, args: &[&str]| {
        let out = Command::new(program)
            .current_dir(t)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    for (name, color, frames) in [
        ("a.mp4", "red", 24),
        ("b.mp4", "blue", 30),
        ("c.mp4", "green", 60),
    ] {
        tool(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={color}:r={frames}000/1001:s=128x72"),
                "-frames:v",
                &frames.to_string(),
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                name,
            ],
        );
    }
    let engine = env!("CARGO_BIN_EXE_kehpt");
    let made: Value = serde_json::from_slice(&tool(
        engine,
        &[
            "film", "assemble", "mix.json", "a.mp4", "b.mp4", "c.mp4", "--size", "128x72", "--fps",
            "29.97",
        ],
    ))
    .unwrap();
    assert_eq!(made["frames"], 90);
    assert_eq!(made["rate"], "30000/1001");
    tool(
        engine,
        &[
            "film",
            "render",
            "mix.json",
            "range.mp4",
            "--bloodshot",
            "--from",
            "25",
            "--to",
            "65",
        ],
    );
    let info: Value = serde_json::from_slice(&tool(
        "ffprobe",
        &[
            "-v",
            "error",
            "-of",
            "json",
            "-show_entries",
            "stream=avg_frame_rate,nb_frames",
            "range.mp4",
        ],
    ))
    .unwrap();
    assert_eq!(info["streams"][0]["avg_frame_rate"], "30000/1001");
    assert_eq!(info["streams"][0]["nb_frames"], "40");
    let pixels = tool(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-i",
            "range.mp4",
            "-vf",
            "scale=1:1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    assert_eq!(pixels.len(), 40 * 3);
    for (i, pixel) in pixels.as_chunks::<3>().0.iter().enumerate() {
        let channel = if i < 5 {
            0
        } else if i < 35 {
            2
        } else {
            1
        };
        assert!(
            pixel[channel] > 100 && pixel[(channel + 1) % 3] < 20 && pixel[(channel + 2) % 3] < 20,
            "Frame {i}: {pixel:?}"
        );
    }
}
