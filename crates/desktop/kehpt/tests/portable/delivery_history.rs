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
