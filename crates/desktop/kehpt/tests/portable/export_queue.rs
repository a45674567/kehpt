//! Restart the engine after a cooperative stop, with a different Library selection.
use super::*;
use std::io::{BufRead, BufReader};

fn selection(d: &Path) -> Value {
    let photos = d.join("photos");
    fs::create_dir(&photos).unwrap();
    for i in 0..5u8 {
        image::RgbImage::from_pixel(472, 352, image::Rgb([40 * i, 60, 120]))
            .save(photos.join(format!("private-original-{i}.jpg")))
            .unwrap();
    }
    let rows = invoke(d, &["open", "photos"], None, true)["photos"].clone();
    json!([rows[3], rows[0], rows[4], rows[1]])
}
fn queue(d: &Path) -> Value {
    invoke(d, &["export-queue", "photos"], None, true)["jobs"].clone()
}
fn pause(d: &Path, selected: &Value, proof: Option<&str>) -> Value {
    let mut args = vec!["deliver", "photos", "Selects", "--resumable", "--selection"];
    if let Some(title) = proof {
        args.extend(["--proof", title]);
    } else {
        args.extend(["--edge", "320"]);
    }
    let saved = interrupt(d, &args, selected);
    assert_eq!(saved["edge"], if proof.is_some() { 2048 } else { 320 });
    assert_eq!(saved["proof_title"], json!(proof));
    assert_eq!(saved["client_return"], false);
    saved
}

fn interrupt(d: &Path, args: &[&str], selected: &Value) -> Value {
    let check = invoke(d, args, Some(selected), true);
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
    let history = invoke(d, &["deliveries", "photos"], None, true);
    assert!(history["deliveries"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["output"] != "Selects"));
    let saved = queue(d);
    assert_eq!(saved.as_array().unwrap().len(), 1);
    assert_eq!(saved[0]["plan"], check["plan"]);
    assert_eq!(saved[0]["count"], 4);
    assert!(saved[0]["cached"].as_u64().unwrap() >= 1);
    saved[0].clone()
}

fn checkpoint_file(d: &Path, id: &str) -> std::path::PathBuf {
    d.join(".kehpt/export-queue")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join(format!("{id}.sqlite"))
}

#[test]
fn paused_batch_resumes_in_order_checks_each_jpeg_and_leaves_no_private_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let chosen = selection(d);
    let saved = pause(d, &chosen, None);
    let id = saved["plan"].as_str().unwrap();
    let cache = checkpoint_file(d, id);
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
    let saved = pause(d, &chosen, None);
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
            "--resume",
            id,
            "--favourites",
            "client.json",
        ],
        None,
        false,
    );
    // A pre-gallery queue has no title column. It remains readable for discard.
    let old = Connection::open(checkpoint_file(d, id)).unwrap();
    old.execute_batch("ALTER TABLE batch DROP COLUMN proof_title; UPDATE batch SET format=1;")
        .unwrap();
    drop(old);
    assert_eq!(queue(d)[0]["proof_title"], Value::Null);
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

#[test]
fn paused_proof_issues_one_private_receipt_and_maps_favourites_in_saved_order() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let chosen = selection(d);
    let title = "Lou & Sam <script>no()</script>";
    let saved = pause(d, &chosen, Some(title));
    let receipts = d.join("photos/.kehpt/proofs");
    assert!(!receipts.exists());
    let id = saved["plan"].as_str().unwrap();
    let args = ["deliver", "photos", "Selects", "--resume", id];
    let cache = checkpoint_file(d, id);
    let change_title = |value: &str| {
        Connection::open(&cache)
            .unwrap()
            .execute("UPDATE batch SET proof_title=?", [value])
            .unwrap();
    };
    change_title("Wrong client");
    write_batch(d, &args, None, &saved, false);
    assert!(!d.join("Selects").exists());
    assert!(!receipts.exists());
    change_title(title);
    let plan = invoke(d, &args, None, true);
    assert_eq!(plan["proof_title"], title);
    assert!(plan["gallery"].is_null());
    assert!(!receipts.exists());
    let result = write_batch(d, &args, None, &plan, true);
    assert_eq!(result["reused"], saved["cached"]);
    assert_eq!(result["edge"], 2048);
    assert_eq!(result["cleanup_pending"], false);
    assert_eq!(queue(d), json!([]));
    assert_eq!(receipts.read_dir().unwrap().count(), 1);
    let gallery = result["gallery"].as_str().unwrap();
    assert!(receipts.join(format!("{gallery}.json")).is_file());
    assert_eq!(d.join("Selects").read_dir().unwrap().count(), 6);
    let page = fs::read_to_string(d.join("Selects/index.html")).unwrap();
    let manifest = fs::read_to_string(d.join("Selects/manifest.json")).unwrap();
    let metadata: Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(metadata["title"], title);
    assert_eq!(metadata["gallery_id"], gallery);
    assert!(page.contains(gallery));
    assert!(!page.contains("<script>no()</script>"));
    for content in [&page, &manifest] {
        for private in [
            id,
            "saved_versions",
            "proof_title",
            "revision",
            "recipe",
            ".kehpt/",
            "private-original-",
        ] {
            assert!(
                !content.contains(private),
                "Found {private} in client files"
            );
        }
    }
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery,
        "favourites":["photo-000004.jpg","photo-000001.jpg"]})
        .to_string(),
    )
    .unwrap();
    let back = ["deliver", "photos", "Client", "--favourites", "client.json"];
    let check = invoke(d, &back, None, true);
    assert_eq!(check["changed"], json!([]));
    for (i, original) in [3, 0].into_iter().enumerate() {
        for field in ["path", "id", "revision"] {
            assert_eq!(check["returned"][i][field], chosen[original][field]);
        }
    }
    write_batch(d, &back, None, &check, true);
    assert_eq!(
        fs::read(d.join("Client/photo-000001.jpg")).unwrap(),
        fs::read(d.join("Selects/photo-000004.jpg")).unwrap()
    );
}

#[test]
fn paused_returns_recheck_private_receipt_moves_and_mixed_edits_in_client_order() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rows = selection(d);
    let proof = [
        "deliver",
        "photos",
        "Gallery",
        "--proof",
        "Clients",
        "--selection",
    ];
    let check = invoke(d, &proof, Some(&rows), true);
    let issued = write_batch(d, &proof, Some(&rows), &check, true);
    let gallery = issued["gallery"].as_str().unwrap();
    let receipt = d.join(format!("photos/.kehpt/proofs/{gallery}.json"));
    let original = fs::read(&receipt).unwrap();
    let list = d.join("client.json");
    let args = [
        "deliver",
        "photos",
        "Selects",
        "--favourites",
        "client.json",
    ];
    let files = [
        "photo-000004.jpg",
        "photo-000002.jpg",
        "photo-000001.jpg",
        "photo-000003.jpg",
    ];
    // Require named fields even if a positional array contains valid proofs.
    fs::write(&list, json!([gallery, files]).to_string()).unwrap();
    invoke(d, &args, None, false);
    fs::write(
        &list,
        json!({"gallery_id":gallery,"favourites":files,
            "proofed":[0],"settings":{"exposure":4},"notes":"private note"
        })
        .to_string(),
    )
    .unwrap();
    for i in [1, 3] {
        let mut row = rows[i].clone();
        row["settings"] = json!({"exposure":-1.5});
        invoke(d, &["save", "photos"], Some(&row), true);
    }
    let path = d.join("photos").join(rows[0]["path"].as_str().unwrap());
    let moved = d.join("photos/renamed.jpg");
    fs::rename(&path, &moved).unwrap();
    let review = invoke(d, &args, None, true);
    assert_eq!(review["moved"][0]["to"], "renamed.jpg");
    let choices = json!({"proofed":[1],"review":review["review"]});
    let mut initial = args.to_vec();
    initial.extend(["--proof-choices", "--resumable"]);
    let saved = interrupt(d, &initial, &choices);
    assert_eq!(saved["client_return"], true);
    let id = saved["plan"].as_str().unwrap();
    let resume = ["deliver", "photos", "Selects", "--resume", id];
    // A replacement list or arbitrary extra client fields must not redirect this batch.
    fs::write(
        &list,
        json!({"gallery_id":gallery,"favourites":[files[0]]}).to_string(),
    )
    .unwrap();
    let db = Connection::open(checkpoint_file(d, id)).unwrap();
    let bytes: Vec<u8> = db
        .query_row("SELECT selection FROM batch", [], |row| row.get(0))
        .unwrap();
    let mut snapshot: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        snapshot,
        json!({"client":{"gallery_id":gallery,"favourites":files},"proofed":[1]})
    );
    snapshot["proofed"] = json!([0]);
    db.execute(
        "UPDATE batch SET selection=?",
        [serde_json::to_vec(&snapshot).unwrap()],
    )
    .unwrap();
    write_batch(d, &resume, None, &saved, false);
    db.execute("UPDATE batch SET selection=?", [bytes]).unwrap();
    drop(db);

    let plan = invoke(d, &resume, None, true);
    assert_eq!(plan["gallery"], gallery);
    assert_eq!(plan["moved"], review["moved"]);
    assert_eq!(plan["proofed"], 1);
    for (i, edit) in ["current", "proofed", "unchanged", "unchanged"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(plan["saved_versions"][i]["proof"], files[i]);
        assert_eq!(plan["saved_versions"][i]["edit"], edit);
    }
    let mut altered: Value = serde_json::from_slice(&original).unwrap();
    altered["issued"].as_object_mut().unwrap().remove(files[0]);
    fs::write(&receipt, altered.to_string()).unwrap();
    write_batch(d, &resume, None, &plan, false);
    fs::write(&receipt, &original).unwrap();
    fs::rename(&moved, &path).unwrap();
    write_batch(d, &resume, None, &plan, false);
    assert!(!d.join("Selects").exists());
    fs::rename(&path, &moved).unwrap();
    let result = write_batch(d, &resume, None, &plan, true);
    assert_eq!(result["reused"], saved["cached"]);
    let history = |r: &Value| {
        invoke(
            d,
            &[
                "deliveries",
                "photos",
                "--id",
                r["history_id"].as_str().unwrap(),
            ],
            None,
            true,
        )["delivery"]
            .clone()
    };
    let earlier = history(&issued);
    let final_set = history(&result);
    assert_eq!(earlier["kind"], "proof");
    assert_eq!(final_set["kind"], "returns");
    assert_eq!(earlier["gallery"], final_set["gallery"]);
    let verify = |file: &str| {
        invoke(
            d,
            &[
                "deliveries",
                "photos",
                "--id",
                result["history_id"].as_str().unwrap(),
                "--file",
                file,
            ],
            None,
            true,
        )["matched"]
            .clone()
    };
    assert_eq!(verify("photo-000001.jpg"), json!({"current":true}));
    assert_eq!(verify("photo-000002.jpg"), json!({"history":0}));
    for (i, j) in [3, 1, 0, 2].into_iter().enumerate() {
        let delivered = &final_set["entries"][i];
        let proof = &earlier["entries"][j];
        assert_eq!(delivered["proof"], proof["file"]);
        assert_eq!(delivered["edit"], plan["saved_versions"][i]["edit"]);
        assert_eq!(delivered["source"], proof["source"]);
        for field in ["recipe", "revision", "sha256"] {
            assert_eq!(delivered[field] == proof[field], i != 0, "{field} at {i}");
        }
    }
    assert_eq!(queue(d), json!([]));
    assert_eq!(fs::read(&receipt).unwrap(), original);
    let bytes = |folder: &str, file: &str| fs::read(d.join(folder).join(file)).unwrap();
    assert_ne!(
        bytes("Selects", "photo-000001.jpg"),
        bytes("Gallery", files[0])
    );
    for (i, file) in files.iter().enumerate().skip(1) {
        assert_eq!(
            bytes("Selects", &format!("photo-{:06}.jpg", i + 1)),
            bytes("Gallery", file)
        );
    }
    let manifest = fs::read_to_string(d.join("Selects/manifest.json")).unwrap();
    for private in [
        gallery,
        "renamed.jpg",
        "private-original",
        "proofed",
        "private note",
    ] {
        assert!(!manifest.contains(private));
    }
}
