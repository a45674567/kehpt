use super::*;

#[test]
fn classic_preserves_presence_on_masters_copies_and_legacy_presets() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    Connection::open(d.join("work.lrcat"))
        .unwrap()
        .execute_batch(
            "
        UPDATE Adobe_imageDevelopSettings SET text='s = { Texture=10, Clarity2012=-36, Dehaze=28, Sharpness=82, SharpenRadius=1.3, LuminanceSmoothing=40, ColorNoiseReduction=17 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES(21,6,'s = { Texture=-17, Clarity=55, Dehaze=-38, Sharpness=0, LuminanceNoiseReductionDetail=65, ColorNoiseReduction=0 }');
    ",
        )
        .unwrap();
    fs::write(
        d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate"),
        "s = { title = 'Sun', value = { settings = { Clarity=-24, Dehaze=0, Texture=0, SharpenDetail=34, SharpenEdgeMasking=60, ColorNoiseReductionDetail=47, ColorNoiseReductionSmoothness=38, LuminanceNoiseReductionContrast=19, }, }, }",
    )
    .unwrap();
    let catalog = fs::read(d.join("work.lrcat")).unwrap();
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
    assert_eq!(
        master["settings"],
        json!({"texture":10,"clarity":-36,"dehaze":28,"sharpen":82,"sharpen_radius":1.3,"noise_luma":40,"noise_color":17})
    );
    assert_eq!(
        copy["settings"],
        json!({"texture":-17,"clarity":55,"dehaze":-38,"sharpen":0,"noise_luma_detail":65,"noise_color":0})
    );
    assert_eq!(
        project["presets"][0]["settings"],
        json!({"clarity":-24,"dehaze":0,"texture":0,"sharpen_detail":34,"sharpen_masking":60,"noise_color_detail":47,"noise_color_smoothness":38,"noise_luma_contrast":19})
    );
    assert_eq!(fs::read(d.join("work.lrcat")).unwrap(), catalog);
}

#[test]
fn presence_survives_reopening_and_native_detail_matches_export_and_proof_review() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/weave.tif");
    image::RgbImage::from_fn(529, 85, |x, y| {
        let c = (90 + (x % 6) * 4 + (y % 31)) as u8;
        image::Rgb([c, c + 15, c + 42])
    })
    .save(&path)
    .unwrap();
    let before = fs::read(&path).unwrap();
    let xml = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"><r:Description c:Texture="-80" c:Clarity2012="+64" c:Dehaze="+31" c:Sharpness="89" c:SharpenRadius="1.2" c:SharpenDetail="57" c:SharpenEdgeMasking="18" c:LuminanceSmoothing="63" c:ColorNoiseReduction="81"/></r:RDF>"#;
    fs::write(path.with_extension("xmp"), xml).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    assert_eq!(
        row["settings"],
        json!({"texture":-80,"clarity":64,"dehaze":31,"sharpen":89,"sharpen_radius":1.2,"sharpen_detail":57,"sharpen_masking":18,"noise_luma":63,"noise_color":81})
    );
    row["settings"]["look"] = json!("mono");
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    assert_eq!(row["settings"], saved["settings"]);
    let detail = pixels(d, &saved, "detail", &[]);
    let (pixels_rgb, remainder) = detail[12..].as_chunks::<3>();
    assert!(remainder.is_empty());
    assert!(pixels_rgb.iter().all(|[r, g, b]| r == g && g == b));
    invoke(d, &["export", "photos", "weave.jpg"], Some(&saved), true);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 93)
        .encode(&detail[12..], 529, 85, image::ExtendedColorType::Rgb8)
        .unwrap();
    assert!(jpeg == fs::read(d.join("weave.jpg")).unwrap());
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Weave"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("return.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "return.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    let mut mono = saved.clone();
    mono["settings"]["noise_color"] = json!(0);
    assert_eq!(pixels(d, &mono, "detail", &[]), detail);
    invoke(d, &["save", "photos"], Some(&mono), true);
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    saved = open();
    for key in ["texture", "clarity", "dehaze", "sharpen", "noise_luma"] {
        let max = if key == "sharpen" { 150 } else { 100 };
        for invalid in [json!(-101), json!(max + 1), json!(17.25), json!("10")] {
            let mut bad = saved.clone();
            bad["settings"][key] = invalid;
            invoke(d, &["save", "photos"], Some(&bad), false);
        }
        let mut changed = saved.clone();
        changed["settings"][key] = json!(0);
        assert!(pixels(d, &changed, "detail", &[]) != detail);
        invoke(d, &["save", "photos"], Some(&changed), true);
        assert_eq!(
            invoke(d, &review, None, true)["changed"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let mut restore = open();
        restore["settings"] = saved["settings"].clone();
        invoke(d, &["save", "photos"], Some(&restore), true);
        saved = open();
        assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_to_string(path.with_extension("xmp")).unwrap(), xml);
}
