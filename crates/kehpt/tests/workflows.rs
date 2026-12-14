//! Black-box checks on the packaged interface. No interpreter, models or network.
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
    Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(t)
        .args(args)
        .env("HOME", t)
        .env("USERPROFILE", t)
        .env("KEHPT_CATALOG", t.join("store"))
        .env("KEHPT_CONFIG", t.join("config.json"))
        .env("PATH", "")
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
    assert_eq!(run(t, &args)["rendered"], 1);
    assert!(image::open(t.join("final/photo-000001.jpg")).is_ok());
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
    fs::write(primary.with_extension("XMP"), "later edits").unwrap();
    assert_eq!(run(t, &args)["copied"], 0);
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
