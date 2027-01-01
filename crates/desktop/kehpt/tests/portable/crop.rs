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

fn frame(d: &Path, row: &Value, args: &[&str]) -> image::RgbImage {
    let bytes = pixels(d, row, "detail", args);
    let size = |i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    image::RgbImage::from_raw(size(4), size(8), bytes[12..].to_vec()).unwrap()
}

#[test]
fn quarter_turns_move_local_edits_exactly_and_are_version_specific() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/odd.tif");
    image::RgbImage::from_fn(157, 83, |x, y| image::Rgb([x as u8, y as u8, 90]))
        .save(&path)
        .unwrap();
    let original = fs::read(&path).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    for bad in [
        json!([4, 0]),
        json!([0, 4501]),
        json!([0, -4501]),
        json!([1.5, 0]),
        json!([1, 0, 0]),
        json!(null),
    ] {
        row["settings"]["rotation"] = bad;
        invoke(d, &["save", "photos"], Some(&row), false);
    }
    row["settings"] = json!({"gradients":[{"shape":"linear","start":[0.1,0.3],"end":[0.4,0.65],"invert":false,"feather":90,"exposure":1.0,"saturation":0}],
        "spots":[{"mode":"clone","x":0.36,"y":0.5,"source_x":0.9,"source_y":0.5,"radius":0.06,"opacity":1.0}]});
    let base = frame(d, &row, &[]);
    let overlay = frame(d, &row, &["--overlay", "0"]);
    for (turn, expected) in [
        (1, image::imageops::rotate90(&base)),
        (2, image::imageops::rotate180(&base)),
        (3, image::imageops::rotate270(&base)),
    ] {
        row["settings"]["rotation"] = json!([turn, 0]);
        assert_eq!(frame(d, &row, &[]), expected);
    }
    row["settings"]["rotation"] = json!([1, 0]);
    row["settings"]["crop"] = json!([0., 0., 0.5, 1.]);
    assert_eq!(
        frame(d, &row, &["--overlay", "0"]),
        image::imageops::crop_imm(&image::imageops::rotate90(&overlay), 0, 0, 42, 157).to_image()
    );
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    let args = [
        "deliver", "photos", "Gallery", "--all", "--proof", "Rotation",
    ];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    assert_eq!(
        image::image_dimensions(d.join("Gallery/photo-000001.jpg")).unwrap(),
        (42, 157)
    );
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    saved["settings"]["rotation"] = json!([1, 250]);
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(open()["settings"], saved["settings"]);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(original, fs::read(&path).unwrap());
}

#[test]
fn straighten_sloped_horizon_without_empty_borders_and_match_export() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/level.tif");
    let slope = 8f64.to_radians().tan();
    image::RgbImage::from_fn(601, 401, |x, y| {
        let light = f64::from(y) - 200. >= (f64::from(x) - 300.) * slope;
        image::Rgb([if light { 220u8 } else { 40 }; 3])
    })
    .save(&path)
    .unwrap();
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    row["settings"]["rotation"] = json!([0, -800]);
    let level = frame(d, &row, &[]);
    let check = |im: &image::RgbImage| {
        for x in 0..im.width() {
            assert!(
                im[(x, 0)][0].abs_diff(40) < 4 && im[(x, im.height() - 1)][0].abs_diff(220) < 4
            );
        }
        let mid = im.height() / 2;
        for x in 0..im.width() {
            assert!(
                im[(x, mid - 3)][0] < 65 && im[(x, mid + 3)][0] > 195,
                "x {x}"
            );
        }
    };
    assert_eq!(level.dimensions(), (501, 334));
    // The Fit cache is a resized JPEG. Only the full-size chart has
    // hard bounds on intensities along the high-contrast horizon.
    assert!(level.pixels().all(|p| (40..=220).contains(&p[0])));
    check(&level);
    check(&frame(d, &row, &["--edge", "300"]));
    invoke(d, &["export", "photos", "level.jpg"], Some(&row), true);
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 93)
        .encode(
            level.as_raw(),
            level.width(),
            level.height(),
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    assert_eq!(jpeg, fs::read(d.join("level.jpg")).unwrap());
}
