use super::*;

#[test]
fn migration_preserves_independent_adjustments_and_identifies_skipped_controls_by_version() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        UPDATE Adobe_imageDevelopSettings SET text='s = { CropLeft=0.125,CropTop=0.2,CropRight=0.875,CropBottom=1,CropAngle=0,HasCrop=true,Exposure2012=1.5, Sharpness=80,SharpenRadius=0 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES(21,6,'s = { Exposure2012=4.5 }');
    ").unwrap();
    let preset = d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate");
    let bytes = "s = { value = { settings = { Texture=25, GrainAmount=40, GrainSize=-12, Clarity2012=bad } } }";
    fs::write(&preset, bytes).unwrap();
    let original = fs::read(d.join("work.lrcat")).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let plan = invoke(d, &args, None, true);
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    invoke(d, &write, None, true);
    let project = invoke(d, &["open", "New"], None, true);
    let rows = project["photos"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (name, status, skipped) in [
        (
            "Original",
            "Partially converted",
            json!(["SharpenRadius", "Sharpness"]),
        ),
        ("Film", "Untranslated", json!(["Exposure2012"])),
    ] {
        let preview = plan["review"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["version"] == name)
            .unwrap();
        let row = rows.iter().find(|v| v["name"] == name).unwrap();
        for item in [preview, row] {
            assert_eq!(item["status"], status);
            assert_eq!(item["skipped"], skipped);
        }
        if name == "Original" {
            assert_eq!(
                row["settings"],
                json!({"exposure":1.5,"crop":[0.125,0.2,0.875,1.0]})
            );
            invoke(d, &["export", "New", "framed.jpg"], Some(row), true);
            assert_eq!(
                image::image_dimensions(d.join("framed.jpg")).unwrap(),
                (48, 32)
            );
        }
    }
    assert_eq!(project["presets"][0]["settings"], json!({"texture":25}));
    assert_eq!(
        project["presets"][0]["skipped"],
        json!(["Clarity2012", "GrainAmount", "GrainSize"])
    );
    assert_eq!(original, fs::read(d.join("work.lrcat")).unwrap());
    assert_eq!(bytes, fs::read_to_string(&preset).unwrap());
}

#[test]
fn a_refresh_that_loses_a_channel_preserves_the_last_good_conversion_once() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let curve = |end: i32| {
        Connection::open(d.join("work.lrcat")).unwrap().execute(
            "UPDATE Adobe_imageDevelopSettings SET text=?1",
            [format!("s = {{ Exposure2012=0.75, ToneCurvePV2012Red={{0,0,255,{end}}}, ToneCurvePV2012Blue={{0,2,255,249}} }}")]
        ).unwrap();
    };
    curve(240);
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
    curve(310);
    let args = ["migrate", "work.lrcat", "New", "--refresh"];
    let check = || invoke(d, &args, None, true);
    let plan = check();
    assert_eq!(plan["conflicts"], 1);
    assert_eq!(plan["changes"]["copies"][0]["version"], "Original");
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    assert_eq!(invoke(d, &write, None, true)["conflicts"], 1);
    let project = invoke(d, &["open", "New"], None, true);
    let rows = project["photos"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let original = rows.iter().find(|v| v["name"] == "Original").unwrap();
    assert_eq!(
        original["settings"]["point_curves"]["red"],
        json!([[0, 0], [255, 240]])
    );
    let incoming = rows
        .iter()
        .find(|v| v["name"] == "Lightroom · Original")
        .unwrap();
    assert_eq!(incoming["skipped"], json!(["ToneCurvePV2012Red"]));
    assert_eq!(
        incoming["settings"],
        json!({"exposure":0.75,"point_curves":{"blue":[[0,2],[255,249]]}})
    );
    assert_eq!(check()["conflicts"], 0);
}
