use super::*;

#[test]
fn classic_crops_stay_with_their_versions_and_skip_out_of_frame_copies() {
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
fn xmp_crop_is_photo_specific_and_must_be_complete_and_in_bounds() {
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
        xml.replace("Orientation=\"1\"", "Orientation=\"9\""),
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
        json!([1, 0, "true"]),
        json!([3, 0, true, true]),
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
    row["settings"]["rotation"] = json!([0, 0, true]);
    assert_eq!(frame(d, &row, &[]), image::imageops::flip_horizontal(&base));
    assert_eq!(
        frame(d, &row, &["--overlay", "0"]),
        image::imageops::flip_horizontal(&overlay)
    );
    row["settings"]["rotation"] = json!([2, 0, true]);
    assert_eq!(frame(d, &row, &[]), image::imageops::flip_vertical(&base));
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
    // An explicit false flag is equivalent to a previously issued proof.
    for (flip, changes) in [(false, 0), (true, 1)] {
        saved["settings"]["rotation"] = json!([1, 0, flip]);
        invoke(d, &["save", "photos"], Some(&saved), true);
        let reopened = open();
        assert_eq!(reopened["settings"], saved["settings"]);
        saved = reopened;
        assert_eq!(
            invoke(d, &review, None, true)["changed"]
                .as_array()
                .unwrap()
                .len(),
            changes
        );
    }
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

// Insert a minimal little-endian EXIF IFD so the source pixels remain
// identical for every camera orientation.
fn tagged_jpeg(path: &Path, exif: u8) -> image::RgbImage {
    image::RgbImage::from_fn(160, 96, |x, y| {
        image::Rgb([x as u8, y as u8, (x + y) as u8])
    })
    .save(path)
    .unwrap();
    let bytes = fs::read(path).unwrap();
    let mut tag =
        b"\xff\xe1\x00\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
    tag.extend([exif, 0, 0, 0, 0, 0, 0, 0]);
    fs::write(path, [&bytes[..2], &tag[..], &bytes[2..]].concat()).unwrap();
    image::load_from_memory(&bytes).unwrap().to_rgb8()
}

#[test]
fn xmp_crop_follows_stored_pixels_across_all_camera_and_edit_turns() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    let path = d.join("photos/Day 1/a.JPG");
    let xmp = path.with_extension("xmp");
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:tiff="http://ns.adobe.com/tiff/1.0/"><rdf:Description crs:CropLeft="0.125" crs:CropTop="0.25" crs:CropRight="0.75" crs:CropBottom="1">ORIENT</rdf:Description></rdf:RDF>"#;
    for camera in 1..=8 {
        let source = tagged_jpeg(&path, camera);
        let region = image::imageops::crop_imm(&source, 20, 24, 100, 72).to_image();
        for target in std::iter::once(None).chain((1..=8).map(Some)) {
            let tag = target
                .map(|o| format!("<tiff:Orientation>{o}</tiff:Orientation>"))
                .unwrap_or_default();
            fs::write(&xmp, xml.replace("ORIENT", &tag)).unwrap();
            let row = open();
            let expected = match target.unwrap_or(camera) {
                1 => region.clone(),
                2 => image::imageops::flip_horizontal(&region),
                4 => image::imageops::flip_vertical(&region),
                5 => image::imageops::flip_horizontal(&image::imageops::rotate90(&region)),
                7 => image::imageops::flip_horizontal(&image::imageops::rotate270(&region)),
                6 => image::imageops::rotate90(&region),
                3 => image::imageops::rotate180(&region),
                8 => image::imageops::rotate270(&region),
                _ => unreachable!(),
            };
            assert!(
                frame(d, &row, &[]) == expected,
                "camera={camera} target={target:?} {:?}",
                row["settings"]
            );
        }
    }
    let conflicting = xml.replace(
        "ORIENT",
        "<tiff:Orientation>1</tiff:Orientation><tiff:Orientation>6</tiff:Orientation>",
    );
    fs::write(&xmp, conflicting).unwrap();
    let row = open();
    assert_eq!(row["settings"], json!({}));
    assert!(row["skipped"]
        .as_array()
        .unwrap()
        .contains(&json!("Orientation")));
}

#[test]
fn classic_orientation_only_copy_and_turned_master_have_independent_framing() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    let path = d.join("photos/Day 1/a.JPG");
    let stored = tagged_jpeg(&path, 6);
    let before = fs::read(&path).unwrap();
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        ALTER TABLE Adobe_images ADD COLUMN orientation TEXT;
        UPDATE Adobe_images SET orientation=CASE WHEN id_local=5 THEN 'BC' ELSE 'DA' END;
        INSERT INTO Adobe_images VALUES (8,1,0,0,'Left-right',5,'BA'), (9,1,0,0,'Top-bottom',5,'DC'),
            (10,1,0,0,'Transpose',5,'AD'), (11,1,0,0,'Transverse',5,'CB');
        UPDATE Adobe_imageDevelopSettings SET text='s = { CropLeft=0.125,CropTop=0.25,CropRight=0.75,CropBottom=1 }';
    ").unwrap();
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let plan = invoke(d, &args, None, true);
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    invoke(d, &write, None, true);
    let result = invoke(d, &["open", "New"], None, true);
    let rows = result["photos"].as_array().unwrap();
    let master = rows.iter().find(|x| x["name"] == "Original").unwrap();
    let film = rows.iter().find(|x| x["name"] == "Film").unwrap();
    assert_eq!(master["settings"], json!({"crop":[0.0,0.125,0.75,0.75]}));
    assert_eq!(film["settings"], json!({"rotation":[2,0]}));
    let render = |row| {
        let bytes = project_pixels(d, "New", row, "detail", &[]);
        bytes[12..].to_vec()
    };
    let region = image::imageops::crop_imm(&stored, 20, 24, 100, 72).to_image();
    assert!(render(master) == image::imageops::rotate90(&region).into_raw());
    assert!(render(film) == image::imageops::rotate270(&stored).into_raw());
    for (name, expected) in [
        ("Left-right", image::imageops::flip_horizontal(&stored)),
        ("Top-bottom", image::imageops::flip_vertical(&stored)),
        (
            "Transpose",
            image::imageops::flip_horizontal(&image::imageops::rotate90(&stored)),
        ),
        (
            "Transverse",
            image::imageops::flip_vertical(&image::imageops::rotate90(&stored)),
        ),
    ] {
        let copy = rows.iter().find(|x| x["name"] == name).unwrap();
        assert!(render(copy) == expected.into_raw(), "{name}");
    }
    assert_eq!(before, fs::read(path).unwrap());
}

#[test]
fn adobe_diagonal_on_a_tilted_chart_matches_the_requested_region_after_a_turn() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    let folder = d.join("photos");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("tilt.tif");
    let side = path.with_extension("xmp");
    let (sin, cos) = 8f64.to_radians().sin_cos();
    // Draw a tilted two-tone chart with a feature at the crop centre.
    // The desired crop is 300 x 180, centred off-axis at (335,180).
    image::RgbImage::from_fn(600, 400, |x, y| {
        let dx = f64::from(x) + 0.5 - 335.;
        let dy = f64::from(y) + 0.5 - 180.;
        let tone = if dx.hypot(dy) < 6. {
            110
        } else if dy * cos > dx * sin {
            220
        } else {
            40
        };
        image::Rgb([tone; 3])
    })
    .save(&path)
    .unwrap();
    let source = fs::read(&path).unwrap();
    let dx = 150. * cos - 90. * sin;
    let dy = 150. * sin + 90. * cos;
    let xml = format!(
        r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:tiff="http://ns.adobe.com/tiff/1.0/"><rdf:Description tiff:Orientation="6" crs:CropAngle="+8.0" crs:CropLeft="{}" crs:CropTop="{}" crs:CropRight="{}" crs:CropBottom="{}" crs:Exposure2012="0"/></rdf:RDF>"#,
        (335. - dx) / 600.,
        (180. - dy) / 400.,
        (335. + dx) / 600.,
        (180. + dy) / 400.
    );
    fs::write(&side, &xml).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let row = open();
    assert_eq!(row["settings"]["rotation"], json!([1, -800]));
    let im = frame(d, &row, &[]);
    assert!(im.width().abs_diff(180) <= 1 && im.height().abs_diff(300) <= 1);
    let mid = im.width() / 2;
    for y in 0..im.height() {
        assert!(im[(mid - 8, y)][0] > 210 && im[(mid + 8, y)][0] < 50);
    }
    assert_eq!(im[(mid, im.height() / 2)][0], 110);
    let xml = xml.replace("Orientation=\"6\"", "Orientation=\"5\"");
    fs::write(&side, &xml).unwrap();
    let mut row = open();
    assert_eq!(row["settings"]["rotation"], json!([3, 800, true]));
    let reflected = frame(d, &row, &[]);
    assert_eq!(im.dimensions(), reflected.dimensions());
    assert!(image::imageops::flip_horizontal(&im)
        .iter()
        .zip(reflected.iter())
        .all(|(a, b)| a.abs_diff(*b) <= 1));
    let im = reflected;
    let presets = invoke(d, &["presets", "photos", "photos/tilt.xmp"], None, true);
    assert_eq!(presets["presets"][0]["settings"], json!({"exposure":0.0}));
    row["star"] = json!(5);
    invoke(d, &["save", "photos"], Some(&row), true);
    let saved = open();
    assert_eq!(row["settings"], saved["settings"]);
    assert!(im == frame(d, &saved, &[]));
    assert_eq!(source, fs::read(path).unwrap());
    assert_eq!(xml, fs::read_to_string(side).unwrap());
}

#[test]
fn manual_lens_correction_survives_catalog_migration_and_explicit_preset_reset() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        UPDATE Adobe_imageDevelopSettings SET text='s = { LensManualDistortionAmount=37, CropLeft=0.125, CropTop=0, CropRight=0.875, CropBottom=1, Sharpness=999 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES (21,6,'s = { LensManualDistortionAmount=-29, EnableLensCorrections=true, LensProfileEnable=0 }');
    ").unwrap();
    let preset = d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate");
    let legacy = "s = { value = { settings = { LensManualDistortionAmount = -100 } } }";
    fs::write(&preset, legacy).unwrap();
    let original = fs::read(d.join("work.lrcat")).unwrap();
    let args = ["migrate", "work.lrcat", "New", "--root", "10=photos"];
    let plan = invoke(d, &args, None, true);
    assert_eq!(
        plan["presetReview"]["items"][0]["mapped"],
        json!(["distortion"])
    );
    let mut write = args.to_vec();
    write.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    invoke(d, &write, None, true);
    let project = invoke(d, &["open", "New"], None, true);
    assert_eq!(
        project["presets"][0]["settings"],
        json!({"distortion":-100})
    );
    let rows = project["photos"].as_array().unwrap();
    let master = rows.iter().find(|x| x["name"] == "Original").unwrap();
    let film = rows.iter().find(|x| x["name"] == "Film").unwrap();
    assert_eq!(
        master["settings"],
        json!({"distortion":37,"crop":[0.125,0.0,0.875,1.0]})
    );
    assert_eq!(master["skipped"], json!(["Sharpness"]));
    assert_eq!(film["settings"], json!({"distortion":-29}));
    assert_eq!(film["skipped"], json!(["LensProfileEnable"]));
    assert_eq!(original, fs::read(d.join("work.lrcat")).unwrap());
    assert_eq!(legacy, fs::read_to_string(preset).unwrap());

    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:LensManualDistortionAmount="0" crs:Exposure2012="0.5"/></rdf:RDF>"#;
    fs::write(d.join("photos/Day 1/a.xmp"), xml).unwrap();
    let opened = invoke(d, &["open", "photos"], None, true);
    assert_eq!(opened["photos"][0]["settings"], json!({"exposure":0.5}));
    let installed = invoke(d, &["presets", "photos", "photos/Day 1/a.xmp"], None, true);
    assert_eq!(
        installed["presets"][0]["settings"],
        json!({"distortion":0,"exposure":0.5})
    );
}

// Construct the sensor-space loci of straight lines directly. No calls
// to the renderer or its inverse when making the target or measuring error.
#[test]
fn manual_lens_correction_straightens_reference_lines_in_fit_detail_and_export() {
    for amount in [-60, 60] {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        fs::create_dir(d.join("photos")).unwrap();
        let path = d.join("photos/geometry.tif");
        let k = if amount == 60 { 0.24_f64 } else { -0.24 };
        let radius2 = 300.0_f64.powi(2) + 200.0_f64.powi(2);
        let edge = |distance: f64, across: f64| {
            distance
                * ((1. + k.min(0.) - k * across.powi(2) / radius2)
                    / (1. + k * distance.powi(2) / radius2))
                    .sqrt()
        };
        let target = image::RgbImage::from_fn(600, 400, |x, y| {
            let x = (f64::from(x) - 299.5).abs();
            let y = (f64::from(y) - 199.5).abs();
            let line = |p: f64, boundary: f64| if p < boundary { 42 } else { 210 };
            image::Rgb([line(x, edge(200., y)), line(y, edge(120., x)), 92])
        });
        target.save(&path).unwrap();
        let original = fs::read(&path).unwrap();
        let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
        let xml = format!(
            r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description><crs:LensManualDistortionAmount>{amount}</crs:LensManualDistortionAmount></rdf:Description></rdf:RDF>"#
        );
        let side = path.with_extension("xmp");
        fs::write(&side, &xml).unwrap();
        let row = open();
        assert_eq!(row["settings"], json!({"distortion":amount}));
        invoke(d, &["save", "photos"], Some(&row), true);
        let saved = open();
        assert_eq!(saved["settings"]["distortion"], amount);
        let check = |image: &image::RgbImage| {
            let (w, h) = image.dimensions();
            // Measure each crossing independently of all the other scan lines.
            for y in 0..h {
                let x = (w / 2..w).find(|&x| image[(x, y)][0] > 135).unwrap();
                assert!(
                    x.abs_diff(5 * w / 6) <= 1,
                    "{amount} x={x} at y={y} ({w}x{h})"
                );
            }
            for x in 0..w {
                let y = (h / 2..h).find(|&y| image[(x, y)][1] > 135).unwrap();
                assert!(
                    y.abs_diff(4 * h / 5) <= 1,
                    "{amount} y={y} at x={x} ({w}x{h})"
                );
            }
        };
        let detail = frame(d, &saved, &[]);
        assert_eq!(detail.dimensions(), (600, 400));
        check(&detail);
        check(&frame(d, &saved, &["--edge", "300"]));
        invoke(
            d,
            &["export", "photos", "corrected.jpg"],
            Some(&saved),
            true,
        );
        check(&image::open(d.join("corrected.jpg")).unwrap().to_rgb8());
        assert_eq!(fs::read_to_string(side).unwrap(), xml);
        assert_eq!(fs::read(path).unwrap(), original);
    }
}

#[test]
fn distortion_is_checked_and_only_nonzero_corrections_change_a_proof() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    seed(d);
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    for bad in [json!(-101), json!(101), json!(0.5), json!(null), json!("5")] {
        row["settings"]["distortion"] = bad;
        invoke(d, &["save", "photos"], Some(&row), false);
    }
    let args = ["deliver", "photos", "Gallery", "--all", "--proof", "Lens"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    let before = frame(d, &open(), &[]);
    for amount in [0, 80, 0] {
        let mut row = open();
        row["settings"]["distortion"] = json!(amount);
        invoke(d, &["save", "photos"], Some(&row), true);
        let changed = invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len();
        assert_eq!(changed, usize::from(amount != 0));
        if amount == 0 {
            assert_eq!(frame(d, &open(), &[]), before);
        }
    }
}

#[test]
fn corrected_clone_and_mask_share_a_centre_after_tilt_mirroring_and_crop() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    image::RgbImage::from_fn(512, 320, |x, y| {
        let light = if (140..220).contains(&x) && y < 95 {
            225
        } else {
            35
        };
        image::Rgb([light; 3])
    })
    .save(d.join("photos/repair.tif"))
    .unwrap();
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    row["settings"] = json!({
        "spots":[{"mode":"clone","x":0.81,"y":0.45,"source_x":0.35,"source_y":0.15,"radius":0.045,"opacity":1.0}],
        "gradients":[{"shape":"radial","start":[0.81,0.45],"end":[0.84,0.45],"feather":85,"exposure":0.0,"saturation":0,"invert":false}],
        "rotation":[1,300,true],"crop":[0.25,0.,0.85,0.45]
    });
    let centre = |im: &image::RgbImage| {
        let mut moments = [0.; 3];
        for (x, y, p) in im.enumerate_pixels() {
            if p[0] > 150 {
                moments[0] += f64::from(x);
                moments[1] += f64::from(y);
                moments[2] += 1.;
            }
        }
        assert!(moments[2] > 4.);
        (moments[0] / moments[2], moments[1] / moments[2])
    };
    for edge in [vec![], vec!["--edge", "256"]] {
        let mut overlay = edge.clone();
        overlay.extend(["--overlay", "0", "--mask-view", "mask"]);
        for amount in [-70, 90] {
            row["settings"]["distortion"] = json!(amount);
            let photo = frame(d, &row, &edge);
            let mask = frame(d, &row, &overlay);
            let (x, y) = centre(&photo);
            let (a, b) = centre(&mask);
            assert!(
                (a - x).hypot(b - y) < 1.5,
                "{amount}: clone {x},{y} and mask {a},{b}"
            );
        }
    }
}
