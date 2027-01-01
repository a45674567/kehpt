use super::*;
const FILE: &str = "photos/.kehpt/clock-alignment.json";
fn rows(d: &Path, folder: &str) -> Value {
    let v = &invoke(d, &["open", folder], None, true)["photos"][0];
    json!([
        [
            v["path"],
            v["id"],
            v["stamp"],
            "2026-01-01 00:00:00",
            -123456789
        ],
        [
            v["path"],
            "copy",
            v["stamp"],
            "2026-01-01 00:00:01",
            250000000
        ]
    ])
}
fn status(d: &Path) -> Value {
    invoke(d, &["capture-times", "photos"], Some(&json!([])), true)["alignment"].clone()
}
fn save(d: &Path, v: &Value, rev: &str, ok: bool) -> Value {
    invoke(
        d,
        &["clock-alignment", "photos", "--save", "--expect", rev],
        Some(v),
        ok,
    )
}
fn restore(d: &Path, folder: &str, v: &Value, rev: &str) -> Value {
    invoke(
        d,
        &["clock-alignment", folder, "--expect", rev],
        Some(v),
        true,
    )
}
#[test]
fn archive_restores_relative_corrections_in_current_version_order() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let v = rows(d, "photos");
    assert_eq!(status(d)["revision"], "absent");
    assert!(!d.join("photos/.kehpt").exists());
    let saved = save(d, &v, "absent", true);
    let rev = saved["revision"].as_str().unwrap();
    assert_eq!(saved["originals"], 1);
    assert_eq!(status(d)["revision"], rev);
    assert!(!fs::read_to_string(d.join(FILE))
        .unwrap()
        .contains(d.to_str().unwrap()));
    fs::create_dir(d.join("vault")).unwrap();
    fs::create_dir(d.join("recover")).unwrap();
    let plan = invoke(d, &["archive", "photos", "vault"], None, true);
    let snap = invoke(
        d,
        &[
            "archive",
            "photos",
            "vault",
            "--write",
            "--expect",
            plan["plan"].as_str().unwrap(),
        ],
        None,
        true,
    );
    let file = snap["snapshot"].as_str().unwrap();
    let plan = invoke(d, &["archive", file, "recover", "--restore"], None, true);
    invoke(
        d,
        &[
            "archive",
            file,
            "recover",
            "--restore",
            "--write",
            "--expect",
            plan["plan"].as_str().unwrap(),
        ],
        None,
        true,
    );
    let mut items = rows(d, "recover");
    items.as_array_mut().unwrap().reverse();
    let restored = restore(d, "recover", &items, rev);
    assert_eq!(
        restored["matches"],
        json!([[0, 250000000], [1, -123456789]])
    );
    assert_eq!(restored["originals"], 1);
    items[1][3] = json!("2026-01-01 00:00:09");
    assert_eq!(
        restore(d, "recover", &items, rev)["matches"],
        json!([[0, 250000000]])
    );
    items[0][1] = json!("new");
    assert_eq!(restore(d, "recover", &items, rev)["matches"], json!([]));
    assert_eq!(fs::read(d.join("photos/Day 1/a.xmp")).unwrap(), b"foreign");
    assert!(!d.join("photos/Day 1/a.JPG.kehpt.json").exists());
}
#[test]
fn equal_size_replacement_stale_session_and_bad_input_never_overwrite() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let mut v = rows(d, "photos");
    let first = save(d, &v, "absent", true);
    v[1][4] = json!(-5000);
    save(d, &v, "absent", false);
    let initial = first["revision"].as_str().unwrap();
    let next = save(d, &v, initial, true);
    let rev = next["revision"].as_str().unwrap();
    invoke(
        d,
        &["clock-alignment", "photos", "--remove", "--expect", initial],
        None,
        false,
    );
    let saved = fs::read(d.join(FILE)).unwrap();
    for (key, invalid) in [
        (0, json!("../outside.jpg")),
        (3, json!("bad")),
        (4, json!(0)),
        (4, json!(172800000000001_i64)),
    ] {
        let mut bad = v.clone();
        bad[0][key] = invalid;
        save(d, &bad, rev, false);
    }
    save(d, &json!([v[0], v[0]]), rev, false);
    let p = d.join("photos/Day 1/a.JPG");
    let mut bytes = fs::read(&p).unwrap();
    bytes[8] ^= 1;
    fs::write(&p, bytes).unwrap();
    let current = rows(d, "photos");
    assert_eq!(restore(d, "photos", &current, rev)["matches"], json!([]));
    assert_eq!(fs::read(d.join(FILE)).unwrap(), saved);
    invoke(
        d,
        &["clock-alignment", "photos", "--remove", "--expect", rev],
        None,
        true,
    );
    assert_eq!(status(d)["revision"], "absent");
}
#[test]
fn stop_and_damaged_alignment_preserve_prior_data_and_allow_sorting() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let v = rows(d, "photos");
    let first = save(d, &v, "absent", true);
    let saved = fs::read(d.join(FILE)).unwrap();
    fs::write(d.join("stop"), b"stop").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("KEHPT_IMPORT_PROGRESS", "1")
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .args([
            "project",
            "clock-alignment",
            "photos",
            "--save",
            "--expect",
            first["revision"].as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !result.status.success()
            && String::from_utf8_lossy(&result.stderr).contains("\"stopped\":true")
    );
    assert_eq!(fs::read(d.join(FILE)).unwrap(), saved);
    fs::write(d.join(FILE), b"broken").unwrap();
    assert!(status(d).is_null());
    save(d, &v, "absent", false);
    assert_eq!(fs::read(d.join(FILE)).unwrap(), b"broken");
}
#[cfg(unix)]
#[test]
fn never_read_write_or_remove_through_alignment_symlinks() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let v = rows(d, "photos");
    let result = save(d, &v, "absent", true);
    let rev = result["revision"].as_str().unwrap();
    fs::rename(d.join(FILE), d.join("outside")).unwrap();
    std::os::unix::fs::symlink(d.join("outside"), d.join(FILE)).unwrap();
    assert!(status(d).is_null());
    save(d, &v, rev, false);
    invoke(
        d,
        &["clock-alignment", "photos", "--remove", "--expect", rev],
        None,
        false,
    );
    assert!(d.join("outside").is_file() && d.join(FILE).is_symlink());
}
