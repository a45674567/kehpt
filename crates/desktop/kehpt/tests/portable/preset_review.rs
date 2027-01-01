use super::*;

const DAYLIGHT: &str = include_str!("../../../../../docs/examples/presets-v1/Daylight.xmp");
const EVENING: &str = include_str!("../../../../../docs/examples/presets-v1/Evening.lrtemplate");
const REVIEW: &str = include_str!("../../../../../docs/examples/presets-v1/review.json");

#[test]
fn documented_report_matches_the_project_and_has_no_setting_values_or_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let dir = d.join("private/.kehpt/presets/Practice");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Daylight.xmp"), DAYLIGHT).unwrap();
    fs::write(dir.join("Evening.lrtemplate"), EVENING).unwrap();
    let profiles = d.join("private/.kehpt/profiles");
    fs::create_dir_all(&profiles).unwrap();
    fs::write(profiles.join("companion.xmp"), DAYLIGHT.replace("16", "3")).unwrap();
    let report = invoke(d, &["preset-report", "private"], None, true);
    assert_eq!(report, serde_json::from_str::<Value>(REVIEW).unwrap());
    assert!(!d.join("private/.kehpt/project.json").exists());
    assert_eq!(
        fs::read_to_string(dir.join("Daylight.xmp")).unwrap(),
        DAYLIGHT
    );
}

#[test]
fn preset_review_survives_migration_and_relocation_including_unavailable_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let presets = d.join("Lightroom Settings/Develop Presets");
    fs::write(presets.join("partial.xmp"), DAYLIGHT).unwrap();
    // This source is visited last, but its destination sorts before partial.xmp.
    let custom = d.join("ZCustom");
    fs::create_dir(&custom).unwrap();
    fs::write(custom.join("copy.xmp"), DAYLIGHT).unwrap();
    fs::write(
        presets.join("foreign.xmp"),
        DAYLIGHT.replace("crs:Exposure2012=\"0.25\" crs:Texture=\"16\"", ""),
    )
    .unwrap();
    fs::write(
        presets.join("only.lrtemplate"),
        "s={title='Local',settings={Mask={Sharpness=25}}}",
    )
    .unwrap();
    fs::write(presets.join("invalid.xmp"), "<xmp").unwrap();
    fs::write(
        presets.join("invalid.lrtemplate"),
        "s={ settings={ Exposure2012=1 } }; os.execute('ignored')",
    )
    .unwrap();
    fs::write(presets.join("binary.xmp"), [255, 254]).unwrap();
    fs::write(presets.join("large.xmp"), vec![0; 512 * 1024 + 1]).unwrap();
    fs::write(presets.join("opaque.dcp"), b"private profile payload").unwrap();
    let args = [
        "migrate",
        "work.lrcat",
        "New",
        "--root",
        "10=photos",
        "--presets",
        "ZCustom",
    ];
    let plan = invoke(d, &args, None, true);
    let report = &plan["presetReview"];
    assert_eq!(
        report["counts"],
        json!({"available":1,"partial":1,"unsupported":2,"duplicate":1,"invalid":2,"unreadable":1,"oversized":1,"profile":1})
    );
    assert_eq!(
        report["items"].as_array().unwrap().len() as u64,
        plan["presets"].as_u64().unwrap()
    );
    for (file, field) in [
        ("only.lrtemplate", "Mask"),
        ("foreign.xmp", "CameraProfile"),
    ] {
        let item = report["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["filename"] == file)
            .unwrap();
        assert_eq!(item["skipped"], json!([field]));
        assert_eq!(item["mapped"], json!([]));
    }
    for private in [
        "Studio profile",
        "os.execute",
        "private profile payload",
        "Lightroom Settings",
        d.to_str().unwrap(),
    ] {
        assert!(!report.to_string().contains(private));
    }
    assert!(!d.join("New").exists());
    let written = invoke(
        d,
        &[
            &args[..],
            &["--write", "--expect", plan["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        true,
    );
    assert_eq!(written["presetReview"], *report);
    fs::rename(d.join("Lightroom Settings"), d.join("Disconnected")).unwrap();
    fs::rename(d.join("New"), d.join("Moved")).unwrap();
    let opened = invoke(d, &["open", "Moved"], None, true);
    assert_eq!(opened["presetReview"], *report);
    assert_eq!(opened["presets"].as_array().unwrap().len(), 2);
    assert_eq!(invoke(d, &["preset-report", "Moved"], None, true), *report);
    fs::write(d.join("new.lrtemplate"), EVENING).unwrap();
    let changed = invoke(d, &["presets", "Moved", "new.lrtemplate"], None, true);
    assert_eq!(changed["presetReview"]["counts"]["available"], 2);
    assert_eq!(changed["presets"].as_array().unwrap().len(), 3);
    assert_eq!(
        changed["presetReview"],
        invoke(d, &["preset-report", "Moved"], None, true)
    );
    fs::write(
        d.join("empty.lrtemplate"),
        "s={settings={Mask={Exposure2012=1}}}",
    )
    .unwrap();
    invoke(d, &["presets", "Moved", "empty.lrtemplate"], None, false);
    assert_eq!(
        changed["presetReview"],
        invoke(d, &["preset-report", "Moved"], None, true)
    );
}
