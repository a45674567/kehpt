use super::*;

fn trial() -> TempDir {
    let tmp = fixture(0);
    let t = tmp.path();
    let src = t.join("shoot");
    fs::create_dir(src.join(".greycard")).unwrap();
    for name in [
        "A.NEF",
        "A.JPG",
        "A.xmp",
        "A.JPG.XMP",
        ".greycard/A.NEF.gcd.other",
    ] {
        fs::write(src.join(name), name).unwrap();
    }
    fs::write(src.join("B.JPG"), "other photo").unwrap();
    fs::write(src.join("B.JPG.XMP"), "A.JPG.XMP").unwrap();
    let done = run(
        t,
        &[
            "import",
            "shoot",
            "library",
            "--backup",
            "second",
            "--pair-raw-jpeg",
            "--greycard",
            "--folder-format",
            "Roll%%",
            "--rename",
            "new-{name}",
            "--yes",
        ],
    );
    fs::copy(done["manifest"].as_str().unwrap(), t.join("summary.json")).unwrap();
    for (old, new) in [
        ("shoot", "offline"),
        ("library", "moved"),
        ("second", "backup"),
    ] {
        fs::rename(t.join(old), t.join(new)).unwrap();
    }
    tmp
}
const BOTH: &[&str] = &[
    "verify-import",
    "summary.json",
    "--library",
    "moved",
    "--backup",
    "backup",
];
fn review(t: &Path) -> Value {
    run(t, &[BOTH, &["--review"]].concat())
}
fn issue<'a>(items: &'a Value, name: &str) -> &'a Value {
    items["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["path"] == name)
        .unwrap()
}

#[test]
fn shared_and_per_file_edits_point_to_exact_owners_and_verified_copies() {
    let tmp = trial();
    let t = tmp.path();
    let clean = review(t);
    assert_eq!(clean["failed"], 0);
    assert_eq!(clean["verified"], 14);
    let files = t.join("moved/Roll%");
    fs::remove_file(files.join("new-A.xmp")).unwrap();
    fs::remove_file(files.join(".greycard/new-A.NEF.gcd.other")).unwrap();
    fs::write(files.join("new-A.JPG.XMP"), "otherfile").unwrap();
    fs::write(t.join("backup/A.JPG.XMP"), "replaced").unwrap();
    let check = review(t);
    assert_eq!(check["failed"], 4);
    assert_eq!(check["verified"], 10);
    let shared = issue(&check, "Roll%/new-A.xmp");
    assert_eq!(shared["status"], "missing");
    assert_eq!(
        shared["photos"],
        json!([{"path":"Roll%/new-A.JPG","status":"verified"},{"path":"Roll%/new-A.NEF","status":"verified"}])
    );
    assert_eq!(
        shared["copies"],
        json!([{"path":"A.xmp","status":"verified"}])
    );
    let jpeg = issue(&check, "Roll%/new-A.JPG.XMP");
    assert_eq!(jpeg["photos"].as_array().unwrap().len(), 1);
    assert_eq!(jpeg["photos"][0]["path"], "Roll%/new-A.JPG");
    assert_eq!(jpeg["status"], "changed");
    // B has the same original XMP bytes. It is not A's backup.
    assert_eq!(
        jpeg["copies"],
        json!([{"path":"A.JPG.XMP","status":"changed"}])
    );
    let grey = issue(&check, "Roll%/.greycard/new-A.NEF.gcd.other");
    assert_eq!(grey["kind"], "greycard");
    assert_eq!(grey["photos"][0]["path"], "Roll%/new-A.NEF");
    assert_eq!(grey["copies"][0]["path"], ".greycard/A.NEF.gcd.other");
    assert!(!invoke(t, BOTH).status.success());
    assert!(!files.join("new-A.xmp").exists());
    assert_eq!(fs::read(files.join("new-A.JPG.XMP")).unwrap(), b"otherfile");
}

#[test]
fn only_checked_destinations_are_reported_and_invalid_logs_are_rejected() {
    let tmp = trial();
    let t = tmp.path();
    let args = [
        "verify-import",
        "summary.json",
        "--review",
        "--library",
        "moved",
    ];
    fs::remove_file(t.join("moved/Roll%/new-A.JPG")).unwrap();
    fs::remove_file(t.join("moved/Roll%/new-A.xmp")).unwrap();
    let single = run(t, &args);
    assert_eq!(single["has_backup"], true);
    assert_eq!(single["failed"], 2);
    let issue = issue(&single, "Roll%/new-A.xmp");
    assert_eq!(issue["copies"], json!([]));
    assert_eq!(issue["photos"][0]["status"], "missing");
    let file = t.join("summary.json");
    let mut saved: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    saved["entries"][0]["dest"] = json!(t.join("library/../offline/A.NEF"));
    fs::write(file, saved.to_string()).unwrap();
    assert!(!invoke(t, &args).status.success());
}

#[cfg(unix)]
#[test]
fn a_link_is_never_a_verified_recovery_copy() {
    let tmp = trial();
    let t = tmp.path();
    fs::remove_file(t.join("moved/Roll%/new-A.xmp")).unwrap();
    let backup = t.join("backup/A.xmp");
    fs::remove_file(&backup).unwrap();
    std::os::unix::fs::symlink(t.join("offline/A.xmp"), backup).unwrap();
    let report = review(t);
    assert_eq!(
        issue(&report, "Roll%/new-A.xmp")["copies"][0]["status"],
        "unreadable"
    );
}

#[test]
fn one_backup_xmp_can_cover_separately_renamed_frames() {
    let tmp = fixture(0);
    let t = tmp.path();
    for name in ["A.JPG", "A.NEF", "A.xmp"] {
        fs::write(t.join("shoot").join(name), name).unwrap();
    }
    let done = run(
        t,
        &[
            "import",
            "shoot",
            "moved",
            "--backup",
            "backup",
            "--folder-format",
            "Roll%%",
            "--rename",
            "image-{seq}",
            "--yes",
        ],
    );
    fs::copy(done["manifest"].as_str().unwrap(), t.join("summary.json")).unwrap();
    fs::remove_file(t.join("backup/A.xmp")).unwrap();
    let check = review(t);
    assert_eq!(check["failed"], 1);
    let shared = issue(&check, "A.xmp");
    assert_eq!(shared["copies"].as_array().unwrap().len(), 2);
    assert_eq!(shared["photos"].as_array().unwrap().len(), 2);
    assert_eq!(shared["copies"][1]["status"], "verified");
}
