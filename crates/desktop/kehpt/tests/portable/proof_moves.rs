//! A private proof receipt must survive moves without silently switching originals.
use super::*;

fn issue(d: &Path, project: &str, files: &[&str]) -> std::path::PathBuf {
    let args = ["deliver", project, "Gallery", "--all", "--proof", "Test"];
    let plan = invoke(d, &args, None, true);
    let proof = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("list.json"),
        json!({
            "gallery_id":proof["gallery"],"favourites":files
        })
        .to_string(),
    )
    .unwrap();
    d.join(project)
        .join(".kehpt/proofs")
        .join(format!("{}.json", proof["gallery"].as_str().unwrap()))
}

#[test]
fn renamed_lightroom_copies_keep_client_order_after_reconnect_and_another_move() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "New",
            "--root",
            "10=photos",
            "--write",
        ],
        None,
        true,
    );
    let receipt = issue(d, "New", &["photo-000002.jpg", "photo-000001.jpg"]);
    let receipt_bytes = fs::read(&receipt).unwrap();
    let args = [
        "deliver",
        "New",
        "Final",
        "--favourites",
        "list.json",
        "--as-proofed",
    ];
    let clean = invoke(d, &args, None, true);
    assert_eq!(clean["moved"], json!([]));
    let project = d.join("New");
    let old = "Root-10/Day 1/a.JPG";
    let photo = project.join("Renamed.jpg");
    fs::rename(project.join(old), &photo).unwrap();
    // A stranded edit must never be mistaken for a neutral master.
    invoke(d, &args, None, false);
    let moves = invoke(d, &["reconnect", "New"], None, true);
    invoke(
        d,
        &[
            "reconnect",
            "New",
            "--write",
            "--expect",
            moves["plan"].as_str().unwrap(),
        ],
        None,
        true,
    );
    write_batch(d, &args, None, &clean, false);
    let mut film = invoke(d, &["open", "New"], None, true)["photos"][1].clone();
    assert_eq!(film["id"], "lr-6");
    film["settings"] = json!({"look":"mono","exposure":-1.25});
    invoke(d, &["save", "New"], Some(&film), true);
    let check = invoke(d, &args, None, true);
    assert_eq!(check["moved"], json!([{"from":old,"to":"Renamed.jpg"}]));
    assert_eq!(check["returned"][0]["id"], "lr-6");
    assert_eq!(check["returned"][1]["id"], "lr-5");
    assert_eq!(check["changed"][0]["path"], "Renamed.jpg");
    assert_eq!(check["proofed"], 1);
    let side = project.join("Renamed.jpg.kehpt.json");
    let edits = fs::read(&side).unwrap();
    // Even a duplicate whose edit file cannot be read blocks publication.
    fs::copy(&photo, project.join("copy.jpg")).unwrap();
    fs::write(project.join("copy.jpg.kehpt.json"), "bad").unwrap();
    write_batch(d, &args, None, &check, false);
    fs::remove_file(project.join("copy.jpg")).unwrap();
    fs::remove_file(project.join("copy.jpg.kehpt.json")).unwrap();
    let final_dir = project.join("Portraits");
    fs::create_dir(&final_dir).unwrap();
    fs::rename(&photo, final_dir.join("One.jpg")).unwrap();
    fs::rename(&side, final_dir.join("One.jpg.kehpt.json")).unwrap();
    write_batch(d, &args, None, &check, false);
    assert!(!d.join("Final").exists());
    let fresh = invoke(d, &args, None, true);
    assert_eq!(
        fresh["moved"],
        json!([{"from":old,"to":"Portraits/One.jpg"}])
    );
    write_batch(d, &args, None, &fresh, true);
    for (from, to) in [(2, 1), (1, 2)] {
        assert_eq!(
            fs::read(d.join(format!("Gallery/photo-{from:06}.jpg"))).unwrap(),
            fs::read(d.join(format!("Final/photo-{to:06}.jpg"))).unwrap()
        );
    }
    assert_eq!(fs::read(receipt).unwrap(), receipt_bytes);
    assert_eq!(
        fs::read(final_dir.join("One.jpg.kehpt.json")).unwrap(),
        edits
    );
}

#[test]
fn an_unedited_favourite_can_move_but_not_change_type_contents_or_version() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let original = photos.join("Day 1/a.JPG");
    issue(d, "photos", &["photo-000001.jpg"]);
    let args = ["deliver", "photos", "Final", "--favourites", "list.json"];
    let target = photos.join("Elsewhere.jpg");
    fs::rename(&original, photos.join("Wrong.tif")).unwrap();
    invoke(d, &args, None, false);
    fs::rename(photos.join("Wrong.tif"), &target).unwrap();
    let plan = invoke(d, &args, None, true);
    assert_eq!(plan["returned"][0]["path"], "Elsewhere.jpg");
    assert!(!photos.join("Elsewhere.jpg.kehpt.json").exists());
    // A replacement at the old name blocks lookup elsewhere.
    fs::write(&original, b"unrelated").unwrap();
    invoke(d, &args, None, false);
    fs::remove_file(&original).unwrap();
    let bytes = replace_same_stamp(&target);
    write_batch(d, &args, None, &plan, false);
    fs::write(&target, bytes).unwrap();
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    row["flag"] = json!(-1);
    invoke(d, &["save", "photos"], Some(&row), true);
    invoke(d, &args, None, false);
    assert!(!d.join("Final").exists());
}

#[test]
fn identical_files_in_issued_gallery_cannot_stand_in_for_one_another() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let photos = d.join("photos");
    let original = photos.join("Day 1/a.JPG");
    fs::copy(&original, photos.join("Other.jpg")).unwrap();
    issue(d, "photos", &["photo-000001.jpg"]);
    let args = ["deliver", "photos", "Final", "--favourites", "list.json"];
    let check = invoke(d, &args, None, true);
    assert_eq!(check["returned"][0]["path"], "Day 1/a.JPG");
    fs::remove_file(&original).unwrap();
    invoke(d, &args, None, false);
    assert!(!d.join("Final").exists());
}
