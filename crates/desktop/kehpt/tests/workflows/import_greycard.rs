//! A Greycard document is an opaque companion of one specific original.
use super::*;

const IMPORT: &[&str] = &[
    "import",
    "shoot",
    "library",
    "--backup",
    "second",
    "--folder-format",
    "Roll%%",
    "--rename",
    "Day-{seq}",
    "--yes",
    "--greycard",
];

fn card() -> TempDir {
    let tmp = fixture(0);
    let src = tmp.path().join("shoot/DCIM");
    fs::create_dir_all(src.join(".greycard")).unwrap();
    for name in [
        "A.NEF",
        "A.JPG",
        "A.xmp",
        "A.NEF.XMP",
        "A.NEF.gcd",
        "A.NEF.gcd.other",
        ".greycard/A.NEF.gcd",
        ".greycard/A.NEF.gcd.other",
        ".greycard/A.JPG.gcd",
        "A.gcd",
        "A.NEF.gcd.bak",
        ".greycard/unrelated.gcd",
        ".greycard/other.JPG",
    ] {
        fs::write(src.join(name), [name.as_bytes(), &[0, 255, 128]].concat()).unwrap();
    }
    fs::write(tmp.path().join("selection"), "DCIM/A.JPG\nDCIM/A.NEF").unwrap();
    tmp
}

#[test]
fn both_locations_follow_each_original_and_backups_keep_the_card_layout() {
    let tmp = card();
    let t = tmp.path();
    let args = [IMPORT, &["--pair-raw-jpeg", "--select", "selection"]].concat();
    let folder = t.join("library/Roll%");
    fs::create_dir_all(folder.join(".greycard")).unwrap();
    let collision = folder.join(".greycard/Day-0001.JPG.gcd.other");
    fs::write(&collision, "existing").unwrap();
    let preview = run(t, &[&args[..], &["--dry-run"]].concat());
    assert_eq!(preview["greycard_files"], 5);
    assert_eq!(preview["greycard_other"], 2);
    assert_eq!(preview["sidecars"], 7);
    assert!(!t.join("second").exists());
    let check = [
        &args[..],
        &["--expect-plan", preview["plan_id"].as_str().unwrap()],
    ]
    .concat();
    let changed = t.join("shoot/DCIM/.greycard/A.NEF.gcd.other");
    let bytes = fs::read(&changed).unwrap();
    fs::write(&changed, "new").unwrap();
    assert!(!invoke(t, &check).status.success());
    assert!(!t.join("second").exists());
    fs::write(changed, bytes).unwrap();
    let done = run(t, &check);
    assert_eq!(done["completed"], true);
    assert_eq!(done["copied"], 18);
    for file in [
        "A.NEF",
        "A.JPG",
        "A.xmp",
        "A.NEF.XMP",
        "A.NEF.gcd",
        "A.NEF.gcd.other",
        ".greycard/A.NEF.gcd",
        ".greycard/A.NEF.gcd.other",
        ".greycard/A.JPG.gcd",
    ] {
        let source = fs::read(t.join("shoot/DCIM").join(file)).unwrap();
        assert_eq!(
            fs::read(folder.join(file.replace("A.", "Day-0001_1."))).unwrap(),
            source
        );
        assert_eq!(fs::read(t.join("second/DCIM").join(file)).unwrap(), source);
    }
    assert!(!t.join("second/DCIM/A.gcd").exists());
    assert_eq!(fs::read(collision).unwrap(), b"existing");
    let retry = run(t, &args);
    assert_eq!(retry["copied"], 0);
    assert_eq!(retry["matching_sidecars"], 7);
    // The macOS temporary directory can be reached through /var or
    // /private/var. Resolve both before moving either destination.
    let summary = fs::canonicalize(done["manifest"].as_str().unwrap()).unwrap();
    let manifest = summary
        .strip_prefix(fs::canonicalize(t.join("library")).unwrap())
        .unwrap();
    fs::rename(t.join("shoot"), t.join("offline")).unwrap();
    fs::rename(t.join("library"), t.join("moved")).unwrap();
    fs::rename(t.join("second"), t.join("other")).unwrap();
    let path = t.join("moved").join(manifest);
    let verify = [
        "verify-import",
        path.to_str().unwrap(),
        "--library",
        "moved",
        "--backup",
        "other",
    ];
    assert_eq!(run(t, &verify)["verified"], 18);
    fs::write(t.join("other/DCIM/.greycard/A.JPG.gcd"), "damaged").unwrap();
    assert!(!invoke(t, &verify).status.success());
}

#[test]
fn resume_keeps_hidden_files_and_stops_if_an_orphan_would_attach() {
    let tmp = card();
    let t = tmp.path();
    let done = run(
        t,
        &[
            IMPORT,
            &["--pair-raw-jpeg", "--select", "selection", "--no-xmp"],
        ]
        .concat(),
    );
    assert_eq!(done["sidecars"], 5);
    assert_eq!(done["copied"], 14);
    let folder = t.join("library/Roll%");
    let image = folder.join("Day-0001.JPG");
    let edit = folder.join(".greycard/Day-0001.JPG.gcd");
    let extra = folder.join("Day-0001.JPG.gcd.other");
    fs::remove_file(&image).unwrap();
    fs::remove_file(&edit).unwrap();
    fs::write(&extra, "unrelated").unwrap();
    let resume = [
        "import",
        "shoot",
        "library",
        "--backup",
        "second",
        "--resume",
        done["selection_manifest"].as_str().unwrap(),
        "--yes",
    ];
    assert!(!invoke(t, &resume).status.success());
    assert!(!image.exists() && !edit.exists());
    fs::remove_file(extra).unwrap();
    let restored = run(t, &resume);
    assert_eq!(restored["copied"], 2);
    assert_eq!(restored["greycard_files"], 5);
    assert_eq!(
        fs::read(&edit).unwrap(),
        fs::read(t.join("shoot/DCIM/.greycard/A.JPG.gcd")).unwrap()
    );
    fs::write(&edit, "newer edit").unwrap();
    let duplicate = run(t, &resume);
    assert_eq!(duplicate["greycard_omitted"], 1);
    assert_eq!(duplicate["completed"], false);
    assert_eq!(fs::read(edit).unwrap(), b"newer edit");
}

#[test]
fn greycard_is_explicit_and_never_expands_the_selection() {
    let tmp = card();
    let t = tmp.path();
    let dry = run(
        t,
        &["import", "shoot", "library", "--dry-run", "--pair-raw-jpeg"],
    );
    assert_eq!(dry["sidecars"], 2);
    assert!(dry.get("greycard_files").is_none());
    let skip = run(t, &[IMPORT, &["--skip-paired-jpegs", "--dry-run"]].concat());
    assert_eq!(skip["greycard_files"], 4);
    assert_eq!(skip["excluded"]["companions"].as_array().unwrap().len(), 1);
    fs::write(t.join("selection"), "DCIM/A.JPG").unwrap();
    let single = run(
        t,
        &[IMPORT, &["--skip-paired-jpegs", "--select", "selection"]].concat(),
    );
    assert_eq!(single["greycard_files"], 1);
    assert!(!t.join("second/DCIM/A.NEF.gcd").exists());
    let edit = t.join("library/Roll%/.greycard/Day-0001.JPG.gcd");
    fs::write(&edit, "newer").unwrap();
    let again = run(t, IMPORT);
    assert_eq!(again["greycard_omitted"], 1);
    assert_eq!(again["needs_review"], true);
    assert_eq!(again["completed"], false);
    assert_eq!(fs::read(edit).unwrap(), b"newer");
}

#[cfg(unix)]
#[test]
fn hidden_folder_links_are_rejected_on_both_sides() {
    use std::os::unix::fs::symlink;
    let tmp = card();
    let t = tmp.path();
    let src = t.join("shoot/DCIM/.greycard");
    let outside = t.join("elsewhere");
    fs::rename(&src, &outside).unwrap();
    symlink(&outside, &src).unwrap();
    assert!(!invoke(t, IMPORT).status.success());
    assert!(!t.join("library").exists());
    fs::remove_file(&src).unwrap();
    fs::rename(&outside, src).unwrap();
    let folder = t.join("library/Roll%");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir(&outside).unwrap();
    symlink(&outside, folder.join(".greycard")).unwrap();
    assert!(!invoke(t, IMPORT).status.success());
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
    assert!(!t.join("second").exists());
}

#[test]
fn saved_paths_cannot_redirect_an_edit_to_another_original() {
    use sha2::{Digest, Sha256};

    let tmp = card();
    let t = tmp.path();
    let done = run(
        t,
        &[IMPORT, &["--pair-raw-jpeg", "--select", "selection"]].concat(),
    );
    let selection = Path::new(done["selection_manifest"].as_str().unwrap());
    let redirect = |path: &Path| {
        let original = fs::read_to_string(path).unwrap();
        let changed = original.replace("Day-0001.JPG.gcd", "Day-9999.JPG.gcd");
        assert_ne!(original, changed);
        changed
    };
    // Even with a valid selection filename, the saved edit must match its owner.
    let changed = redirect(selection);
    let name = format!("selection-{:x}.json", Sha256::digest(changed.as_bytes()));
    fs::write(t.join(&name), changed).unwrap();
    let resume = [
        "import", "shoot", "library", "--backup", "second", "--resume", &name, "--yes",
    ];
    let output = invoke(t, &resume);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("belongs to another photo"));
    let folder = t.join("library/Roll%/.greycard");
    let wrong = folder.join("Day-9999.JPG.gcd");
    assert!(!wrong.exists());

    // The checksum alone would pass after moving the edit to the wrong name.
    fs::rename(folder.join("Day-0001.JPG.gcd"), wrong).unwrap();
    let manifest = Path::new(done["manifest"].as_str().unwrap());
    fs::write(t.join("wrong.json"), redirect(manifest)).unwrap();
    let check = invoke(t, &["verify-import", "wrong.json", "--library", "library"]);
    assert!(!check.status.success());
    assert!(String::from_utf8_lossy(&check.stderr).contains("Missing original for Greycard edit"));
}
