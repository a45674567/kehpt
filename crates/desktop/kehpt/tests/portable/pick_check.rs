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
    let normal = invoke(d, &args, None, true);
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
