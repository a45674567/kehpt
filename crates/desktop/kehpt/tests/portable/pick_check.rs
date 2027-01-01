//! Validate the blind ranking against an unlabelled run, then deliberately
//! disagree with it on a virtual copy and a selected frame.
use super::*;

#[test]
fn pick_check_hides_saved_decisions_and_preserves_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let folder = d.join("photos");
    fs::create_dir(&folder).unwrap();
    for i in 0..6u8 {
        image::RgbImage::from_fn(96, 64, |x, y| {
            let v = if (x + y) % (i as u32 + 2) == 0 {
                180
            } else {
                42
            };
            image::Rgb([v, 20 + i * 31, 115])
        })
        .save(folder.join(format!("image{i}.jpg")))
        .unwrap();
    }
    let args = [
        "suggest",
        "photos",
        "--target",
        "25",
        "--genre",
        "landscape",
    ];
    let mut check = args.to_vec();
    check.push("--check-picks");
    invoke(d, &check, None, false);
    let plain = invoke(d, &args, None, true);
    let rows = plain["analysis"].as_array().unwrap();
    let hit = rows.iter().find(|v| v["suggested"] == true).unwrap();
    let miss = rows.iter().find(|v| v["suggested"] == false).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true);
    let photo = |r: &Value| {
        open()["photos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["path"] == r["path"])
            .unwrap()
            .clone()
    };
    let mut rejected = photo(hit);
    rejected["flag"] = json!(-1);
    rejected["star"] = json!(4);
    invoke(d, &["save", "photos"], Some(&rejected), true);
    let mut first = photo(miss);
    first["star"] = json!(2);
    invoke(d, &["save", "photos"], Some(&first), true);
    let mut copy = photo(miss);
    copy["name"] = json!("Alternate");
    copy["new"] = json!(true);
    copy["id"] = json!("alternate");
    copy["flag"] = json!(1);
    invoke(d, &["save", "photos"], Some(&copy), true);
    let before = open();
    let result = invoke(d, &check, None, true);
    assert!(result.get("analysis").is_none());
    let report = &result["pick_check"];
    assert_eq!(
        report["originals"],
        json!({"total":6,"kept":1,"rejected":1,"unlabelled":4})
    );
    assert_eq!(report["shortlist"]["rejected"], 1);
    assert_eq!(report["shortlist"]["kept"], 0);
    assert_eq!(report["shortlist_recall"], 0.0);
    let extra = miss["hint"].is_object();
    assert_eq!(report["extra"]["kept"], usize::from(extra));
    assert_eq!(report["missed"], usize::from(!extra));
    let frames = report["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 6);
    for frame in frames {
        let baseline = rows.iter().find(|v| v["path"] == frame["path"]).unwrap();
        for k in ["suggested", "group", "hint", "score", "reason", "protected"] {
            assert_eq!(baseline[k], frame[k], "{k}");
        }
        if frame["path"] == miss["path"] {
            assert_eq!(frame["reference"], "keep");
            assert_eq!(frame["version"], "alternate");
            assert_eq!(frame["versions"].as_array().unwrap().len(), 2);
        }
    }
    // Every row must agree with an independent blind run at that exact target.
    // Include the selected target once even when it is a standard checkpoint.
    let targets = report["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 7);
    for (trial, target) in targets.iter().zip([10, 20, 25, 30, 50, 75, 100]) {
        assert_eq!(trial["target"].as_f64(), Some(f64::from(target)));
        let text = target.to_string();
        let mut other = check.clone();
        other[3] = &text;
        let fresh = invoke(d, &other, None, true);
        let fresh = &fresh["pick_check"];
        let other_targets = fresh["targets"].as_array().unwrap();
        assert_eq!(other_targets.len(), if target == 25 { 7 } else { 6 });
        for comparison in other_targets {
            let original = targets
                .iter()
                .find(|v| v["target"] == comparison["target"])
                .unwrap();
            assert_eq!(comparison, original);
        }
        for key in [
            "shortlist",
            "extra",
            "missed",
            "shortlist_recall",
            "review_recall",
        ] {
            assert_eq!(trial[key], fresh[key], "{key} at {target}%");
        }
    }
    let normal = invoke(d, &args, None, true);
    assert!(normal.get("targets").is_none());
    for row in normal["analysis"].as_array().unwrap() {
        if row["path"] == miss["path"] || row["path"] == hit["path"] {
            assert_eq!(row["protected"], true);
            assert_eq!(row["suggested"], false);
        }
    }
    assert_eq!(before, open());
    assert!(!folder.join(".kehpt.db").exists());
    assert!(!folder.join(".kehpt_previews").exists());
}

#[test]
fn identical_files_share_only_measurements_and_reopen_with_independent_picks() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let folder = d.join("photos");
    fs::create_dir(&folder).unwrap();
    let first = folder.join("img1000.jpg");
    image::RgbImage::from_fn(96, 72, |x, y| image::Rgb([(x + y) as u8, 52, 203]))
        .save(&first)
        .unwrap();
    fs::create_dir(folder.join("backup")).unwrap();
    for name in ["img1001.jpg", "img2000.jpg", "backup/img1000.jpg"] {
        fs::copy(&first, folder.join(name)).unwrap();
    }
    // Changing only non-pixel bytes must also prevent sharing.
    let mut other = fs::read(&first).unwrap();
    other.extend_from_slice(b"another file");
    fs::write(folder.join("img4000.jpg"), other).unwrap();

    let open = || invoke(d, &["open", "photos"], None, true);
    let item = |name: &str| {
        open()["photos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["path"] == name)
            .unwrap()
            .clone()
    };
    let mut keep = item("img1000.jpg");
    keep["star"] = json!(5);
    keep["settings"] = json!({"exposure":0.65,"contrast":1.1});
    invoke(d, &["save", "photos"], Some(&keep), true);
    let mut reject = item("img1001.jpg");
    reject["flag"] = json!(-1);
    invoke(d, &["save", "photos"], Some(&reject), true);
    let before = open();
    let args = ["suggest", "photos", "--target", "100"];
    let first_pass = invoke(d, &args, None, true);
    assert_eq!(first_pass["shared_scores"], 3);
    assert_eq!(first_pass["reused_scores"], 0);
    let rows = first_pass["analysis"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    let rated = rows
        .iter()
        .find(|row| row["path"] == "img1000.jpg")
        .unwrap();
    let set = rated["copy_set"].as_u64().unwrap();
    for row in rows {
        assert_eq!(
            row["copy_set"].as_u64(),
            (row["path"] != "img4000.jpg").then_some(set)
        );
        assert_eq!(row["score"], rows[0]["score"]);
        let saved = matches!(row["path"].as_str().unwrap(), "img1000.jpg" | "img1001.jpg");
        assert_eq!(row["protected"], saved);
        // The same-numbered backup competes in the rated frame's burst.
        // A byte-identical original in a later burst remains eligible.
        let backup = row["path"] == "backup/img1000.jpg";
        if backup {
            assert_eq!(row["group"], rated["group"]);
            assert_eq!(row["reason"], "duplicate-inferior");
        }
        assert_eq!(row["suggested"], !saved && !backup, "{row}");
    }
    let again = invoke(d, &args, None, true);
    assert_eq!(again["analysis"], first_pass["analysis"]);
    assert_eq!(again["shared_scores"], 0);
    assert_eq!(again["reused_scores"], 5);
    let check = invoke(
        d,
        &["suggest", "photos", "--target", "100", "--check-picks"],
        None,
        true,
    );
    assert_eq!(check["pick_check"]["reused_scores"], 5);
    assert_eq!(check["pick_check"]["shared_scores"], 0);
    // Identical scores and three exposures in one burst still cap the
    // shortlist at three group winners, even with the target at 100%.
    let trials = check["pick_check"]["targets"].as_array().unwrap();
    assert_eq!(trials.len(), 6);
    for (row, expected) in trials.iter().zip([1, 1, 1, 2, 3, 3]) {
        assert_eq!(row["shortlist"]["total"], expected);
    }
    assert_eq!(trials[4]["shortlist"], trials[5]["shortlist"]);
    assert_eq!(trials[4]["extra"], trials[5]["extra"]);
    assert_eq!(open()["photos"], before["photos"]);
    assert!(!folder.join(".kehpt.db").exists());
}

#[test]
fn variations_link_only_split_frames_to_the_compared_original_without_writing_decisions() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let dir = d.join("shoot");
    fs::create_dir_all(dir.join("other")).unwrap();
    let flat = |name: &str, w, color| {
        image::RgbImage::from_pixel(w, 80, image::Rgb::<u8>(color))
            .save(dir.join(name))
            .unwrap()
    };
    flat("IMG_0001.jpg", 120, [100; 3]);
    flat("other/IMG_0002.jpg", 120, [174; 3]);
    // This matches the second group, despite differing from the first.
    flat("IMG_0003.jpg", 120, [175; 3]);
    flat("IMG_0010.jpg", 120, [110; 3]);
    flat("IMG_0011.jpg", 120, [90, 100, 165]);
    flat("IMG_0020.jpg", 120, [120; 3]);
    flat("IMG_0021.jpg", 80, [120; 3]);
    for (file, lo, hi) in [("IMG_0030.jpg", 100u8, 120u8), ("IMG_0031.jpg", 20, 200)] {
        image::RgbImage::from_fn(120, 80, |x, _| {
            image::Rgb([if x < 60 { lo } else { hi }; 3])
        })
        .save(dir.join(file))
        .unwrap();
    }
    fs::copy(dir.join("IMG_0001.jpg"), dir.join("IMG_0040.jpg")).unwrap();
    let open = || invoke(d, &["open", "shoot"], None, true);
    let mut row = open()["photos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["path"] == "other/IMG_0002.jpg")
        .unwrap()
        .clone();
    row["flag"] = json!(-1);
    invoke(d, &["save", "shoot"], Some(&row), true);
    let before = open();
    for target in ["10", "100"] {
        let result = invoke(
            d,
            &[
                "suggest",
                "shoot",
                "--target",
                target,
                "--genre",
                "landscape",
            ],
            None,
            true,
        );
        let rows = result["analysis"].as_array().unwrap();
        let find = |s: &str| rows.iter().find(|r| r["path"] == s).unwrap();
        for (candidate, anchor, kind) in [
            ("other/IMG_0002.jpg", "IMG_0001.jpg", "brightness"),
            ("IMG_0011.jpg", "IMG_0010.jpg", "colour"),
            ("IMG_0021.jpg", "IMG_0020.jpg", "aspect ratio"),
            ("IMG_0031.jpg", "IMG_0030.jpg", "composition"),
        ] {
            let variation = &find(candidate)["variation"];
            assert_eq!(variation["kind"], kind, "{candidate} {rows:?}");
            assert_eq!(variation["reference"], anchor);
            assert_ne!(find(candidate)["group"], find(anchor)["group"]);
        }
        let changed = find("other/IMG_0002.jpg");
        assert_eq!(changed["protected"], true);
        assert_eq!(changed["suggested"], false);
        assert!(changed["variation"]["delta"].as_f64().unwrap() > 70.);
        assert_eq!(changed["group"], find("IMG_0003.jpg")["group"]);
        assert_eq!(
            rows.iter().filter(|r| r["variation"].is_object()).count(),
            4
        );
        assert!(find("IMG_0040.jpg")["copy_set"].is_number());
        assert!(find("IMG_0040.jpg").get("variation").is_none());
    }
    assert_eq!(open(), before);
    assert!(!dir.join(".kehpt.db").exists());
}
