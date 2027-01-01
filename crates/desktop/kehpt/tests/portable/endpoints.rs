use super::*;

#[test]
fn classic_and_legacy_preset_endpoints_keep_their_signs_and_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        UPDATE Adobe_imageDevelopSettings SET text='s = { Whites2012=-40, Blacks2012=30, Shadows2012=10, Highlights2012=-12 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES (21,6,'s = { Whites2012=75, Blacks2012=-80 }');
    ").unwrap();
    fs::write(
        d.join("Lightroom Settings/Develop Presets/Weddings/Sun.lrtemplate"),
        "s = { title = 'Sun', value = { settings = { Whites2012 = +10, Blacks2012 = -55, }, }, }",
    )
    .unwrap();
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
    let report = invoke(d, &["open", "New"], None, true);
    let version = |name: &str| {
        report["photos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()["settings"]
            .clone()
    };
    assert_eq!(
        version("Original"),
        json!({"whites":-40,"blacks":30,"shadows":10,"highlights":-12})
    );
    assert_eq!(version("Film"), json!({"whites":75,"blacks":-80}));
    assert_eq!(
        report["presets"][0]["settings"],
        json!({"whites":10,"blacks":-55})
    );
    assert_eq!(fs::read(d.join("work.lrcat")).unwrap(), before);
}

#[test]
fn xmp_endpoints_change_the_ramp_and_only_flag_effective_proof_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    fs::create_dir(d.join("photos")).unwrap();
    let path = d.join("photos/ramp.tif");
    image::RgbImage::from_fn(256, 64, |x, _| image::Rgb([x as u8; 3]))
        .save(&path)
        .unwrap();
    let before = fs::read(&path).unwrap();
    let xmp = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"><rdf:Description crs:Whites2012="-100" crs:Blacks2012="+100"/></rdf:RDF>"#;
    fs::write(path.with_extension("xmp"), xmp).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    assert_eq!(row["settings"], json!({"whites":-100,"blacks":100}));
    let ramp = pixels(d, &row, "detail", &[]);
    for (i, y) in [(0, 38), (127, 127), (128, 128), (255, 217)] {
        assert_eq!(&ramp[12 + 3 * i..15 + 3 * i], &[y; 3]);
    }
    row["settings"] = json!({});
    invoke(d, &["save", "photos"], Some(&row), true);
    let args = ["deliver", "photos", "Proof", "--all", "--proof", "Ramp"];
    let plan = invoke(d, &args, None, true);
    let gallery = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":gallery["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "client.json"];
    for (whites, blacks, changes) in [(0, 0, 0), (0, -60, 1), (40, 0, 1), (0, 0, 0)] {
        row = open();
        row["settings"] = json!({"whites":whites,"blacks":blacks});
        invoke(d, &["save", "photos"], Some(&row), true);
        assert_eq!(
            invoke(d, &review, None, true)["changed"]
                .as_array()
                .unwrap()
                .len(),
            changes
        );
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_to_string(path.with_extension("xmp")).unwrap(), xmp);
}

#[test]
fn regions_follow_catalog_versions_and_only_active_boundaries_change_proofs() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    Connection::open(d.join("work.lrcat")).unwrap().execute_batch("
        UPDATE Adobe_imageDevelopSettings SET text='s = { Shadows2012=35, Highlights2012=-20, ParametricShadows=-15, ParametricDarks=26, ParametricLights=-18, ParametricHighlights=45, ParametricShadowSplit=12, ParametricMidtoneSplit=33, ParametricHighlightSplit=62 }';
        INSERT INTO Adobe_imageDevelopSettings VALUES(21,6,'s = { Shadows2012=-8,ParametricShadows=44 }');
    ").unwrap();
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
    let open = || invoke(d, &["open", "New"], None, true);
    let version = |name: &str| {
        open()["photos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    let mut row = version("Original");
    assert_eq!(
        row["settings"],
        json!({"shadows":35,"highlights":-20,"curve_shadows":-15,"darks":26,"lights":-18,"curve_highlights":45,"shadow_split":12,"midtone_split":33,"highlight_split":62})
    );
    assert_eq!(
        version("Film")["settings"],
        json!({"shadows":-8,"curve_shadows":44})
    );
    let mixed = project_pixels(d, "New", &row, "detail", &[]);
    row["settings"]["darks"] = json!(0);
    assert_ne!(mixed, project_pixels(d, "New", &row, "detail", &[]));
    row["settings"] = json!({"curve_shadows":30,"shadow_split":35,"midtone_split":60});
    invoke(d, &["save", "New"], Some(&row), true);
    let args = ["deliver", "New", "Gallery", "--proof", "Regions"];
    let plan = invoke(d, &args, None, true);
    let proof = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":proof["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "New", "Final", "--favourites", "client.json"];
    for (split, changes) in [(35, 0), (20, 1)] {
        row = version("Original");
        row["settings"]["midtone_split"] = json!(55);
        row["settings"]["shadow_split"] = json!(split);
        invoke(d, &["save", "New"], Some(&row), true);
        assert_eq!(
            invoke(d, &review, None, true)["changed"]
                .as_array()
                .unwrap()
                .len(),
            changes
        );
    }
    let saved = version("Original");
    for bad in [json!(55), json!(72), json!(14.5), json!("12"), json!(0)] {
        let mut invalid = saved.clone();
        invalid["settings"]["shadow_split"] = bad;
        invoke(d, &["save", "New"], Some(&invalid), false);
    }
    assert_eq!(version("Original")["settings"], saved["settings"]);
}
