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
