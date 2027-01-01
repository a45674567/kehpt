use super::*;

#[test]
fn classic_crops_stay_with_their_versions_and_skip_transformed_copies() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        ALTER TABLE Adobe_images ADD COLUMN orientation TEXT;
        UPDATE Adobe_images SET orientation='AB';
        UPDATE Adobe_imageDevelopSettings SET text='s = { CropLeft=0.125,CropTop=0.2,CropRight=0.875,CropBottom=1,CropAngle=0,HasCrop=true }';
        INSERT INTO Adobe_imageDevelopSettings VALUES (21,6,'s = { Exposure2012=0.5,CropLeft=0.25,CropTop=0,CropRight=1,CropBottom=1,CropAngle=-2.0 }');
    ").unwrap();
    let original = fs::read(d.join("work.lrcat")).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let plan = invoke(d, &args, None, true);
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    invoke(d, &write, None, true);
    let rows = invoke(d, &["open", "New"], None, true)["photos"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), 2);
    let master = rows.iter().find(|x| x["name"] == "Original").unwrap();
    let film = rows.iter().find(|x| x["name"] == "Film").unwrap();
    assert_eq!(master["settings"]["crop"], json!([0.125, 0.2, 0.875, 1.0]));
    assert_eq!(film["settings"], json!({"exposure":0.5}));
    assert!(film["skipped"]
        .as_array()
        .unwrap()
        .contains(&json!("CropAngle")));
    invoke(d, &["export", "New", "framed.jpg"], Some(master), true);
    assert_eq!(
        image::image_dimensions(d.join("framed.jpg")).unwrap(),
        (48, 32)
    );
    assert_eq!(original, fs::read(d.join("work.lrcat")).unwrap());
}

#[test]
fn xmp_crop_is_photo_specific_and_must_be_complete_upright_and_in_bounds() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let side = d.join("photos/Day 1/a.xmp");
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:tiff="http://ns.adobe.com/tiff/1.0/"><rdf:Description tiff:Orientation="1" crs:HasCrop="True" crs:CropLeft="0.25" crs:CropRight="1" crs:Exposure2012="0.25" crs:CropTop="0" crs:CropBottom="0.75"/></rdf:RDF>"#;
    fs::write(&side, xml).unwrap();
    let row = open();
    assert_eq!(row["settings"]["crop"], json!([0.25, 0.0, 1.0, 0.75]));
    let presets = invoke(d, &["presets", "photos", "photos/Day 1/a.xmp"], None, true);
    assert_eq!(presets["presets"][0]["settings"], json!({"exposure":0.25}));
    for modified in [
        xml.replace("True", "False"),
        xml.replace("Orientation=\"1\"", "Orientation=\"6\""),
        xml.replace("crs:CropLeft=\"0.25\"", ""),
        xml.replace("CropLeft=\"0.25\"", "CropLeft=\"-0.1\""),
        xml.replace(
            "CropTop=\"0\"",
            "CropTop=\"0\" crs:PerspectiveVertical=\"15\"",
        ),
    ] {
        fs::write(&side, &modified).unwrap();
        assert_eq!(open()["settings"], json!({"exposure":0.25}));
        assert_eq!(modified, fs::read_to_string(&side).unwrap());
    }
}

#[test]
fn portable_crop_follows_full_frame_edits_and_changes_the_proof_recipe() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    let path = d.join("photos/Day 1/a.JPG");
    image::RgbImage::from_fn(256, 128, |x, y| image::Rgb([x as u8, y as u8, 65]))
        .save(&path)
        .unwrap();
    let source = fs::read(&path).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    for bad in [
        json!([0., 0., 0., 1.]),
        json!([-0.5, 0., 1., 1.]),
        json!([0., 0., 1.]),
        json!([0., 0., 1., 1.01]),
        json!(null),
    ] {
        row["settings"]["crop"] = bad;
        invoke(d, &["save", "photos"], Some(&row), false);
    }
    assert!(!path.with_file_name("a.JPG.kehpt.json").exists());
    row["settings"] = json!({"linear":{"warmth":12},"contrast":1.2,
        "gradients":[{"shape":"linear","start":[0.2,0.5],"end":[0.5,0.5],"invert":false,
        "feather":100,"exposure":1.0,"saturation":0}],
        "spots":[{"mode":"clone","x":0.58,"y":0.5,"source_x":0.9,"source_y":0.5,"radius":0.08,"opacity":1.0}]});
    let full = pixels(d, &row, "detail", &[]);
    row["settings"]["crop"] = json!([0.25, 0.125, 0.75, 0.875]);
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    assert_eq!(saved["settings"], row["settings"]);
    let framed = pixels(d, &saved, "detail", &[]);
    assert_eq!(framed.len(), 12 + 128 * 96 * 3);
    for y in 0..96 {
        let from = 12 + 3 * ((y + 16) * 256 + 64);
        let to = 12 + 3 * y * 128;
        assert_eq!(&framed[to..to + 384], &full[from..from + 384]);
    }
    assert_eq!(preview(d, &saved, &[]).dimensions(), (64, 48));
    assert_eq!(
        preview(d, &saved, &["--overlay", "0"]).dimensions(),
        (64, 48)
    );
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Crop"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    assert_eq!(
        image::image_dimensions(d.join("Gallery/photo-000001.jpg")).unwrap(),
        (128, 96)
    );
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    saved["settings"].as_object_mut().unwrap().remove("crop");
    invoke(d, &["save", "photos"], Some(&saved), true);
    let current = open();
    assert_eq!(
        current["history"].as_array().unwrap().last().unwrap()["settings"]["crop"],
        row["settings"]["crop"]
    );
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(pixels(d, &current, "detail", &[]), full);
    assert_eq!(fs::read(path).unwrap(), source);
}
