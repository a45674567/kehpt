use super::*;

fn begin(d: &Path) {
    seed(d);
    invoke(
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
}

fn locate(d: &Path, name: &str, plan: Option<&str>, ok: bool) -> Value {
    let mut args = vec!["locate-catalog", "New", name];
    if let Some(token) = plan {
        args.extend(["--write", "--expect", token]);
    }
    invoke(d, &args, None, ok)
}

#[test]
fn move_twice_while_offline_then_refresh_without_losing_prior_reports_or_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    begin(d);
    let open = || invoke(d, &["open", "New"], None, true);
    let list = || invoke(d, &["missing", "New"], None, true);
    let missing = list();
    let mut photo = open()["photos"][0].clone();
    photo["star"] = json!(5);
    invoke(d, &["save", "New"], Some(&photo), true);
    let sidecar = d.join("New/Root-10/Day 1/a.JPG.kehpt.json");
    let saved = fs::read(&sidecar).unwrap();
    let project = d.join("New/.kehpt/project.json");
    let record = open()["project"].clone();
    let report = d
        .join("New/.kehpt/migration")
        .join(record["signature"].as_str().unwrap())
        .join("report.json");
    let original = fs::read(&report).unwrap();
    let catalog = fs::read(d.join("work.lrcat")).unwrap();
    fs::rename(d.join("photos"), d.join("unplugged")).unwrap();
    fs::create_dir(d.join("Moved")).unwrap();
    let mut previous = "work.lrcat";
    for next in ["Moved/work.lrcat", "Moved/Renamed library.lrcat"] {
        fs::rename(d.join(previous), d.join(next)).unwrap();
        let before = fs::read(&project).unwrap();
        let plan = locate(d, next, None, true);
        assert_eq!(plan["written"], false);
        assert_eq!(plan["previous"], open()["project"]["catalog"]);
        assert_eq!(fs::read(&project).unwrap(), before);
        let applied = locate(d, next, Some(plan["plan"].as_str().unwrap()), true);
        assert_eq!(applied["written"], true);
        assert_eq!(applied["project"], open()["project"]);
        assert_eq!(applied["project"]["catalog"], plan["catalog"]);
        assert_eq!(applied["project"]["reportCatalog"], record["catalog"]);
        assert_eq!(list(), missing);
        assert_eq!(fs::read(&sidecar).unwrap(), saved);
        assert_eq!(fs::read(&report).unwrap(), original);
        assert_eq!(fs::read(d.join(next)).unwrap(), catalog);
        previous = next;
    }
    fs::rename(d.join("unplugged"), d.join("photos")).unwrap();
    Connection::open(d.join(previous))
        .unwrap()
        .execute_batch("UPDATE Adobe_images SET rating=1 WHERE id_local=5")
        .unwrap();
    let args = ["migrate", previous, "New", "--no-installed", "--refresh"];
    let check = invoke(d, &args, None, true);
    assert_eq!(check["conflicts"], 1);
    let args = [
        &args[..],
        &["--write", "--expect", check["plan"].as_str().unwrap()],
    ]
    .concat();
    invoke(d, &args, None, true);
    let current = open();
    assert!(current["project"].get("reportCatalog").is_none());
    assert!(current["photos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["star"] == 5));
    assert!(current["photos"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["star"] == 1));
    assert_eq!(list(), missing);
}

#[test]
fn paused_copy_can_follow_a_renamed_catalog_without_discarding_the_checkpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    pause_migration(d);
    fs::rename(d.join("work.lrcat"), d.join("new.lrcat")).unwrap();
    let plan = locate(d, "new.lrcat", None, true);
    let saved = locate(d, "new.lrcat", Some(plan["plan"].as_str().unwrap()), true);
    assert_eq!(saved["project"]["complete"], false);
    let args = ["migrate", "new.lrcat", "New", "--resume"];
    let preview = invoke(d, &args, None, true);
    assert_eq!(preview["resumeIssues"], json!([]));
    let args = [
        &args[..],
        &["--write", "--expect", preview["plan"].as_str().unwrap()],
    ]
    .concat();
    assert_eq!(invoke(d, &args, None, true)["written"], true);
}

#[test]
fn refuse_unreviewed_stale_locked_changed_and_private_copies_without_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    begin(d);
    let info = d.join("New/.kehpt/project.json");
    let before = fs::read(&info).unwrap();
    let mut record: Value = serde_json::from_slice(&before).unwrap();
    let archive = format!(
        "New/.kehpt/migration/{}/catalog.lrcat",
        record["signature"].as_str().unwrap()
    );
    locate(d, &archive, None, false);
    locate(d, "work.lrcat", None, false);
    fs::create_dir(d.join("Other")).unwrap();
    let new = "Other/work.lrcat";
    fs::rename(d.join("work.lrcat"), d.join(new)).unwrap();
    let plan = locate(d, new, None, true);
    let token = plan["plan"].as_str().unwrap();
    invoke(d, &["locate-catalog", "New", new, "--write"], None, false);
    fs::copy(d.join(new), d.join("duplicate.lrcat")).unwrap();
    locate(d, "duplicate.lrcat", Some(token), false);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(d.join(new), d.join("link.lrcat")).unwrap();
        locate(d, "link.lrcat", None, false);
        let dangling = d.join(format!("{new}-wal"));
        std::os::unix::fs::symlink(d.join("unavailable"), &dangling).unwrap();
        locate(d, new, Some(token), false);
        fs::remove_file(dangling).unwrap();
    }
    for suffix in [".lock", "-wal", "-journal"] {
        let path = d.join(format!("{new}{suffix}"));
        fs::write(&path, b"changed").unwrap();
        locate(d, new, Some(token), false);
        fs::remove_file(path).unwrap();
    }
    replace_same_stamp(&d.join(new));
    locate(d, new, Some(token), false);
    locate(d, new, None, false);
    assert_eq!(fs::read(&info).unwrap(), before);
    fs::copy(d.join("duplicate.lrcat"), d.join(new)).unwrap();
    record["noInstalled"] = json!(false);
    fs::write(&info, record.to_string()).unwrap();
    locate(d, new, Some(token), false);
    assert_eq!(fs::read_to_string(&info).unwrap(), record.to_string());
}

#[test]
fn stopped_location_check_keeps_the_original_project_and_emits_no_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    begin(d);
    let info = d.join("New/.kehpt/project.json");
    let saved = fs::read(&info).unwrap();
    fs::rename(d.join("work.lrcat"), d.join("private.lrcat")).unwrap();
    let plan = locate(d, "private.lrcat", None, true);
    fs::write(d.join("stop"), b"stop").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("KEHPT_IMPORT_PROGRESS", "1")
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .args([
            "project",
            "locate-catalog",
            "New",
            "private.lrcat",
            "--write",
            "--expect",
            plan["plan"].as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("\"stopped\":true") && !text.contains("private.lrcat"));
    assert_eq!(fs::read(&info).unwrap(), saved);
}

#[test]
fn committed_wal_pages_must_move_with_the_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    // Save a consistent pair while a connection holds the WAL open.
    {
        let db = Connection::open(d.join("work.lrcat")).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL; UPDATE Adobe_images SET rating=5 WHERE id_local=5;",
        )
        .unwrap();
        for suffix in ["", "-wal"] {
            fs::copy(
                d.join(format!("work.lrcat{suffix}")),
                d.join(format!("copy.lrcat{suffix}")),
            )
            .unwrap();
        }
    }
    invoke(
        d,
        &[
            "migrate",
            "copy.lrcat",
            "New",
            "--root",
            "10=photos",
            "--no-installed",
            "--write",
        ],
        None,
        true,
    );
    let catalog = "relocated.lrcat";
    fs::rename(d.join("copy.lrcat"), d.join(catalog)).unwrap();
    locate(d, catalog, None, false);
    let wal = d.join("relocated.lrcat-wal");
    fs::rename(d.join("copy.lrcat-wal"), &wal).unwrap();
    let plan = locate(d, catalog, None, true);
    let token = plan["plan"].as_str().unwrap();
    let old = replace_same_stamp(&wal);
    locate(d, catalog, Some(token), false);
    fs::write(&wal, &old).unwrap();
    assert_eq!(locate(d, catalog, Some(token), true)["written"], true);
    assert_eq!(fs::read(&wal).unwrap(), old);
    assert!(!d.join("relocated.lrcat-shm").exists());
}
