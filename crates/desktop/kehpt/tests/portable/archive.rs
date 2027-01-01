use super::*;

fn save(d: &Path, preview: &Value) -> Value {
    invoke(
        d,
        &[
            "archive",
            "photos",
            "vault",
            "--write",
            "--expect",
            preview["plan"].as_str().unwrap(),
        ],
        None,
        true,
    )
}

fn prepare(d: &Path) {
    seed(d);
    for path in [
        "vault",
        "recover",
        "photos/.kehpt/masks",
        "photos/Day 1/.greycard",
    ] {
        fs::create_dir_all(d.join(path)).unwrap();
    }
    for (path, body) in [
        (".kehpt/masks/alpha.png", "mask"),
        ("Day 1/.greycard/a.JPG.gcd", "greycard"),
        ("Day 1/a.JPG.kehpt.json", "edit"),
        ("Day 1/duplicate.xmp", "foreign"),
        (".kehpt/write.lock", "lock"),
        (".env", "private"),
    ] {
        fs::write(d.join("photos").join(path), body).unwrap();
    }
}

fn recover(d: &Path, snapshot: &str) {
    let args = ["archive", snapshot, "recover", "--restore"];
    let review = invoke(d, &args, None, true);
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", review["plan"].as_str().unwrap()]);
    assert_eq!(invoke(d, &write, None, true)["written"], true);
}

#[test]
fn incremental_archives_preserve_older_edits_and_removed_photos() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    prepare(d);
    let preview = || invoke(d, &["archive", "photos", "vault"], None, true);
    let first = preview();
    assert_eq!(first["excluded"], 2);
    assert_eq!(first["copies"], 5);
    assert_eq!(first["rows"].as_array().unwrap().len(), 6);
    assert_eq!(fs::read_dir(d.join("vault")).unwrap().count(), 0);
    let written = save(d, &first);
    let snapshot = written["snapshot"].as_str().unwrap();
    assert!(Path::new(snapshot).is_file());
    let again = preview();
    assert_eq!(again["copies"], 0);
    assert_eq!(again["new_snapshot"], false);
    assert_eq!(again["existing_originals"], 1);
    assert_eq!(save(d, &again)["snapshot"], snapshot);
    fs::write(d.join("photos/Day 1/a.JPG.kehpt.json"), "next").unwrap();
    fs::remove_file(d.join("photos/Day 1/a.JPG")).unwrap();
    let change = preview();
    assert_eq!(change["changed_edits"], 1);
    assert_eq!(change["transfer_bytes"], 4);
    assert!(change["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["state"] == "Earlier only" && r["path"] == "Day 1/a.JPG"));
    let second = save(d, &change);
    assert_ne!(second["snapshot"], snapshot);
    recover(d, snapshot);
    assert_eq!(
        fs::read(d.join("recover/Day 1/a.JPG.kehpt.json")).unwrap(),
        b"edit"
    );
    assert_eq!(
        fs::read(d.join("recover/Day 1/.greycard/a.JPG.gcd")).unwrap(),
        b"greycard"
    );
    assert!(d.join("recover/Day 1/a.JPG").is_file());
    assert!(!d.join("recover/.env").exists() && !d.join("recover/.kehpt/write.lock").exists());
    invoke(
        d,
        &[
            "archive",
            second["snapshot"].as_str().unwrap(),
            "recover",
            "--restore",
        ],
        None,
        false,
    );
    assert!(d.join("recover/Day 1/a.JPG").is_file());
    fs::remove_file(d.join("recover/Day 1/a.xmp")).unwrap();
    let resume = invoke(
        d,
        &["archive", snapshot, "recover", "--restore"],
        None,
        true,
    );
    assert_eq!(resume["copies"], 1);
    assert_eq!(resume["existing_originals"], 1);
    recover(d, snapshot);
    assert_eq!(fs::read(d.join("recover/Day 1/a.xmp")).unwrap(), b"foreign");
}

#[test]
fn stale_plan_damaged_content_and_replaced_snapshot_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    prepare(d);
    let preview = || invoke(d, &["archive", "photos", "vault"], None, true);
    let stale = preview();
    fs::write(d.join("photos/Day 1/a.xmp"), "updated").unwrap();
    invoke(
        d,
        &[
            "archive",
            "photos",
            "vault",
            "--write",
            "--expect",
            stale["plan"].as_str().unwrap(),
        ],
        None,
        false,
    );
    assert_eq!(fs::read_dir(d.join("vault")).unwrap().count(), 0);
    let saved = save(d, &preview());
    let snapshot = saved["snapshot"].as_str().unwrap();
    let manifest: Value = serde_json::from_slice(&fs::read(snapshot).unwrap()).unwrap();
    let key = manifest["files"]["Day 1/a.xmp"]["sha256"].as_str().unwrap();
    let object = d
        .join("vault/photos.kehpt-archive/objects")
        .join(&key[..2])
        .join(key);
    fs::write(&object, "damaged").unwrap();
    invoke(
        d,
        &["archive", snapshot, "recover", "--restore"],
        None,
        false,
    );
    invoke(d, &["archive", "photos", "vault"], None, false);
    assert_eq!(fs::read(&object).unwrap(), b"damaged");
    fs::write(&object, "updated").unwrap();
    fs::write(snapshot, "{}").unwrap();
    invoke(
        d,
        &["archive", snapshot, "recover", "--restore"],
        None,
        false,
    );
    assert_eq!(fs::read_dir(d.join("recover")).unwrap().count(), 0);
}

#[test]
fn stopped_or_nested_archives_publish_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    prepare(d);
    invoke(d, &["archive", "photos", "photos"], None, false);
    let plan = invoke(d, &["archive", "photos", "vault"], None, true);
    fs::write(d.join("stop"), "").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .args([
            "project",
            "archive",
            "photos",
            "vault",
            "--expect",
            plan["plan"].as_str().unwrap(),
            "--write",
        ])
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .env("KEHPT_IMPORT_PROGRESS", "1")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("\"stopped\":true"));
    assert_eq!(fs::read_dir(d.join("vault")).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn links_cannot_redirect_archive_or_restore() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    prepare(d);
    let first = invoke(d, &["archive", "photos", "vault"], None, true);
    let written = save(d, &first);
    std::os::unix::fs::symlink(d.join("vault"), d.join("recover/Day 1")).unwrap();
    invoke(
        d,
        &[
            "archive",
            written["snapshot"].as_str().unwrap(),
            "recover",
            "--restore",
        ],
        None,
        false,
    );
    std::os::unix::fs::symlink(d.join("vault"), d.join("photos/link")).unwrap();
    invoke(d, &["archive", "photos", "vault"], None, false);
}
