//! A capture must keep one identity across naming, backup, retry and Cull.
use super::*;

fn card() -> TempDir {
    let tmp = fixture(0);
    let root = tmp.path();
    fs::create_dir(root.join("shoot/DCIM")).unwrap();
    for name in [
        "A.NEF",
        "A.JPG",
        "A.xmp",
        "A.NEF.xmp",
        "A.JPG.XMP",
        "B.DNG",
        "B.jpeg",
    ] {
        let file = root.join("shoot/DCIM").join(name);
        fs::write(&file, name).unwrap();
        // A JPEG would sort first into a different year if planned separately.
        let seconds = match name {
            "A.JPG" => 1_600_000_000,
            "A.NEF" => 1_700_000_000,
            _ => 1_700_010_000,
        };
        fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
    }
    fs::write(
        root.join("selection"),
        "DCIM/A.JPG\nDCIM/B.jpeg\nDCIM/A.NEF\nDCIM/B.DNG",
    )
    .unwrap();
    tmp
}

const ARGS: &[&str] = &[
    "import",
    "shoot",
    "library",
    "--backup",
    "backup",
    "--folder-format",
    "%Y",
    "--select",
    "selection",
    "--rename",
    "Roll-{seq}",
    "--pair-raw-jpeg",
    "--yes",
];

#[test]
fn paired_import_reuses_one_suffix_per_destination_and_one_shared_edit() {
    let tmp = card();
    let t = tmp.path();
    let library = t.join("library/2023");
    let backup = t.join("backup/DCIM");
    fs::create_dir_all(&library).unwrap();
    fs::create_dir_all(&backup).unwrap();
    fs::write(library.join("Roll-0001.JPG.XMP"), "keep edit").unwrap();
    fs::write(backup.join("A.JPG"), "keep photo").unwrap();
    let checked = run(t, &[ARGS, &["--dry-run"]].concat());
    assert_eq!(checked["renamed"].as_array().unwrap().len(), 4);
    assert_eq!(
        Path::new(checked["renamed"][0]["to"].as_str().unwrap()),
        Path::new("2023/Roll-0001_1.NEF")
    );
    assert_eq!(
        Path::new(checked["renamed"][1]["to"].as_str().unwrap()),
        Path::new("2023/Roll-0001_1.JPG")
    );
    for (key, n) in [
        ("captures", 2),
        ("raw_jpeg_pairs", 2),
        ("files", 4),
        ("new", 4),
        ("sidecars", 3),
    ] {
        assert_eq!(checked[key], n);
    }
    assert_eq!(fs::read_dir(&library).unwrap().count(), 1);
    let result = run(
        t,
        &[
            ARGS,
            &["--expect-plan", checked["plan_id"].as_str().unwrap()],
        ]
        .concat(),
    );
    assert_eq!(result["copied"], 14);
    assert_eq!(result["completed"], true);
    for (source, name, backup_name) in [("A", "Roll-0001_1", "A_1"), ("B", "Roll-0002", "B")] {
        let suffixes: &[&str] = if source == "A" {
            &["NEF", "JPG", "xmp", "NEF.xmp", "JPG.XMP"]
        } else {
            &["DNG", "jpeg"]
        };
        for ext in suffixes {
            let bytes = fs::read(t.join(format!("shoot/DCIM/{source}.{ext}"))).unwrap();
            assert_eq!(
                fs::read(library.join(format!("{name}.{ext}"))).unwrap(),
                bytes
            );
            assert_eq!(
                fs::read(backup.join(format!("{backup_name}.{ext}"))).unwrap(),
                bytes
            );
        }
    }
    assert_eq!(fs::read(backup.join("A.JPG")).unwrap(), b"keep photo");
    assert_eq!(
        fs::read(library.join("Roll-0001.JPG.XMP")).unwrap(),
        b"keep edit"
    );
    let cull = run(t, &["cull", "library/2023", "--pair-raw-jpeg", "--dry-run"]);
    assert_eq!(cull["raw_jpeg_pairs"], 2);
    let again = run(t, ARGS);
    assert_eq!(again["copied"], 0);
    assert_eq!(again["matching_sidecars"], 3);
    assert_eq!(again["completed"], true);
    fs::rename(t.join("shoot"), t.join("offline")).unwrap();
    let verify = run(
        t,
        &[
            "verify-import",
            result["manifest"].as_str().unwrap(),
            "--library",
            "library",
            "--backup",
            "backup",
        ],
    );
    assert_eq!(verify["library_verified"], 7);
    assert_eq!(verify["backup_verified"], 7);
}

#[test]
fn paired_import_resume_rejects_conflicts_and_reuses_frozen_names() {
    let tmp = card();
    let t = tmp.path();
    let result = run(t, ARGS);
    let frozen = result["selection_manifest"].as_str().unwrap();
    let resume = [
        "import", "shoot", "library", "--backup", "backup", "--resume", frozen, "--yes",
    ];
    let folder = t.join("library/2023");
    let missing = folder.join("Roll-0001.JPG");
    fs::remove_file(&missing).unwrap();
    fs::write(folder.join("Roll-0001.CR3"), "another photo").unwrap();
    assert!(!invoke(t, &resume).status.success());
    assert!(!missing.exists());
    fs::remove_file(folder.join("Roll-0001.CR3")).unwrap();
    let restored = run(t, &resume);
    assert_eq!(restored["raw_jpeg_pairs"], 2);
    assert_eq!(restored["copied"], 1);
    assert_eq!(restored["matching_sidecars"], 3);
    assert_eq!(fs::read(&missing).unwrap(), b"A.JPG");
    // A fresh run can complete a half-copied capture at its existing stem.
    fs::remove_file(&missing).unwrap();
    let again = run(t, ARGS);
    assert_eq!(again["copied"], 1);
    assert_eq!(fs::read(&missing).unwrap(), b"A.JPG");
    fs::remove_file(&missing).unwrap();
    fs::write(folder.join("Roll-0001.xmp"), "newer shared edits").unwrap();
    assert!(!invoke(t, ARGS).status.success());
    assert!(!missing.exists());
    assert_eq!(
        fs::read(folder.join("Roll-0001.xmp")).unwrap(),
        b"newer shared edits"
    );
}

#[test]
fn paired_import_does_not_expand_selection_or_guess_among_ambiguous_files() {
    let tmp = card();
    let t = tmp.path();
    let list = t.join("selection");
    let dry = [ARGS, &["--dry-run"]].concat();
    let plan = run(t, &dry);
    let id = plan["plan_id"].as_str().unwrap();
    fs::write(t.join("shoot/DCIM/A.JPG.XMP"), "changed").unwrap();
    assert!(!invoke(t, &[ARGS, &["--expect-plan", id]].concat())
        .status
        .success());
    fs::write(t.join("shoot/DCIM/A.DNG"), "another raw").unwrap();
    assert!(!invoke(t, ARGS).status.success());
    assert!(!t.join("library").exists() && !t.join("backup").exists());
    fs::write(list, "DCIM/A.JPG").unwrap();
    let result = run(t, ARGS);
    assert_eq!(result["captures"], 1);
    assert_eq!(result["raw_jpeg_pairs"], 0);
    assert_eq!(result["sidecars"], 2);
    assert!(t.join("library/2020/Roll-0001.JPG").exists());
    assert!(!t.join("backup/DCIM/A.NEF").exists());
}

#[test]
fn paired_import_does_not_create_a_false_pair_across_folders() {
    let tmp = card();
    let t = tmp.path();
    fs::write(t.join("shoot/A.JPG"), "unrelated JPEG").unwrap();
    fs::write(t.join("selection"), "DCIM/A.NEF\nA.JPG").unwrap();
    let result = run(
        t,
        &[
            "import",
            "shoot",
            "library",
            "--select",
            "selection",
            "--rename",
            "one",
            "--folder-format",
            "fixed%%",
            "--pair-raw-jpeg",
            "--no-xmp",
            "--yes",
        ],
    );
    assert_eq!(result["raw_jpeg_pairs"], 0);
    assert_eq!(result["captures"], 2);
    let dry = run(t, &["cull", "library", "--pair-raw-jpeg", "--dry-run"]);
    assert_eq!(dry["raw_jpeg_pairs"], 0);
    assert_eq!(dry["files"], 2);
}
