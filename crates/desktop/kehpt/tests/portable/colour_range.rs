use super::*;

#[test]
fn picker_samples_ungraded_local_input_and_validates_the_original() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    fs::create_dir(d.join("photos")).unwrap();
    let file = d.join("photos/picker.tif");
    let mut im = image::RgbImage::from_fn(180, 80, |x, _| {
        image::Rgb(if x < 90 {
            [170u8, 45, 24]
        } else {
            [33, 64, 154]
        })
    });
    im.put_pixel(45, 40, image::Rgb([255; 3]));
    im.save(&file).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    let sample = |v: &Value, x: &str, y: &str| {
        invoke(d, &["colour", "photos", x, y], Some(v), true)["rgb"].clone()
    };
    assert_eq!(sample(&row, "0.25", "0.5"), json!([170, 45, 24]));
    assert_eq!(sample(&row, "1", "1"), json!([33, 64, 154]));
    assert_eq!(row, open());
    row["settings"] = json!({"look":"mono","exposure":1., "spots":[{"mode":"clone","x":0.25,"y":0.5,"source_x":0.75,"source_y":0.5,"radius":0.08,"opacity":1.}]});
    assert_eq!(sample(&row, "0.25", "0.5"), json!([33, 64, 154]));
    assert_eq!(sample(&row, "0", "0"), json!([170, 45, 24]));
    row["settings"] = json!({"linear":{"gains":[1.,1.,1.]},"exposure":-1.});
    let detail = pixels(d, &row, "detail", &[]);
    let rgb = sample(&row, "0", "0");
    assert_eq!(rgb, json!(&detail[12..15]));
    assert!(rgb[0].as_u64().unwrap() < 170);
    for coordinate in ["1.1", "NaN", "inf"] {
        invoke(d, &["colour", "photos", coordinate, "0"], Some(&row), false);
    }
    row["source"] = json!("0".repeat(64));
    invoke(d, &["colour", "photos", "0", "0"], Some(&row), false);
    let mut stale = open();
    stale["stamp"] = json!([0, 0]);
    invoke(d, &["colour", "photos", "0", "0"], Some(&stale), false);
    assert!(!file.with_extension("tif.kehpt.json").exists());
}

#[test]
fn colour_masks_reopen_overlay_and_bind_proofs_to_the_selected_swatches() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path();
    fs::create_dir(d.join("photos")).unwrap();
    let file = d.join("photos/bands.tif");
    image::RgbImage::from_fn(192, 64, |x, _| {
        image::Rgb([[155u8, 33, 44], [40, 160, 60], [30, 50, 150]][(x / 64) as usize])
    })
    .save(&file)
    .unwrap();
    let before = fs::read(&file).unwrap();
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut row = open();
    let samples = ["0.1", "0.9"]
        .map(|x| invoke(d, &["colour", "photos", x, "0.5"], Some(&row), true)["rgb"].clone());
    row["settings"] = json!({"gradients":[{"shape":"colour","colour":{"samples":samples,"tolerance":8,"fade":8},
        "invert":false,"saturation":-100,"exposure":0.,"feather":55}]});
    invoke(d, &["save", "photos"], Some(&row), true);
    let mut saved = open();
    assert_eq!(saved["settings"], row["settings"]);
    let check = |im: &image::RgbImage| {
        let sample = |i| im[(im.width() / 6 * i, im.height() / 2)].0;
        for [r, g, b] in [sample(1), sample(5)] {
            assert!(r.abs_diff(g) < 4 && g.abs_diff(b) < 4);
        }
        let [r, g, b] = sample(3);
        assert!(g > r + 70 && g > b + 70);
    };
    check(&preview(d, &saved, &[]));
    let detail = pixels(d, &saved, "detail", &[]);
    let overlay = pixels(d, &saved, "detail", &["--overlay", "0"]);
    assert_ne!(overlay[12], detail[12]);
    assert_eq!(&overlay[204..396], &detail[204..396]);
    invoke(d, &["export", "photos", "bands.jpg"], Some(&saved), true);
    check(&image::open(d.join("bands.jpg")).unwrap().into_rgb8());
    let args = [
        "deliver", "photos", "Gallery", "--all", "--proof", "Swatches",
    ];
    let plan = invoke(d, &args, None, true);
    let result = write_batch(d, &args, None, &plan, true);
    check(
        &image::open(d.join("Gallery/photo-000001.jpg"))
            .unwrap()
            .into_rgb8(),
    );
    fs::write(
        d.join("return.json"),
        json!({"gallery_id":result["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let review = ["deliver", "photos", "Final", "--favourites", "return.json"];
    assert_eq!(invoke(d, &review, None, true)["changed"], json!([]));
    saved["settings"]["gradients"][0]["colour"]["samples"] = json!([samples[0]]);
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(
        invoke(d, &review, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(fs::read(file).unwrap(), before);
}
