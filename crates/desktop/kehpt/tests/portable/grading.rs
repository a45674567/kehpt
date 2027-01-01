use super::*;

#[test]
fn classic_grades_stay_with_the_correct_versions_and_presets() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        UPDATE Adobe_imageDevelopSettings SET text='s = { SplitToningShadowHue=235, SplitToningShadowSaturation=18, SplitToningHighlightHue=33, SplitToningHighlightSaturation=24, SplitToningBalance=10 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES(21,6,'s = { ColorGradeMidtoneHue=98, ColorGradeMidtoneSat=14, ColorGradeMidtoneLum=-12, ColorGradeBlending=60, ColorGradeGlobalLum=8 }');
    ").unwrap();
    fs::write(d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate"),
        "s = { title = 'Sun', value = { settings = { SplitToningHighlightHue=28, SplitToningHighlightSaturation=22, }, }, }").unwrap();
    let before = fs::read(d.join("work.lrcat")).unwrap();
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
    let rows = project["photos"].as_array().unwrap();
    let master = rows.iter().find(|v| v["name"] == "Original").unwrap();
    let copy = rows.iter().find(|v| v["name"] == "Film").unwrap();
    assert_eq!(master["skipped"], json!([]));
    assert_eq!(
        master["settings"],
        json!({"grade_shadow_hue":235,"grade_shadow_sat":18,"grade_highlight_hue":33,"grade_highlight_sat":24,"grade_balance":10,"grade_blending":100})
    );
    assert_eq!(
        copy["settings"],
        json!({"grade_midtone_hue":98,"grade_midtone_sat":14,"grade_midtone_lum":-12,"grade_blending":60,"grade_global_lum":8})
    );
    assert_eq!(
        project["presets"][0]["settings"],
        json!({"grade_highlight_hue":28,"grade_highlight_sat":22})
    );
    assert!(fs::read(d.join("work.lrcat")).unwrap() == before);
}

#[test]
fn tint_monochrome_after_conversion_and_compare_only_effective_grades() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/ramp.tif");
    image::RgbImage::from_fn(256, 128, |x, _| image::Rgb([x as u8; 3]))
        .save(&path)
        .unwrap();
    let before = fs::read(&path).unwrap();
    let xml = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"><r:Description c:ConvertToGrayscale="True" c:SplitToningShadowHue="240" c:SplitToningShadowSaturation="75" c:SplitToningHighlightHue="30" c:SplitToningHighlightSaturation="70" c:ColorGradeBlending="0"/></r:RDF>"#;
    fs::write(path.with_extension("xmp"), xml).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut v = open();
    let detail = pixels(d, &v, "detail", &[]);
    let ramp = detail[12..].as_chunks::<3>().0;
    assert!(ramp[48][2] > ramp[48][0]);
    assert_eq!(ramp[128], [128; 3]);
    assert!(ramp[208][0] > ramp[208][2]);
    let args = ["deliver", "photos", "Proof", "--all", "--proof", "Tints"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    v["settings"]["grade_midtone_hue"] = json!(120);
    invoke(d, &["save", "photos"], Some(&v), true);
    v = open();
    assert_eq!(v["settings"]["grade_midtone_hue"], 120);
    assert!(detail == pixels(d, &v, "detail", &[]));
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    v["settings"]["grade_midtone_sat"] = json!(34);
    invoke(d, &["save", "photos"], Some(&v), true);
    let current = open();
    let active = pixels(d, &current, "detail", &[]);
    let [red, green, blue] = active[12..].as_chunks::<3>().0[128];
    assert!(green > red && green > blue);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for (key, bad) in [
        ("grade_midtone_hue", json!(361)),
        ("grade_shadow_sat", json!(-1)),
        ("grade_global_lum", json!(1.2)),
        ("grade_balance", json!("12")),
        ("grade_blending", json!(-10)),
        ("grade_highlight_sat", json!(101)),
    ] {
        let mut invalid = current.clone();
        invalid["settings"][key] = bad;
        invoke(d, &["save", "photos"], Some(&invalid), false);
    }
    assert_eq!(open()["settings"], current["settings"]);
    assert!(fs::read(&path).unwrap() == before);
    assert_eq!(fs::read_to_string(path.with_extension("xmp")).unwrap(), xml);
}
