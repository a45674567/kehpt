//! Restart the engine after a cooperative stop, with a different Library selection.
use super::*;
use std::io::{BufRead, BufReader};

fn selection(d: &Path) -> Value {
    let photos = d.join("photos");
    fs::create_dir(&photos).unwrap();
    for i in 0..5u8 {
        image::RgbImage::from_pixel(472, 352, image::Rgb([40 * i, 60, 120]))
            .save(photos.join(format!("{i}.jpg")))
            .unwrap();
    }
    let rows = invoke(d, &["open", "photos"], None, true)["photos"].clone();
    json!([rows[3], rows[0], rows[4], rows[1]])
}
fn queue(d: &Path) -> Value {
    invoke(d, &["export-queue", "photos"], None, true)["jobs"].clone()
}
fn pause(d: &Path, selected: &Value) -> Value {
    let args = [
        "deliver",
        "photos",
        "Selects",
        "--resumable",
        "--selection",
        "--edge",
        "320",
    ];
    let check = invoke(d, &args, Some(selected), true);
    assert_eq!(check["cached"], 0);
    assert_eq!(queue(d), json!([]));
    assert!(!d.join(".kehpt/export-queue").exists());
    let stop = d.join("stop");
    let mut child = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(d)
        .env("HOME", d)
        .env("USERPROFILE", d)
        .env("KEHPT_IMPORT_CANCEL", &stop)
        .env("KEHPT_IMPORT_PROGRESS", "1")
        .arg("project")
        .args(args)
        .args(["--write", "--expect", check["plan"].as_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), selected).unwrap();
    let mut log = String::new();
    for line in BufReader::new(child.stderr.take().unwrap()).lines() {
        let line = line.unwrap();
        log.push_str(&line);
        let Some(msg) = line.strip_prefix("KEHPT_PROGRESS ") else {
            continue;
        };
        let event: Value = serde_json::from_str(msg).unwrap();
        if event["stage"] == "Rendering JPEGs" && event["done"] == 1 && !stop.exists() {
            fs::write(&stop, "stop").unwrap();
        }
    }
    assert!(!child.wait().unwrap().success(), "{log}");
    assert!(log.contains("Stopped before publishing"), "{log}");
    assert!(!d.join("Selects").exists());
    let saved = queue(d);
    assert_eq!(saved.as_array().unwrap().len(), 1);
    assert_eq!(saved[0]["plan"], check["plan"]);
    assert_eq!(saved[0]["edge"], 320);
    assert_eq!(saved[0]["count"], 4);
    assert!(saved[0]["cached"].as_u64().unwrap() >= 1);
    saved[0].clone()
}

#[test]
fn paused_batch_resumes_in_order_checks_each_jpeg_and_leaves_no_private_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let chosen = selection(d);
    let saved = pause(d, &chosen);
    let id = saved["plan"].as_str().unwrap();
    let cache = d
        .join(".kehpt/export-queue")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join(format!("{id}.sqlite"));
    // A damaged JPEG must be regenerated. Add a second corrupt row even if
    // the stop was acknowledged immediately after the first JPEG.
    let db = Connection::open(&cache).unwrap();
    db.execute(
        "INSERT OR REPLACE INTO frames SELECT 3,fingerprint,jpeg FROM frames WHERE id=1",
        [],
    )
    .unwrap();
    let verified: usize = db
        .query_row("SELECT count(*) FROM frames WHERE id<>3", [], |r| r.get(0))
        .unwrap();
    drop(db);
    let args = ["deliver", "photos", "Selects", "--resume", id];
    let plan = invoke(d, &args, None, true);
    assert_eq!(plan["edge"], 320);
    for (i, row) in chosen.as_array().unwrap().iter().enumerate() {
        assert_eq!(plan["saved_versions"][i]["path"], row["path"]);
        assert_eq!(plan["saved_versions"][i]["name"], row["name"]);
    }
    assert_eq!(plan["cached"], verified + 1);
    let done = write_batch(d, &args, None, &plan, true);
    assert!(done.get("saved_versions").is_none());
    assert_eq!(done["reused"], verified);
    assert_eq!(done["cleanup_pending"], false);
    assert!(!cache.exists());
    assert_eq!(queue(d), json!([]));
    let clean = ["deliver", "photos", "Clean", "--selection", "--edge", "320"];
    let fresh = invoke(d, &clean, Some(&chosen), true);
    write_batch(d, &clean, Some(&chosen), &fresh, true);
    assert_eq!(d.join("Selects").read_dir().unwrap().count(), 5);
    for entry in fs::read_dir(d.join("Clean")).unwrap() {
        let entry = entry.unwrap();
        assert_eq!(
            fs::read(entry.path()).unwrap(),
            fs::read(d.join("Selects").join(entry.file_name())).unwrap()
        );
    }
}

#[test]
fn paused_batch_rejects_stale_edits_changed_output_or_settings_and_can_be_discarded() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let chosen = selection(d);
    let saved = pause(d, &chosen);
    let id = saved["plan"].as_str().unwrap();
    invoke(
        d,
        &["deliver", "photos", "Other", "--resume", id],
        None,
        false,
    );
    invoke(
        d,
        &[
            "deliver", "photos", "Selects", "--resume", id, "--edge", "1600",
        ],
        None,
        false,
    );
    invoke(
        d,
        &[
            "deliver",
            "photos",
            "Selects",
            "--resumable",
            "--proof",
            "Clients",
        ],
        None,
        false,
    );
    let mut row = chosen[0].clone();
    row["settings"] = json!({"exposure":1.25});
    invoke(d, &["save", "photos"], Some(&row), true);
    let args = ["deliver", "photos", "Selects", "--resume", id];
    invoke(d, &args, None, false);
    write_batch(d, &args, None, &saved, false);
    assert!(!d.join("Selects").exists());
    assert_eq!(queue(d)[0]["plan"], id);
    invoke(
        d,
        &["export-queue", "photos", "--discard", "../../photos"],
        None,
        false,
    );
    fs::create_dir(d.join("Selects")).unwrap();
    fs::write(d.join("Selects/keep.txt"), "keep").unwrap();
    invoke(d, &["export-queue", "photos", "--discard", id], None, true);
    assert_eq!(queue(d), json!([]));
    assert_eq!(
        fs::read_to_string(d.join("Selects/keep.txt")).unwrap(),
        "keep"
    );
    assert_eq!(
        invoke(d, &["open", "photos"], None, true)["photos"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
}
