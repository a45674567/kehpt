use super::*;

#[test]
fn camera_clock_respects_fraction_offset_project_overrides_and_stale_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    seed(dir);
    let file = dir.join("photos/Day 1/a.JPG");
    let jpeg = fs::read(&file).unwrap();
    // Minimal EXIF APP1: ExifIFD at 26, date at 68 and offset at 88.
    let mut app =
        b"Exif\0\0II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0\x03\0".to_vec();
    app.extend(b"\x03\x90\x02\0\x14\0\0\0\x44\0\0\0");
    app.extend(b"\x11\x90\x02\0\x07\0\0\0\x58\0\0\0");
    app.extend(b"\x91\x92\x02\0\x04\0\0\x00123\0\0\0\0\0");
    app.extend(b"2026:03:01 00:15:01\0+01:00\0");
    let mut bytes = vec![255, 216, 255, 225];
    bytes.extend(((app.len() + 2) as u16).to_be_bytes());
    bytes.extend(app);
    bytes.extend(&jpeg[2..]);
    fs::write(&file, &bytes).unwrap();
    let photo = &invoke(dir, &["open", "photos"], None, true)["photos"][0];
    let path = &photo["path"];
    let stamp = &photo["stamp"];
    let data = json!([
        [path, stamp, null],
        [path, stamp, "bad"],
        [path, stamp, "2026-02-28T22:30:00-01:00"],
        [path, stamp, "2026-02-28 19:05:00.08"],
        [path, stamp, "2026-02-28T19:05:01"],
        [path, stamp, "2026:02:28 19:05:02"]
    ]);
    let result = invoke(dir, &["capture-times", "photos"], Some(&data), true);
    assert_eq!(result["originals"], 1);
    assert_eq!(
        result["times"],
        json!([
            "2026-02-28 23:15:01.123",
            "2026-02-28 23:15:01.123",
            "2026-02-28 23:30:00",
            "2026-02-28 19:05:00.080",
            "2026-02-28 19:05:01",
            "2026-02-28 19:05:02"
        ])
    );
    assert_eq!(fs::read(&file).unwrap(), bytes);
    fs::write(&file, &jpeg).unwrap();
    fs::write(dir.join("outside.jpg"), bytes).unwrap();
    let stale = json!([
        [path, stamp, null],
        ["../outside.jpg", stamp, null],
        ["missing.jpg", stamp, null]
    ]);
    assert_eq!(
        invoke(dir, &["capture-times", "photos"], Some(&stale), true)["times"],
        json!([null, null, null])
    );
}

#[test]
fn cancelling_a_scan_returns_no_partial_times_or_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::write(d.join("stop"), b"stop").unwrap();
    fs::write(d.join("input"), br#"[["private.jpg",[0,0],null]]"#).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("KEHPT_IMPORT_PROGRESS", "1")
        .env("KEHPT_IMPORT_CANCEL", d.join("stop"))
        .args(["project", "capture-times", "."])
        .stdin(fs::File::open(d.join("input")).unwrap())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        out.stdout.is_empty() && err.contains("\"stopped\":true") && !err.contains("private.jpg")
    );
}

#[test]
fn models_are_optional_and_never_override_project_dates_or_read_stale_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    seed(dir);
    let file = dir.join("photos/Day 1/a.JPG");
    let jpeg = fs::read(&file).unwrap();
    let app = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x10\x01\x02\0\x09\0\0\0\x1a\0\0\0\0\0\0\0Camera A\0";
    let mut bytes = vec![255, 216, 255, 225];
    bytes.extend(((app.len() + 2) as u16).to_be_bytes());
    bytes.extend(app);
    bytes.extend(&jpeg[2..]);
    fs::write(&file, &bytes).unwrap();
    let photos = invoke(dir, &["open", "photos"], None, true);
    let v = &photos["photos"][0];
    let data = json!([
        [v["path"], v["stamp"], "2026-03-01T00:00:01Z"],
        [v["path"], v["stamp"], "2026-03-01T00:00:02Z"]
    ]);
    let fast = invoke(dir, &["capture-times", "photos"], Some(&data), true);
    assert_eq!(fast["originals"], 0);
    assert!(fast.get("cameras").is_none());
    let args = ["capture-times", "photos", "--cameras"];
    let full = invoke(dir, &args, Some(&data), true);
    assert_eq!(full["times"], fast["times"]);
    assert_eq!(full["originals"], 1);
    assert_eq!(full["cameras"], json!(["Camera A", "Camera A"]));
    assert_eq!(fs::read(&file).unwrap(), bytes);
    fs::write(&file, jpeg).unwrap();
    let stale = invoke(dir, &args, Some(&data), true);
    assert_eq!(stale["cameras"], json!([null, null]));
    assert_eq!(stale["times"], fast["times"]);
}
