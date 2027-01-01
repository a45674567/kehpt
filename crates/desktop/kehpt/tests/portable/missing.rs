use super::*;

fn migrate(d: &Path) -> std::path::PathBuf {
    seed(d);
    let report = invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "New",
            "--root",
            "10=photos",
            "--no-installed",
            "--write",
        ],
        None,
        true,
    );
    assert_eq!(report["missingRootIds"], json!([10]));
    let project: Value =
        serde_json::from_slice(&fs::read(d.join("New/.kehpt/project.json")).unwrap()).unwrap();
    d.join("New/.kehpt/migration")
        .join(project["signature"].as_str().unwrap())
        .join("report.json")
}

#[test]
fn offline_report_survives_moving_the_project_and_refresh_replaces_the_list() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    // Identical paths still refer to two independent catalog roots.
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch(
            "
        INSERT INTO AgLibraryRootFolder VALUES(20,'Z:/Pictures/');
        INSERT INTO AgLibraryFolder VALUES(4,20,'Day 1/');
        INSERT INTO AgLibraryFile VALUES(3,4,'absent','CR3');
        INSERT INTO Adobe_images VALUES(7,3,4,0,NULL,NULL);
    ",
        )
        .unwrap();
    let catalog = fs::read(d.join("work.lrcat")).unwrap();
    let original = fs::read(d.join("photos/Day 1/a.JPG")).unwrap();
    let args = [
        "migrate",
        "work.lrcat",
        "New",
        "--no-installed",
        "--root",
        "10=photos",
        "--root",
        "20=photos",
    ];
    let check = invoke(d, &args, None, true);
    assert_eq!(check["missingRootIds"], json!([10, 20]));
    assert_eq!(check["missing"][0], check["missing"][1]);
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", check["plan"].as_str().unwrap()]);
    invoke(d, &write, None, true);
    fs::rename(d.join("New"), d.join("Moved")).unwrap();
    fs::rename(d.join("work.lrcat"), d.join("offline")).unwrap();
    fs::rename(d.join("photos"), d.join("disconnected")).unwrap();
    let before = fs::read(d.join("Moved/.kehpt/project.json")).unwrap();
    let list = invoke(d, &["missing", "Moved"], None, true);
    for field in ["missing", "missingRootIds", "roots"] {
        assert_eq!(list[field], check[field]);
    }
    assert_eq!(list["verified"], true);
    assert_eq!(
        fs::read(d.join("Moved/.kehpt/project.json")).unwrap(),
        before
    );
    assert!(!d.join("photos").exists() && !d.join("work.lrcat").exists());
    fs::rename(d.join("offline"), d.join("work.lrcat")).unwrap();
    fs::rename(d.join("disconnected"), d.join("photos")).unwrap();
    fs::create_dir_all(d.join("drive/Day 1")).unwrap();
    fs::write(d.join("drive/Day 1/absent.CR3"), b"reconnected").unwrap();
    let args = [
        "migrate",
        "work.lrcat",
        "Moved",
        "--no-installed",
        "--refresh",
        "--root",
        "20=drive",
    ];
    let preview = invoke(d, &args, None, true);
    assert_eq!(preview["missingRootIds"], json!([10]));
    assert_eq!(invoke(d, &["missing", "Moved"], None, true), list);
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", preview["plan"].as_str().unwrap()]);
    invoke(d, &write, None, true);
    assert_eq!(
        invoke(d, &["missing", "Moved"], None, true)["missingRootIds"],
        json!([10])
    );
    assert_eq!(
        fs::read(d.join("Moved/Root-20/Day 1/absent.CR3")).unwrap(),
        b"reconnected"
    );
    assert_eq!(fs::read(d.join("work.lrcat")).unwrap(), catalog);
    assert_eq!(fs::read(d.join("photos/Day 1/a.JPG")).unwrap(), original);
}

#[test]
fn reject_damaged_changed_and_unfinished_reports_and_read_legacy_without_mapping() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let path = migrate(d);
    let info = d.join("New/.kehpt/project.json");
    let mut record: Value = serde_json::from_slice(&fs::read(&info).unwrap()).unwrap();
    let report = fs::read(&path).unwrap();
    let mut changed: Value = serde_json::from_slice(&report).unwrap();
    let read = |ok| invoke(d, &["missing", "New"], None, ok);
    changed["missingRootIds"][0] = json!(11);
    fs::write(&path, changed.to_string()).unwrap();
    read(false);
    fs::write(&path, b"broken").unwrap();
    read(false);
    fs::write(&path, &report).unwrap();
    let signature = record["signature"].take();
    record["signature"] = json!("../bad");
    fs::write(&info, record.to_string()).unwrap();
    read(false);
    record["signature"] = signature;
    record["complete"] = json!(false);
    fs::write(&info, record.to_string()).unwrap();
    read(false);
    record["complete"] = json!(true);
    record.as_object_mut().unwrap().remove("reportSha256");
    record.as_object_mut().unwrap().remove("missingCount");
    fs::write(&info, record.to_string()).unwrap();
    let legacy = read(true);
    assert_eq!(legacy["verified"], false);
    assert_eq!(legacy["missing"], record["missing"]);
    assert_eq!(legacy["missingRootIds"], json!([]));
    changed["missing"][0] = json!("same-count-replacement");
    fs::write(path, changed.to_string()).unwrap();
    read(false);
}

#[cfg(unix)]
#[test]
fn report_symlink_cannot_redirect_an_offline_review() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let path = migrate(d);
    let outside = d.join("other.json");
    fs::rename(&path, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    invoke(d, &["missing", "New"], None, false);
}
