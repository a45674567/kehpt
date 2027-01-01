use super::*;

fn setup(d: &Path) -> Value {
    let folder = d.join("project");
    fs::create_dir(&folder).unwrap();
    image::RgbImage::from_pixel(70, 40, image::Rgb([174, 90, 25]))
        .save(folder.join("private.jpg"))
        .unwrap();
    fs::copy(folder.join("private.jpg"), folder.join("twin.jpg")).unwrap();
    invoke(d, &["open", "project"], None, true)["photos"].clone()
}

#[test]
fn renamed_jpegs_match_every_identical_export_across_project_moves() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rows = setup(d);
    let args = ["deliver", "project", "Photos", "--all"];
    let check = invoke(d, &args, None, true);
    let lookup = |folder: &str| {
        invoke(
            d,
            &["deliveries", folder, "--jpeg", "renamed.jpg"],
            None,
            true,
        )
    };
    assert_eq!(
        invoke(d, &["deliveries", "project"], None, true)["deliveries"],
        json!([])
    );
    assert!(!d.join("project/.kehpt/deliveries").exists());
    let batch = write_batch(d, &args, None, &check, true);
    let single = ["export", "project", "Select.jpg"];
    let report = invoke(d, &single, Some(&rows[0]), true);
    invoke(d, &single, Some(&rows[0]), false);
    assert_ne!(batch["history_id"], report["history_id"]);
    fs::rename(d.join("Select.jpg"), d.join("renamed.jpg")).unwrap();
    fs::rename(d.join("project"), d.join("Moved")).unwrap();
    let result = lookup("Moved");
    assert_eq!(result["deliveries"].as_array().unwrap().len(), 2);
    let single = result["deliveries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "single")
        .unwrap();
    let item = &single["entries"][0];
    assert_eq!(item["file"], "Select.jpg");
    assert_eq!(item["path"], rows[0]["path"]);
    assert_eq!(item["version"], rows[0]["id"]);
    assert_eq!(item["revision"], rows[0]["revision"]);
    assert_eq!(item["sha256"], result["sha256"]);
    assert_eq!(item["recipe"].as_str().unwrap().len(), 64);
    let id = batch["history_id"].as_str().unwrap();
    let detail = invoke(d, &["deliveries", "Moved", "--id", id], None, true);
    let items = &detail["delivery"]["entries"];
    assert_eq!(items.as_array().unwrap().len(), 2);
    assert_eq!(items[0]["sha256"], item["sha256"]);
    assert_eq!(items[0]["recipe"], item["recipe"]);
    assert_ne!(items[0]["path"], items[1]["path"]);
    assert_eq!(items[0]["sha256"], items[1]["sha256"]);
    let manifest = fs::read_to_string(d.join("Photos/manifest.json")).unwrap();
    for private in ["private.jpg", "twin.jpg", "recipe", "revision", id] {
        assert!(!manifest.contains(private));
    }
    assert_eq!(d.join("Photos").read_dir().unwrap().count(), 3);
    fs::write(d.join("renamed.jpg"), b"different").unwrap();
    assert_eq!(lookup("Moved")["deliveries"], json!([]));
    let path = d.join(format!("Moved/.kehpt/deliveries/{id}.json"));
    let mut corrupt = fs::read(&path).unwrap();
    corrupt.push(b' ');
    fs::write(path, corrupt).unwrap();
    invoke(d, &["deliveries", "Moved", "--id", id], None, false);
    invoke(
        d,
        &["deliveries", "Moved", "--id", "../../out"],
        None,
        false,
    );
    let list = invoke(d, &["deliveries", "Moved"], None, true);
    assert_eq!(list["unreadable"], 1);
    assert_eq!(list["deliveries"].as_array().unwrap().len(), 1);
}

#[test]
fn history_failure_does_not_turn_a_completed_delivery_into_a_retry() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rows = setup(d);
    fs::create_dir(d.join("project/.kehpt")).unwrap();
    let path = d.join("project/.kehpt/deliveries");
    fs::write(&path, "preserve").unwrap();
    let batch = ["deliver", "project", "Photos", "--all"];
    let plan = invoke(d, &batch, None, true);
    let delivered = write_batch(d, &batch, None, &plan, true);
    let single = invoke(
        d,
        &["export", "project", "Portrait.jpg"],
        Some(&rows[0]),
        true,
    );
    for report in [single, delivered] {
        assert!(report["history_warning"].is_string());
        assert!(report["history_id"].is_null());
    }
    assert_eq!(fs::read_to_string(path).unwrap(), "preserve");
    assert_eq!(
        fs::read(d.join("Portrait.jpg")).unwrap(),
        fs::read(d.join("Photos/photo-000001.jpg")).unwrap()
    );
}

#[test]
fn reopening_a_first_export_preserves_the_master_and_requires_a_fresh_check() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rows = setup(d);
    let export = invoke(
        d,
        &["export", "project", "Portrait.jpg"],
        Some(&rows[0]),
        true,
    );
    let id = export["history_id"].as_str().unwrap();
    let args = [
        "deliveries",
        "project",
        "--id",
        id,
        "--file",
        "Portrait.jpg",
    ];
    let check = invoke(d, &args, None, true);
    assert_eq!(check["matched"], json!({"current":true}));
    assert_eq!(check["written"], false);
    assert!(!d.join("project/private.jpg.kehpt.json").exists());
    invoke(
        d,
        &["deliveries", "project", "--id", id, "--file", "unknown.jpg"],
        None,
        false,
    );
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", check["plan"].as_str().unwrap()]);
    let saved = invoke(d, &write, None, true);
    invoke(d, &write, None, false);
    let versions = invoke(d, &["open", "project"], None, true)["photos"].clone();
    assert_eq!(versions.as_array().unwrap().len(), 3);
    assert_eq!(versions[0]["revision"], rows[0]["revision"]);
    assert_eq!(versions[1], saved["local"]);
    assert_eq!(versions[1]["path"], rows[0]["path"]);
    assert_ne!(versions[1]["id"], rows[0]["id"]);
    invoke(
        d,
        &["export", "project", "Again.jpg"],
        Some(&versions[1]),
        true,
    );
    assert_eq!(
        fs::read(d.join("Portrait.jpg")).unwrap(),
        fs::read(d.join("Again.jpg")).unwrap()
    );
}

#[test]
fn reopen_uses_saved_adjustments_and_rechecks_the_sidecar_and_original() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = setup(d)[0].clone();
    let master = || invoke(d, &["open", "project"], None, true)["photos"][0].clone();
    let original = d.join("project/private.jpg");
    let sc = d.join("project/private.jpg.kehpt.json");
    let issued = json!({"exposure":0.75});
    row["settings"] = issued.clone();
    row["snapshots"] = json!({"Studio":issued});
    invoke(d, &["save", "project"], Some(&row), true);
    let batch = ["deliver", "project", "Photos", "--all", "--edge", "320"];
    let plan = invoke(d, &batch, None, true);
    let receipt = write_batch(d, &batch, None, &plan, true);
    let id = receipt["history_id"].as_str().unwrap();
    let args = [
        "deliveries",
        "project",
        "--id",
        id,
        "--file",
        "photo-000001.jpg",
    ];
    let mut now = master();
    now["settings"] = json!({"exposure":-1.25});
    now["star"] = json!(4);
    invoke(d, &["save", "project"], Some(&now), true);
    let checked = invoke(d, &args, None, true);
    assert!(checked["matched"]["history"].is_number());
    let write = |check: &Value, ok| {
        let mut opts = args.to_vec();
        opts.extend(["--write", "--expect", check["plan"].as_str().unwrap()]);
        invoke(d, &opts, None, ok)
    };
    let mut doc: Value = serde_json::from_slice(&fs::read(&sc).unwrap()).unwrap();
    doc["versions"][0]["history"] = json!([]);
    fs::write(&sc, serde_json::to_vec(&doc).unwrap()).unwrap();
    let before = master();
    write(&checked, false);
    let check = invoke(d, &args, None, true);
    assert_eq!(check["matched"], json!({"snapshot":"Studio"}));
    image::RgbImage::new(70, 40).save(&original).unwrap();
    write(&check, false);
    fs::copy(d.join("project/twin.jpg"), original).unwrap();
    let check = invoke(d, &args, None, true);
    let saved = write(&check, true);
    assert_eq!(master()["revision"], before["revision"]);
    assert_eq!(master()["settings"], now["settings"]);
    assert_eq!(saved["local"]["settings"], issued);
    assert_eq!(saved["local"]["star"], 4);
    assert!(saved["local"]["history"].is_null());
    assert!(saved["local"]["snapshots"].is_null());
}

#[test]
fn missing_recipe_or_inexact_reproduction_cannot_create_a_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = setup(d)[0].clone();
    row["settings"] = json!({"exposure":1.25});
    let report = invoke(d, &["export", "project", "Test.jpg"], Some(&row), true);
    let id = report["history_id"].as_str().unwrap();
    let verify = |id: &str| {
        invoke(
            d,
            &["deliveries", "project", "--id", id, "--file", "Test.jpg"],
            None,
            false,
        )
    };
    verify(id);
    invoke(d, &["save", "project"], Some(&row), true);
    let folder = d.join("project/.kehpt/deliveries");
    let mut fake: Value =
        serde_json::from_slice(&fs::read(folder.join(format!("{id}.json"))).unwrap()).unwrap();
    fake["entries"][0]["sha256"] = json!("0".repeat(64));
    use sha2::{Digest, Sha256};
    let data = serde_json::to_vec(&fake).unwrap();
    let new_id = format!("{:x}", Sha256::digest(&data));
    fs::write(folder.join(format!("{new_id}.json")), data).unwrap();
    verify(&new_id);
    assert_eq!(
        invoke(d, &["open", "project"], None, true)["photos"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn renamed_delivered_version_tracks_the_reviewed_location_and_preserves_the_receipt() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut first = setup(d)[0].clone();
    let root = d.join("project");
    let old = root.join("private.jpg");
    let side = root.join("private.jpg.kehpt.json");
    fs::remove_file(root.join("twin.jpg")).unwrap();
    first["star"] = json!(5);
    invoke(d, &["save", "project"], Some(&first), true);
    let saved = invoke(d, &["open", "project"], None, true)["photos"][0].clone();
    let exported = invoke(d, &["export", "project", "Studio.jpg"], Some(&saved), true);
    let id = exported["history_id"].as_str().unwrap();
    let receipt = root.join(format!(".kehpt/deliveries/{id}.json"));
    let original = fs::read(&receipt).unwrap();
    let args = ["deliveries", "project", "--id", id, "--file=Studio.jpg"];
    let write = |check: &Value, ok| {
        let mut opts = args.to_vec();
        opts.extend(["--write", "--expect", check["plan"].as_str().unwrap()]);
        invoke(d, &opts, None, ok)
    };
    let before = invoke(d, &args, None, true);
    let folder = root.join("Portraits");
    fs::create_dir(&folder).unwrap();
    let renamed = folder.join("New.JPG");
    let renamed_side = folder.join("New.JPG.kehpt.json");
    fs::rename(&old, &renamed).unwrap();
    // A stranded sidecar, then a missing one, must both block even a neutral edit.
    invoke(d, &args, None, false);
    fs::rename(&side, d.join("parked")).unwrap();
    invoke(d, &args, None, false);
    fs::rename(d.join("parked"), &renamed_side).unwrap();
    write(&before, false);
    let review = invoke(d, &args, None, true);
    assert_eq!(
        review["moved"],
        json!({"from":"private.jpg","to":"Portraits/New.JPG"})
    );
    // Another identical original counts even with an unreadable sidecar.
    fs::copy(&renamed, root.join("copy.jpg")).unwrap();
    fs::write(root.join("copy.jpg.kehpt.json"), "bad").unwrap();
    write(&review, false);
    fs::remove_file(root.join("copy.jpg")).unwrap();
    fs::remove_file(root.join("copy.jpg.kehpt.json")).unwrap();
    // An unrelated replacement at the old path is never bypassed.
    image::RgbImage::new(5, 5).save(&old).unwrap();
    invoke(d, &args, None, false);
    fs::remove_file(&old).unwrap();
    fs::rename(&folder, root.join("Final")).unwrap();
    write(&review, false);
    let check = invoke(d, &args, None, true);
    assert_eq!(check["moved"]["to"], "Final/New.JPG");
    let copy = write(&check, true);
    assert_eq!(copy["local"]["path"], "Final/New.JPG");
    assert_eq!(copy["local"]["star"], 5);
    let photos = invoke(d, &["open", "project"], None, true)["photos"].clone();
    assert_eq!(photos.as_array().unwrap().len(), 2);
    assert_eq!(photos[0]["revision"], saved["revision"]);
    assert_eq!(photos[1], copy["local"]);
    assert_eq!(fs::read(receipt).unwrap(), original);
    assert!(!side.exists());
}

#[test]
fn moved_original_rejects_historical_twins_and_accepts_a_unique_legacy_export() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let rows = setup(d);
    let root = d.join("project");
    let batch = ["deliver", "project", "Photos", "--all"];
    let check = invoke(d, &batch, None, true);
    let receipt = write_batch(d, &batch, None, &check, true);
    let issued = invoke(d, &["export", "project", "Solo.jpg"], Some(&rows[0]), true);
    fs::remove_file(root.join("twin.jpg")).unwrap();
    fs::rename(root.join("private.jpg"), root.join("new.jpg")).unwrap();
    let id = receipt["history_id"].as_str().unwrap();
    invoke(
        d,
        &[
            "deliveries",
            "project",
            "--id",
            id,
            "--file=photo-000001.jpg",
        ],
        None,
        false,
    );
    let dir = root.join(".kehpt/deliveries");
    let id = issued["history_id"].as_str().unwrap();
    let mut old: Value =
        serde_json::from_slice(&fs::read(dir.join(format!("{id}.json"))).unwrap()).unwrap();
    let entry = old["entries"][0].as_object_mut().unwrap();
    assert_eq!(entry.remove("had_sidecar"), Some(json!(false)));
    assert_eq!(
        entry.remove("source_bytes"),
        Some(json!(root.join("new.jpg").metadata().unwrap().len()))
    );
    use sha2::{Digest, Sha256};
    let data = serde_json::to_vec(&old).unwrap();
    let id = format!("{:x}", Sha256::digest(&data));
    fs::write(dir.join(format!("{id}.json")), data).unwrap();
    let args = ["deliveries", "project", "--id", &id, "--file=Solo.jpg"];
    let review = invoke(d, &args, None, true);
    assert_eq!(review["moved"]["to"], "new.jpg");
    assert!(!root.join("new.jpg.kehpt.json").exists());
    fs::rename(root.join("new.jpg"), root.join("wrong.png")).unwrap();
    invoke(d, &args, None, false);
}
