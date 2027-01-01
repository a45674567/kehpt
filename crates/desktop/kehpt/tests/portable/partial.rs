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

#[test]
fn panel_switches_follow_classic_versions_legacy_presets_and_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let set = |enabled: &str| {
        Connection::open(d.join("work.lrcat")).unwrap().execute(
            "UPDATE Adobe_imageDevelopSettings SET text=?1",
            [format!("s = {{ EnableCalibration={enabled}, GreenHue=46, GreenSaturation=-12, EnableDetail={enabled}, Sharpness=85, ColorNoiseReduction=65, EnableToneCurve=false, ParametricLights=30, ToneCurvePV2012Red={{0,0,255,140}} }}")]
        ).unwrap();
    };
    set("false");
    let template = d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate");
    let input = "s = { value = { settings = { EnableCalibration=false, BlueSaturation=33, BlueHue=-44, EnableEffects=false, GrainAmount=60, PostCropVignetteAmount=-30, EnableGrayscaleMix=false, GrayMixerRed=60, ConvertToGrayscale=true, }, }, }";
    fs::write(&template, input).unwrap();
    let old = fs::read(d.join("work.lrcat")).unwrap();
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
    let project = invoke(d, &["open", "New"], None, true);
    let original = project["photos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Original")
        .unwrap();
    assert_eq!(original["skipped"], json!([]));
    assert_eq!(
        original["settings"],
        json!({
            "enable_calibration":false,"calibration_green_hue":46,"calibration_green_sat":-12,
            "enable_noise":false,"enable_sharpen":false,"sharpen":85,"noise_color":65,
            "enable_regions":false,"enable_curves":false,"lights":30,
            "point_curves":{"red":[[0,0],[255,140]]}
        })
    );
    assert_eq!(
        project["presets"][0]["settings"],
        json!({
            "enable_calibration":false,"calibration_blue_hue":-44,"calibration_blue_sat":33,
            "enable_grain":false,"enable_vignette":false,"grain":60,"vignette":-30,
            "look":"mono","enable_bw":false,"bw_red":60
        })
    );
    assert_eq!(old, fs::read(d.join("work.lrcat")).unwrap());
    assert_eq!(input, fs::read_to_string(&template).unwrap());
    let mut edited = original.clone();
    edited["settings"]["enable_curves"] = json!(true);
    invoke(d, &["save", "New"], Some(&edited), true);
    set("true");
    let plan = invoke(
        d,
        &["migrate", "work.lrcat", "New", "--refresh"],
        None,
        true,
    );
    assert_eq!(plan["conflicts"], 1);
    invoke(
        d,
        &[
            "migrate",
            "work.lrcat",
            "New",
            "--refresh",
            "--write",
            "--expect",
            plan["plan"].as_str().unwrap(),
        ],
        None,
        true,
    );
    let updated = invoke(d, &["open", "New"], None, true);
    let versions = updated["photos"].as_array().unwrap();
    let local = versions.iter().find(|r| r["name"] == "Original").unwrap();
    let incoming = versions
        .iter()
        .find(|r| r["name"] == "Lightroom · Original")
        .unwrap();
    assert_eq!(local["settings"]["enable_sharpen"], false);
    assert_eq!(local["settings"]["enable_curves"], true);
    assert_eq!(local["settings"]["enable_calibration"], false);
    assert_eq!(incoming["settings"]["enable_calibration"], true);
    assert_eq!(incoming["settings"]["enable_noise"], true);
    assert_eq!(incoming["settings"]["enable_curves"], false);
}

#[test]
fn disabled_curves_and_calibration_stay_editable_without_marking_proofs_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let photo = d.join("photos/test.tif");
    image::RgbImage::from_fn(160, 90, |x, _| image::Rgb([x as u8, 85, 63]))
        .save(&photo)
        .unwrap();
    let before = fs::read(&photo).unwrap();
    let xmp = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"><r:Description c:EnableCalibration="False" c:RedHue="-27" c:EnableToneCurve="False" c:ParametricLights="64"><c:ToneCurvePV2012Red><r:Seq><r:li>0, 0</r:li><r:li>255, 150</r:li></r:Seq></c:ToneCurvePV2012Red></r:Description></r:RDF>"#;
    fs::write(photo.with_extension("xmp"), xmp).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    assert_eq!(row["settings"]["enable_curves"], false);
    invoke(d, &["save", "photos"], Some(&row), true);
    row = open();
    let initial = pixels(d, &row, "detail", &[]);
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Studio"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("return.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = || {
        invoke(
            d,
            &["deliver", "photos", "Final", "--favourites", "return.json"],
            None,
            true,
        )
    };
    assert_eq!(row["settings"]["calibration_red_hue"], -27);
    assert_eq!(row["settings"]["enable_calibration"], false);
    row["settings"]["calibration_red_hue"] = json!(65);
    row["settings"]["point_curves"]["red"][1][1] = json!(80);
    invoke(d, &["save", "photos"], Some(&row), true);
    row = open();
    assert_eq!(row["settings"]["point_curves"]["red"][1][1], 80);
    assert!(pixels(d, &row, "detail", &[]) == initial);
    assert_eq!(review()["changed"], json!([]));
    assert_eq!(row["settings"]["calibration_red_hue"], 65);
    row["settings"]["enable_calibration"] = json!(true);
    invoke(d, &["save", "photos"], Some(&row), true);
    row = open();
    assert!(pixels(d, &row, "detail", &[]) != initial);
    assert_eq!(review()["changed"].as_array().unwrap().len(), 1);
    row["settings"]["enable_calibration"] = json!(false);
    row["settings"]["enable_curves"] = json!(true);
    invoke(d, &["save", "photos"], Some(&row), true);
    let restored = open();
    assert_eq!(restored["settings"]["enable_regions"], false);
    assert!(pixels(d, &restored, "detail", &[]) != initial);
    assert_eq!(review()["changed"].as_array().unwrap().len(), 1);
    assert_eq!(
        fs::read(photo.with_extension("xmp")).unwrap(),
        xmp.as_bytes()
    );
    assert!(fs::read(photo).unwrap() == before);
}

#[test]
fn template_titles_and_quoted_mask_data_never_turn_into_slider_values() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let catalog = d.join("work.lrcat");
    Connection::open(&catalog)
        .unwrap()
        .execute(
            "UPDATE Adobe_imageDevelopSettings SET text=?1",
            [r#"s = {
            CameraProfile = "Neutral, Exposure2012=3, Example",
            PaintBasedCorrections = {{Name="}}", Sharpness=130, Exposure2012=2}},
            Texture = 31, -- ignore }, Saturation=90,
            ToneCurvePV2012Blue = {0,1,255,240},
            ToneCurvePV2012Red = {0,1,255},
        }"#],
        )
        .unwrap();
    let source = d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate");
    let preset = r#"s = { type = "Develop", title = "Winter, Exposure2012=2, \"Neige\"",
        value = { settings = { Contrast2012=22, Vibrance=10, LocalCorrections={{Name="}", Sharpness=100}} } }
    }"#;
    fs::write(&source, preset).unwrap();
    let original = fs::read(&catalog).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let plan = invoke(d, &args, None, true);
    let skipped = json!([
        "CameraProfile",
        "PaintBasedCorrections",
        "ToneCurvePV2012Red"
    ]);
    assert_eq!(plan["review"][0]["skipped"], skipped);
    invoke(
        d,
        &[
            &args[..],
            &["--write", "--expect", plan["plan"].as_str().unwrap()],
        ]
        .concat(),
        None,
        true,
    );
    assert_eq!(fs::read(&catalog).unwrap(), original);
    assert_eq!(fs::read_to_string(&source).unwrap(), preset);
    fs::rename(&source, d.join("unavailable")).unwrap();
    fs::rename(d.join("New"), d.join("Moved")).unwrap();
    let project = invoke(d, &["open", "Moved"], None, true);
    let row = &project["photos"][0];
    assert_eq!(row["skipped"], skipped);
    assert_eq!(
        row["settings"],
        json!({"texture":31,"point_curves":{"blue":[[0,1],[255,240]]}})
    );
    let imported = &project["presets"][0];
    assert_eq!(imported["name"], r#"Winter, Exposure2012=2, "Neige""#);
    assert_eq!(imported["group"], "Weddings");
    assert_eq!(imported["filename"], "Sun.lrtemplate");
    assert_eq!(imported["settings"], json!({"contrast":1.22,"vibrance":10}));
    assert_eq!(imported["skipped"], json!(["LocalCorrections"]));
}

#[test]
fn invalid_template_in_a_selection_leaves_the_project_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    fs::write(
        d.join("01.lrtemplate"),
        "s = { internalName = 'Studio', settings = { Texture=30 } }",
    )
    .unwrap();
    let bad = d.join("02.lrtemplate");
    for invalid in [
        "s = { title='Slate, Sharpness=30, slate', value={settings={}} }",
        "s = { settings={ Exposure2012=1, Mask={ Exposure2012=2 } }",
        "s = { settings={ Exposure2012=1 } } ; os.execute('ignored')",
    ] {
        fs::write(&bad, invalid).unwrap();
        invoke(
            d,
            &["presets", "photos", "01.lrtemplate", "02.lrtemplate"],
            None,
            false,
        );
        assert!(!d.join("photos/.kehpt/presets").exists());
    }
    let imported = invoke(d, &["presets", "photos", "01.lrtemplate"], None, true);
    assert_eq!(imported["presets"][0]["name"], "Studio");
    assert_eq!(imported["presets"][0]["settings"], json!({"texture":30}));
}
