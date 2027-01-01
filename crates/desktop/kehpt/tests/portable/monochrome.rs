use super::*;

#[test]
fn classic_versions_and_presets_keep_separate_colour_and_monochrome_mixes() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        UPDATE Adobe_imageDevelopSettings SET text='s = { ConvertToGrayscale=false, GrayMixerRed=-40, LuminanceAdjustmentRed=15 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES(21,6,'s = { ConvertToGrayscale=true, GrayMixerOrange=15, GrayMixerBlue=-33, AutoGrayscaleMix=false }');
    ").unwrap();
    fs::write(d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate"),
        "s = { title = 'Sun', value = { settings = { ConvertToGrayscale=true, GrayMixerMagenta=-36, GrayMixerYellow=62, }, }, }").unwrap();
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
        json!({"look":"neutral","bw_red":-40,"luminance_red":15})
    );
    assert_eq!(
        copy["settings"],
        json!({"look":"mono","bw_orange":15,"bw_blue":-33})
    );
    assert_eq!(copy["skipped"], json!([]));
    assert_eq!(
        project["presets"][0]["settings"],
        json!({"look":"mono","bw_magenta":-36,"bw_yellow":62})
    );
    assert_eq!(fs::read(d.join("work.lrcat")).unwrap(), catalog);
}

#[test]
fn monochrome_edits_preserve_greys_and_dormant_channels_do_not_change_proofs() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/sky.tif");
    let patches = [[0, 64, 255], [255, 128, 0], [112; 3], [255, 0, 0]];
    image::RgbImage::from_fn(256, 96, |x, _| image::Rgb(patches[(x / 64) as usize]))
        .save(&path)
        .unwrap();
    let before = fs::read(&path).unwrap();
    let xml = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/"><r:Description c:ConvertToGrayscale="True" c:Contrast2012="10" c:GrayMixerOrange="50" c:GrayMixerBlue="-80"/></r:RDF>"#;
    fs::write(path.with_extension("xmp"), xml).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    let converted = pixels(d, &row, "detail", &[]);
    let (pixels_rgb, remainder) = converted[12..].as_chunks::<3>();
    assert_eq!(pixels_rgb.len(), 256 * 96);
    assert!(remainder.is_empty());
    assert!(pixels_rgb.iter().all(|[r, g, b]| r == g && g == b));
    let mut flat = row.clone();
    flat["settings"] = json!({"look":"mono","contrast":1.1});
    let plain = pixels(d, &flat, "detail", &[]);
    assert!(converted[12] < plain[12]);
    assert!(converted[12 + 64 * 3] > plain[12 + 64 * 3]);
    assert_eq!(
        &converted[12 + 128 * 3..12 + 256 * 3],
        &plain[12 + 128 * 3..12 + 256 * 3]
    );

    row["settings"]["look"] = json!("neutral");
    invoke(d, &["save", "photos"], Some(&row), true);
    let colour = pixels(d, &open(), "detail", &[]);
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Mix"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    row = open();
    row["settings"]["bw_blue"] = json!(-25);
    invoke(d, &["save", "photos"], Some(&row), true);
    assert!(colour == pixels(d, &open(), "detail", &[]));
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    row = open();
    row["settings"]["look"] = json!("mono");
    invoke(d, &["save", "photos"], Some(&row), true);
    let active = open();
    assert_eq!(active["settings"]["bw_blue"], -25);
    assert!(pixels(d, &active, "detail", &[])[12] > converted[12]);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for bad in [json!(101), json!(-101), json!(22.5), json!("9")] {
        let mut invalid = active.clone();
        invalid["settings"]["bw_blue"] = bad;
        invoke(d, &["save", "photos"], Some(&invalid), false);
    }
    assert_eq!(open()["settings"], active["settings"]);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_to_string(path.with_extension("xmp")).unwrap(), xml);
}
