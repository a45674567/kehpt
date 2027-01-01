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

fn restore(t: &Path, token: &str) -> Output {
    invoke(t, &[BOTH, &["--restore-edit", token]].concat())
}

#[test]
fn restore_one_missing_sidecar_leaves_other_issues_and_originals_alone() {
    let tmp = trial();
    let t = tmp.path();
    let shared = "Roll%/new-A.xmp";
    let hidden = "Roll%/.greycard/new-A.NEF.gcd.other";
    let edit = t.join("moved").join(shared);
    let grey = t.join("moved").join(hidden);
    for path in [&edit, &grey] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(grey.parent().unwrap()).unwrap();
    let before = fs::read(t.join("summary.json")).unwrap();
    let original = fs::read(t.join("moved/Roll%/new-A.JPG")).unwrap();
    let first = review(t);
    let token = issue(&first, shared)["restore_token"].as_str().unwrap();
    assert!(!edit.exists() && !grey.exists());
    assert!(
        !invoke(t, &[BOTH, &["--review", "--restore-edit", token]].concat())
            .status
            .success()
    );
    assert!(!restore(t, "invalid").status.success());
    let done = run(t, &[BOTH, &["--restore-edit", token]].concat());
    assert_eq!(done["restored_edit"], shared);
    assert_eq!(done["failed"], 1);
    assert_eq!(done["library_verified"], 6);
    assert_eq!(done["verified"], 13);
    assert_eq!(
        fs::read(&edit).unwrap(),
        fs::read(t.join("backup/A.xmp")).unwrap()
    );
    assert!(!grey.exists());
    assert!(!restore(t, token).status.success());
    let second = issue(&done, hidden)["restore_token"].as_str().unwrap();
    let restored = run(t, &[BOTH, &["--restore-edit", second]].concat());
    assert_eq!(restored["failed"], 0);
    assert_eq!(restored["restored_edit"], hidden);
    assert_eq!(
        fs::read(grey).unwrap(),
        fs::read(t.join("backup/.greycard/A.NEF.gcd.other")).unwrap()
    );
    assert_eq!(fs::read(t.join("moved/Roll%/new-A.JPG")).unwrap(), original);
    assert_eq!(fs::read(t.join("summary.json")).unwrap(), before);
    assert_eq!(run(t, BOTH)["verified"], 14);
}

#[test]
fn a_missing_edit_requires_the_same_recorded_files_and_folders() {
    let tmp = trial();
    let t = tmp.path();
    let name = "Roll%/new-A.JPG.XMP";
    let target = t.join("moved").join(name);
    fs::remove_file(&target).unwrap();
    let check = review(t);
    let token = issue(&check, name)["restore_token"].as_str().unwrap();
    let just_library = run(
        t,
        &[
            "verify-import",
            "summary.json",
            "--library",
            "moved",
            "--review",
        ],
    );
    assert!(issue(&just_library, name)["restore_token"].is_null());
    for path in ["moved/Roll%/new-A.JPG", "backup/A.JPG.XMP"] {
        let file = t.join(path);
        let original = fs::read(&file).unwrap();
        fs::write(&file, vec![0; original.len()]).unwrap();
        assert!(!restore(t, token).status.success());
        assert!(issue(&review(t), name)["restore_token"].is_null());
        assert!(!target.exists());
        fs::write(file, original).unwrap();
    }
    fs::rename(t.join("backup"), t.join("other")).unwrap();
    assert!(!invoke(
        t,
        &[
            "verify-import",
            "summary.json",
            "--library",
            "moved",
            "--backup",
            "other",
            "--restore-edit",
            token
        ]
    )
    .status
    .success());
    fs::rename(t.join("other"), t.join("backup")).unwrap();
    let summary = t.join("summary.json");
    let data = fs::read(&summary).unwrap();
    fs::write(&summary, [data.as_slice(), b" "].concat()).unwrap();
    assert!(!restore(t, token).status.success());
    assert!(!target.exists());
    fs::write(summary, data).unwrap();
    fs::write(&target, "newer edit").unwrap();
    assert!(!restore(t, token).status.success());
    assert_eq!(fs::read(&target).unwrap(), b"newer edit");
    assert!(issue(&review(t), name)["restore_token"].is_null());
}

#[test]
fn restore_never_attaches_an_edit_to_a_new_neighbour_or_replaces_a_case_variant() {
    let tmp = trial();
    let t = tmp.path();
    let target = t.join("moved/Roll%/new-A.xmp");
    fs::remove_file(&target).unwrap();
    let check = review(t);
    let token = issue(&check, "Roll%/new-A.xmp")["restore_token"]
        .as_str()
        .unwrap();
    let extra = target.with_extension("CR2");
    fs::write(&extra, "another photo").unwrap();
    assert!(!restore(t, token).status.success());
    assert!(!target.exists());
    fs::remove_file(extra).unwrap();
    let variant = target.with_extension("XMP");
    fs::write(&variant, "protect").unwrap();
    assert!(!restore(t, token).status.success());
    assert_eq!(fs::read(variant).unwrap(), b"protect");
}

#[cfg(unix)]
#[test]
fn restore_refuses_replaced_hidden_directories_on_either_drive() {
    use std::os::unix::fs::symlink;
    let tmp = trial();
    let t = tmp.path();
    let name = "Roll%/.greycard/new-A.NEF.gcd.other";
    let edit = t.join("moved").join(name);
    fs::remove_file(&edit).unwrap();
    let check = review(t);
    let token = issue(&check, name)["restore_token"].as_str().unwrap();
    for folder in ["moved/Roll%/.greycard", "backup/.greycard"] {
        let path = t.join(folder);
        let outside = t.join("outside");
        fs::rename(&path, &outside).unwrap();
        symlink(&outside, &path).unwrap();
        assert!(!restore(t, token).status.success());
        assert!(!edit.exists());
        fs::remove_file(&path).unwrap();
        fs::rename(outside, path).unwrap();
    }
}
