//! Simulate an orange-masked strip with known linear light values. Write
//! 16-bit sRGB to exercise decoding separately from the density conversion.
use super::*;

const BASE: [f64; 3] = [0.8, 0.42, 0.16];

fn strip(dir: &Path) -> Value {
    fs::create_dir(dir.join("photos")).unwrap();
    let scan = image::ImageBuffer::from_fn(512, 128, |x, y| {
        let light = match x / 64 {
            0 if x == 32 && y == 64 => [1.; 3], // dust on the sample
            0 => [0.; 3],
            1 => [0.18; 3],
            2 => [0.72, 0.33, 0.08],
            3 => [1.; 3],
            4 => [(x % 2) as f64; 3],
            5 => return image::Rgb([0u16; 3]),
            6 => return image::Rgb([65535u16; 3]),
            _ => [0.5; 3],
        };
        let codes = std::array::from_fn(|i| {
            let exposure = 1. + light[i] * (2_f64.powf(4. / 0.65) - 1.);
            let transmission = BASE[i] * exposure.powf(-0.65);
            let srgb = 1.055 * transmission.powf(1. / 2.4) - 0.055;
            (65535. * srgb).round() as u16
        });
        image::Rgb(codes)
    });
    scan.save(dir.join("photos/roll.tif")).unwrap();
    invoke(dir, &["open", "photos"], None, true)["photos"][0].clone()
}

fn sample(d: &Path, row: &Value) -> Value {
    let result = invoke(
        d,
        &["film-base", "photos", "0.0625", "0.5"],
        Some(row),
        true,
    );
    for (i, value) in BASE.iter().enumerate() {
        assert!((result["base"][i].as_f64().unwrap() - value).abs() < 0.00003);
    }
    result
}

#[test]
fn positive_matches_known_light_across_preview_sampling_and_full_resolution() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = strip(d);
    let original = fs::read(d.join("photos/roll.tif")).unwrap();
    let base = sample(d, &row);
    row["settings"] = json!({"linear":{"negative":base}});
    let gains = invoke(d, &["neutral", "photos", "0.1875", "0.5"], Some(&row), true);
    for g in gains["gains"].as_array().unwrap() {
        assert!((g.as_f64().unwrap() - 1.).abs() < 0.001);
    }
    let display = preview(d, &row, &[]);
    // The 1-pixel black/white pattern must average in the positive image.
    for (x, expected) in [(6, 0u8), (24, 118), (56, 255), (72, 188), (88, 255)] {
        assert!(
            display[(x, 16)].0.iter().all(|v| v.abs_diff(expected) <= 4),
            "{x}: {:?}",
            display[(x, 16)]
        );
    }
    let before = pixels(d, &row, "detail", &[]);
    invoke(
        d,
        &["working-tiff", "photos", "positive.tif", "--float"],
        Some(&row),
        true,
    );
    let output = image::open(d.join("positive.tif")).unwrap().into_rgb32f();
    assert_eq!(output.dimensions(), (512, 128));
    for (x, expected) in [
        (25, [0.; 3]),
        (96, [0.18; 3]),
        (160, [0.72, 0.33, 0.08]),
        (224, [1.; 3]),
        (350, [1.; 3]),
        (420, [0.; 3]),
    ] {
        for (v, target) in output[(x, 64)].0.into_iter().zip(expected) {
            assert!((v - target).abs() < 0.0005, "{x} {v} {target}");
        }
    }
    // Resampling always reads the negative, even with strong adjustments.
    row["settings"]["exposure"] = json!(1.0);
    row["settings"]["linear"]["negative"]["range"] = json!(5.);
    assert_eq!(sample(d, &row), base);
    let darker = preview(d, &row, &[]);
    assert!(darker[(24, 16)][0] < display[(24, 16)][0]);
    row["settings"]["linear"]["negative"]["gamma"] = json!(1.3);
    assert!(preview(d, &row, &[])[(24, 16)][0] > darker[(24, 16)][0]);
    row["settings"] = json!({"linear":{"negative":base}});
    invoke(d, &["save", "photos"], Some(&row), true);
    let saved = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    assert_eq!(before, pixels(d, &saved, "detail", &[]));
    assert_eq!(fs::read(d.join("photos/roll.tif")).unwrap(), original);
}

#[test]
fn disabled_conversion_keeps_controls_and_existing_proof_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = strip(d);
    let base = sample(d, &row);
    row["settings"] = json!({"linear":{}});
    invoke(d, &["save", "photos"], Some(&row), true);
    let args = [
        "deliver", "photos", "Gallery", "--all", "--proof", "Negative",
    ];
    let plan = invoke(d, &args, None, true);
    let proof = write_batch(d, &args, None, &plan, true);
    fs::write(
        d.join("client.json"),
        json!({"gallery_id":proof["gallery"],"favourites":["photo-000001.jpg"]}).to_string(),
    )
    .unwrap();
    let check = ["deliver", "photos", "Final", "--favourites", "client.json"];
    let open = || invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let mut saved = open();
    let before = pixels(d, &saved, "detail", &[]);
    saved["settings"]["linear"]["negative"] = base.clone();
    saved["settings"]["linear"]["negative"]["enabled"] = json!(false);
    invoke(d, &["save", "photos"], Some(&saved), true);
    let mut saved = open();
    assert_eq!(
        saved["settings"]["linear"]["negative"]["base"],
        base["base"]
    );
    assert_eq!(before, pixels(d, &saved, "detail", &[]));
    assert_eq!(invoke(d, &check, None, true)["changed"], json!([]));
    saved["settings"]["linear"]["negative"]["enabled"] = json!(true);
    invoke(d, &["save", "photos"], Some(&saved), true);
    assert_eq!(
        invoke(d, &check, None, true)["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn reject_bad_base_samples_unsafe_recipes_and_stale_files() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    let mut row = strip(d);
    for x in ["0.5625", "0.6875", "0.8125", "1.1", "NaN"] {
        invoke(d, &["film-base", "photos", x, "0.5"], Some(&row), false);
    }
    for invalid in [
        Value::Null,
        json!({}),
        json!({"base":[0.,0.5,0.2]}),
        json!({"base":[1.,0.5,0.2]}),
        json!({"base":BASE,"range":11}),
        json!({"base":BASE,"gamma":0,"enabled":false}),
        json!({"base":BASE,"profile":"unsupported"}),
    ] {
        row["settings"] = json!({"linear":{"negative":invalid}});
        invoke(d, &["save", "photos"], Some(&row), false);
    }
    assert!(!d.join("photos/roll.tif.kehpt.json").exists());
    row["settings"] = json!({});
    row["source"] = json!("0".repeat(64));
    invoke(
        d,
        &["film-base", "photos", "0.0625", "0.5"],
        Some(&row),
        false,
    );
}
