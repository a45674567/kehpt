//! Test the actual decoder installed with the application, including the
//! camera orientation and the difference between active and default areas.
use super::*;

fn detail(pkg: &Installation, row: &Value) -> image::RgbImage {
    let mut child = pkg
        .command()
        .args(["project", "detail", "negatives"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), row).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let data = out.stdout;
    let size = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    image::RgbImage::from_raw(size(4), size(8), data[12..].to_vec()).unwrap()
}

#[test]
#[ignore = "requires the current packaged LibRaw extension"]
fn camera_and_xmp_turns_preserve_exact_pixels_in_the_dng_default_area() {
    assert!(common::package().is_some());
    let tmp = tempfile::tempdir().unwrap();
    let pkg = Installation::new(tmp.path());
    let folder = tmp.path().join("negatives");
    fs::create_dir(&folder).unwrap();
    let src = folder.join("été.dng");
    let xmp = src.with_extension("xmp");
    let row = || pkg.run(&["project", "open", "negatives"])["photos"][0].clone();
    fs::write(&src, dng::framed_negative(1, true)).unwrap();
    let active = detail(&pkg, &row());
    assert_eq!(active.dimensions(), (148, 112));
    // Coordinates relative to the 128 x 96 default rectangle, which
    // starts at (8,6) in LibRaw's active raster.
    let expected = image::imageops::crop_imm(&active, 8 + 16, 6 + 24, 80, 48).to_image();
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" xmlns:tiff="http://ns.adobe.com/tiff/1.0/"><rdf:Description crs:CropLeft="0.125" crs:CropRight="0.75" crs:CropTop="0.25" crs:CropBottom="0.75"/></rdf:RDF>"#;
    for camera in 1..=8 {
        let bytes = dng::framed_negative(camera, true);
        fs::write(&src, &bytes).unwrap();
        fs::write(&xmp, xml).unwrap();
        let mut oriented = image::DynamicImage::ImageRgb8(expected.clone());
        oriented.apply_orientation(image::metadata::Orientation::from_exif(camera as u8).unwrap());
        let imported = row();
        assert!(
            detail(&pkg, &imported) == oriented.into_rgb8(),
            "EXIF {camera}: {imported}"
        );
        // Force a different output orientation, even on reflected inputs.
        let override_xml = xml.replace("crs:CropLeft=", "tiff:Orientation=\"6\" crs:CropLeft=");
        fs::write(&xmp, &override_xml).unwrap();
        let overridden = row();
        assert!(
            detail(&pkg, &overridden) == image::imageops::rotate90(&expected),
            "EXIF {camera} to portrait: {overridden}"
        );
        assert_eq!(fs::read(&src).unwrap(), bytes);
        assert_eq!(fs::read_to_string(&xmp).unwrap(), override_xml);
    }
}

#[test]
#[ignore = "requires the current packaged LibRaw extension"]
fn catalog_refresh_preserves_raw_framing_if_decoder_becomes_unavailable() {
    assert!(common::package().is_some());
    let tmp = tempfile::tempdir().unwrap();
    let pkg = Installation::new(tmp.path());
    let folder = tmp.path().join("raw");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("image.dng"), dng::framed_negative(6, false)).unwrap();
    rusqlite::Connection::open(tmp.path().join("catalog.lrcat")).unwrap().execute_batch("
        CREATE TABLE AgLibraryRootFolder(id_local INTEGER,absolutePath TEXT);
        INSERT INTO AgLibraryRootFolder VALUES(10,'Z:/Missing/');
        CREATE TABLE AgLibraryFolder(id_local INTEGER,rootFolder INTEGER,pathFromRoot TEXT);
        INSERT INTO AgLibraryFolder VALUES(1,10,'');
        CREATE TABLE AgLibraryFile(id_local INTEGER,folder INTEGER,baseName TEXT,extension TEXT);
        INSERT INTO AgLibraryFile VALUES(2,1,'image','dng');
        CREATE TABLE Adobe_images(id_local INTEGER,rootFile INTEGER,orientation TEXT);
        INSERT INTO Adobe_images VALUES(3,2,'BA');
        CREATE TABLE Adobe_imageDevelopSettings(id_local INTEGER,image INTEGER,text TEXT);
        INSERT INTO Adobe_imageDevelopSettings VALUES(4,3,'s={Exposure2012=0.5,CropLeft=0.2,CropTop=0.25,CropRight=0.7,CropBottom=0.75,CropAngle=4.0}');
    ").unwrap();
    let args = [
        "project",
        "migrate",
        "catalog.lrcat",
        "New",
        "--root",
        "10=raw",
        "--no-installed",
    ];
    let plan = pkg.run(&args);
    let mut copy = args.to_vec();
    copy.extend(["--write", "--expect", plan["plan"].as_str().unwrap()]);
    let unavailable = |args: &[&str]| {
        pkg.command()
            .env("KEHPT_LIBRAW", tmp.path().join("missing-library"))
            .args(args)
            .output()
            .unwrap()
    };
    let stale = unavailable(&copy);
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("Migration changed"));
    assert!(!tmp.path().join("New").exists());
    pkg.run(&copy);
    let read = || pkg.run(&["project", "open", "New"])["photos"].clone();
    let first = read();
    let settings = &first[0]["settings"];
    assert_eq!(settings["rotation"], json!([1, 400, true]));
    assert!(settings["crop"].is_array());
    let mut refresh = args.to_vec();
    refresh.extend(["--refresh", "--write"]);
    for _ in 0..2 {
        let out = unavailable(&refresh);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let rows = read();
        assert_eq!(rows.as_array().unwrap().len(), 2);
        assert_eq!(&rows[0]["settings"], settings);
        assert_eq!(rows[1]["settings"], json!({"exposure":0.5}));
        assert!(rows[1]["skipped"]
            .to_string()
            .contains("RAW framing unavailable"));
    }
}
