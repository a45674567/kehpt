//! Studio's file contract including HDR headroom and non-destructive publication.
use image::{ImageBuffer, Rgb, Rgb32FImage};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn invoke(dir: &Path, args: &[&str], ok: bool) -> Output {
    let result = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .arg("studio")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert_eq!(
        result.status.success(),
        ok,
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

fn fixture(path: &Path) {
    let image = ImageBuffer::from_fn(350, 513, |x, y| {
        Rgb([(x * 133 + y * 21) as u16, 32768, 65535])
    });
    image.save(path).unwrap();
}

#[test]
fn detail_matches_full_frame_and_preserves_precision() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let source = dir.join("photo.tif");
    fixture(&source);
    let bytes = fs::read(&source).unwrap();
    invoke(
        dir,
        &[
            "develop",
            "--output",
            "full.tif",
            "--detail=0.41",
            "photo.tif",
        ],
        true,
    );
    let full = image::open(dir.join("full.tif")).unwrap().into_rgb16();
    assert!(
        full.pixels()
            .take(350)
            .map(|p| p[0])
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 300
    );
    invoke(
        dir,
        &[
            "develop",
            "--preview",
            "--patch=50,50",
            "--output",
            "detail.png",
            "--detail=0.41",
            "photo.tif",
        ],
        true,
    );
    let crop = image::open(dir.join("detail.png")).unwrap().into_rgb8();
    assert_eq!(crop.dimensions(), (192, 192));
    for (x, y, p) in crop.enumerate_pixels() {
        let expected = full
            .get_pixel(x + 79, y + 161)
            .0
            .map(|v| ((u32::from(v) + 128) / 257) as u8);
        assert_eq!(p.0, expected);
    }
    for args in [
        &["develop", "--output", "photo.tif", "photo.tif"][..],
        &[
            "develop",
            "--output",
            "unused.tif",
            "--patch=50,50",
            "photo.tif",
        ],
        &[
            "develop",
            "--exposure=NaN",
            "--output",
            "unused.tif",
            "photo.tif",
        ],
        &["hdr", "--output", "unused.tif", "photo.tif", "full.tif"],
        &[
            "develop",
            "--output",
            "unused.tif",
            "--detail=2",
            "photo.tif",
        ],
    ] {
        invoke(dir, args, false);
    }
    assert_eq!(fs::read(source).unwrap(), bytes);
    assert!(!dir.join("unused.tif").exists());
}

#[test]
fn radiance_and_source_hashes_survive_float_export() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for (name, value) in [("dark.tif", 48192u16), ("bright.tif", 65535)] {
        ImageBuffer::from_pixel(64, 64, Rgb([value; 3]))
            .save(dir.join(name))
            .unwrap();
    }
    invoke(
        dir,
        &[
            "hdr",
            "--ev=-2,0",
            "-o",
            "unknown.tif",
            "dark.tif",
            "bright.tif",
        ],
        false,
    );
    assert!(!dir.join("unknown.tif").exists());
    let result = invoke(
        dir,
        &[
            "hdr",
            "--assume-aligned",
            "--ev=-2,0",
            "--float",
            "-o",
            "new.tif",
            "dark.tif",
            "bright.tif",
        ],
        true,
    );
    let body: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(body["source_sha256"].as_array().unwrap().len(), 2);
    let mut decoder =
        tiff::decoder::Decoder::new(fs::File::open(dir.join("new.tif")).unwrap()).unwrap();
    let tag = decoder
        .get_tag_ascii_string(tiff::tags::Tag::ImageDescription)
        .unwrap();
    let description: serde_json::Value = serde_json::from_str(&tag).unwrap();
    assert_eq!(body["source_sha256"], description["source_sha256"]);
    assert!(!tag.contains("dark.tif"));
    let linear = image::open(dir.join("new.tif")).unwrap().into_rgb32f();
    assert!(linear.get_pixel(0, 0)[1] > 1.9);
    invoke(
        dir,
        &["develop", "--float", "-o", "again.tif", "new.tif"],
        true,
    );
    assert_eq!(
        linear,
        image::open(dir.join("again.tif")).unwrap().into_rgb32f()
    );
    invoke(
        dir,
        &[
            "fusion",
            "--assume-aligned",
            "--ev=-2,0",
            "-o",
            "fusion.tif",
            "dark.tif",
            "bright.tif",
        ],
        true,
    );
}

#[test]
fn dated_linear_tiffs_keep_hdr_samples_but_different_curves_are_converted() {
    use tiff::{encoder::colortype::RGB32Float, encoder::TiffEncoder, tags::Tag};

    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let render = |name: &str, gamma: f32, blue: f32| {
        let mut profile = moxcms::ColorProfile::new_srgb();
        profile.cicp = None;
        profile.red_trc = Some(moxcms::curve_from_gamma(gamma));
        profile.green_trc = profile.red_trc.clone();
        profile.blue_trc = profile.red_trc.clone();
        let mut bytes = profile.encode().unwrap();
        // Force 2000-01-01 UTC without depending on a delay between processes.
        bytes[24..36].copy_from_slice(&[7, 208, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
        let input = format!("{name}-input.tif");
        let output = format!("{name}-output.tif");
        {
            let file = fs::File::create(dir.join(&input)).unwrap();
            let mut tiff = TiffEncoder::new(file).unwrap();
            let mut frame = tiff.new_image::<RGB32Float>(1, 1).unwrap();
            frame
                .encoder()
                .write_tag(Tag::IccProfile, bytes.as_slice())
                .unwrap();
            frame.write_data(&[0.5, 0.125, blue]).unwrap();
        }
        invoke(dir, &["develop", "--float", "-o", &output, &input], true);
        image::open(dir.join(output))
            .unwrap()
            .into_rgb32f()
            .get_pixel(0, 0)
            .0
    };

    assert_eq!(render("linear", 1.0, 2.25), [0.5, 0.125, 2.25]);
    let converted = render("gamma", 2.0, 0.25);
    assert!((converted[0] - 0.25).abs() < 0.001);
    assert!((converted[1] - 0.015625).abs() < 0.001);
}

#[test]
fn cancelled_job_publishes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fixture(&dir.join("photo.tif"));
    fs::write(dir.join("stop"), []).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .args(["studio", "develop", "-o", "output.tif", "photo.tif"])
        .current_dir(dir)
        .env("KEHPT_STUDIO_CANCEL", dir.join("stop"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!dir.join("output.tif").exists());
}

#[test]
#[ignore = "requires a WebGPU compute adapter"]
fn compute_and_cpu_agree_over_stripe_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let image = ImageBuffer::from_fn(350, 513, |x, y| {
        Rgb([15000 + ((x * 86 + y * 23) % 45000) as u16, 32768, 41578])
    });
    image.save(dir.join("photo.tif")).unwrap();
    let load = |path: &str| -> Rgb32FImage { image::open(dir.join(path)).unwrap().into_rgb32f() };
    for (name, gpu) in [("gpu.tif", true), ("cpu.tif", false)] {
        let mut args = vec![
            "develop",
            "--detail=0.74",
            "--neutral=25,75",
            "--exposure=1.25",
            "--float",
            "-o",
            name,
            "photo.tif",
        ];
        if gpu {
            args.push("--gpu");
        }
        invoke(dir, &args, true);
    }
    let (cpu, gpu) = (load("cpu.tif"), load("gpu.tif"));
    for (a, b) in cpu.as_raw().iter().zip(gpu.as_raw()) {
        assert!((a - b).abs() < 0.00001);
    }
}

#[test]
fn neutral_sample_is_taken_from_original_even_outside_the_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let source = ImageBuffer::from_fn(1450, 400, |x, y| {
        if x == 0 && y == 0 {
            Rgb([65535u16; 3]) // Hot pixel inside the grey sample.
        } else if !(10..=1100).contains(&x) {
            Rgb([36000, 32000, 26000])
        } else {
            Rgb([0; 3])
        }
    });
    source.save(dir.join("src.tif")).unwrap();
    let info = |args: &[&str]| -> serde_json::Value {
        serde_json::from_slice(&invoke(dir, args, true).stdout).unwrap()
    };
    let full = info(&[
        "develop",
        "--neutral=0,0",
        "--float",
        "-o",
        "full.tif",
        "src.tif",
    ]);
    let preview = info(&[
        "develop",
        "--neutral=0,0",
        "--preview",
        "--patch=100,50",
        "--patch-size=384",
        "-o",
        "detail.png",
        "src.tif",
    ]);
    assert_eq!(preview["white_balance_rgb"], full["white_balance_rgb"]);
    assert_eq!(full["neutral"], serde_json::json!([0.0, 0.0]));
    let result = image::open(dir.join("full.tif")).unwrap().into_rgb32f();
    let [r, g, b] = result.get_pixel(1400, 200).0;
    assert!((r - g).abs() < 1e-6 && (g - b).abs() < 1e-6);
    assert!((0.19..0.23).contains(&r));
    let detail = image::open(dir.join("detail.png")).unwrap().into_rgb8();
    assert_eq!(detail.dimensions(), (384, 384));
    let [r, g, b] = detail.get_pixel(340, 180).0;
    assert!(r == g && g == b && r > 100);
    for bad in [
        "--neutral=50,50",
        "--neutral=100,101",
        "--neutral=NaN,0",
        "--neutral=10",
        "--strength=0.5",
        "--patch-size=384",
    ] {
        invoke(dir, &["develop", bad, "-o", "bad.tif", "src.tif"], false);
    }
    assert!(!dir.join("bad.tif").exists());
}

#[test]
fn strength_zero_never_loads_or_attributes_a_model() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fixture(&dir.join("src.tif"));
    let output = invoke(
        dir,
        &[
            "upscale",
            "--model=missing.onnx",
            "--strength=0",
            "--preview",
            "--patch=50,50",
            "--patch-size=64",
            "-o",
            "proof.png",
            "src.tif",
        ],
        true,
    );
    let recipe: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(recipe.get("model_sha256").is_none());
    assert_eq!(recipe["strength"], 0.0);
    assert_eq!(
        image::image_dimensions(dir.join("proof.png")).unwrap(),
        (128, 128)
    );
    let clipped = invoke(
        dir,
        &["develop", "--neutral=50,50", "-o", "bad.tif", "src.tif"],
        false,
    );
    assert!(String::from_utf8_lossy(&clipped.stderr).contains("clipped highlights"));
    for bad in ["--strength=NaN", "--strength=1.5"] {
        let err = invoke(dir, &["enhance", bad, "-o", "bad.tif", "src.tif"], false);
        assert!(String::from_utf8_lossy(&err.stderr).contains("strength"));
    }
    assert!(!dir.join("bad.tif").exists());
}

// Studio recipes never supply paths. The command must only touch files
// explicitly selected by the caller and resolve them in capture order.
fn reopen(dir: &Path, args: &[&str], ok: bool) -> serde_json::Value {
    let result = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .arg("merge-recipe")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert_eq!(
        result.status.success(),
        ok,
        "{args:?} {}",
        String::from_utf8_lossy(&result.stderr)
    );
    if ok {
        serde_json::from_slice(&result.stdout).unwrap()
    } else {
        serde_json::Value::Null
    }
}

#[test]
fn reopened_merge_matches_renamed_originals_and_reproduces_pixels() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for (name, value) in [("dark.tif", 48192u16), ("bright.tif", 65535)] {
        ImageBuffer::from_pixel(64, 64, Rgb([value; 3]))
            .save(dir.join(name))
            .unwrap();
    }
    invoke(
        dir,
        &[
            "hdr",
            "--ev=-2,0",
            "--float",
            "--assume-aligned",
            "--detail=0.45",
            "--exposure=-0.7",
            "-o",
            "master.tif",
            "dark.tif",
            "bright.tif",
        ],
        true,
    );
    let original = fs::read(dir.join("master.tif")).unwrap();
    let report = reopen(dir, &["master.tif"], true);
    assert!(report.get("input_order").is_none());
    assert!(!report.to_string().contains(".tif"));
    assert_eq!(report["registration"][0]["reference_frame"], 2);
    assert_eq!(report["registration"][0]["exposure_ratio"], 0.25);
    let expected = format!(
        "--expect-sources={},{}",
        report["source_sha256"][0].as_str().unwrap(),
        report["source_sha256"][1].as_str().unwrap()
    );
    fs::rename(dir.join("dark.tif"), dir.join("new name.tif")).unwrap();
    let recovered = reopen(
        dir,
        &["--", "master.tif", "bright.tif", "new name.tif"],
        true,
    );
    assert_eq!(recovered["input_order"], serde_json::json!([2, 1]));
    reopen(dir, &["master.tif", "bright.tif", "bright.tif"], false);
    reopen(dir, &["master.tif", "new name.tif"], false);
    reopen(dir, &["master.tif", "-o", "no-files.tif"], false);
    reopen(
        dir,
        &[
            "master.tif",
            "-o",
            "master.tif",
            "new name.tif",
            "bright.tif",
        ],
        false,
    );
    reopen(
        dir,
        &[
            "master.tif",
            "-o",
            "another.tif",
            "bright.tif",
            "new name.tif",
        ],
        true,
    );
    assert_eq!(reopen(dir, &["another.tif"], true), report);
    assert_eq!(
        image::open(dir.join("master.tif")).unwrap().into_rgb32f(),
        image::open(dir.join("another.tif")).unwrap().into_rgb32f()
    );
    ImageBuffer::from_pixel(64, 64, Rgb([48193u16; 3]))
        .save(dir.join("new name.tif"))
        .unwrap();
    reopen(
        dir,
        &[
            "master.tif",
            "-o",
            "wrong.tif",
            "bright.tif",
            "new name.tif",
        ],
        false,
    );
    let error = invoke(
        dir,
        &[
            "hdr",
            "--ev=-2,0",
            "--assume-aligned",
            &expected,
            "-o",
            "stale.tif",
            "new name.tif",
            "bright.tif",
        ],
        false,
    );
    assert!(String::from_utf8_lossy(&error.stderr).contains("changed since matching"));
    for name in ["no-files.tif", "wrong.tif", "stale.tif"] {
        assert!(!dir.join(name).exists());
    }
    assert_eq!(fs::read(dir.join("master.tif")).unwrap(), original);
}

fn verify_corner_preview(dir: &Path, mode: &str, output: &str, sources: &[&str]) {
    let crop_name = format!("{mode}-patch.png");
    let mut args = vec![
        mode,
        "--preview",
        "--patch=100,0",
        "--patch-size=64",
        "-o",
        &crop_name,
    ];
    args.extend_from_slice(sources);
    let preview = invoke(dir, &args, true);
    let info: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert!(info["registration"][0].get("marks").is_none());
    let full = image::open(dir.join(output)).unwrap().into_rgb16();
    let crop = image::open(dir.join(crop_name)).unwrap().into_rgb8();
    assert_eq!(crop.dimensions(), (64, 64));
    for (x, y, pixel) in crop.enumerate_pixels() {
        let expected = full[(full.width() - 64 + x, y)]
            .0
            .map(|v| ((u32::from(v) + 128) / 257) as u8);
        assert_eq!(pixel.0, expected, "{mode} at {x},{y}");
    }
}

#[test]
fn merge_preview_marks_local_motion_and_inspects_native_output_pixels() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for (index, shifted) in [true, false].into_iter().enumerate() {
        ImageBuffer::from_fn(1240, 96, |x, y| {
            let source = if shifted && (450..800).contains(&x) {
                x + 2
            } else {
                x
            };
            let n = source.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
            let n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
            Rgb([(n >> 17) as u16 + 14000; 3])
        })
        .save(dir.join(format!("{index}.tif")))
        .unwrap();
    }
    let sources = [
        "--ev=-0.1,0",
        "--assume-aligned",
        "--detail=0.45",
        "0.tif",
        "1.tif",
    ];
    let mut fit = vec!["hdr", "--preview", "-o", "fit.png"];
    fit.extend(sources);
    let preview = invoke(dir, &fit, true);
    let info: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    assert_eq!(info["width"], 1200);
    let pair = &info["registration"][0];
    assert_eq!(pair["reference_frame"], 2);
    assert_eq!(pair["frame"], 1);
    let marks = pair["marks"].as_array().unwrap();
    assert!(!marks.is_empty());
    assert!(marks
        .iter()
        .all(|m| (0.35..0.66).contains(&m["x"].as_f64().unwrap())));
    assert!(marks.iter().any(|m| m["kind"] == "shifted"));
    let mut save = vec!["hdr", "-o", "hdr.tif"];
    save.extend(sources);
    invoke(dir, &save, true);
    let saved = reopen(dir, &["hdr.tif"], true);
    assert_eq!(saved["width"], 1240);
    assert!(saved["registration"][0].get("marks").is_none());
    assert!(saved["registration"][0].get("samples").is_none());
    verify_corner_preview(dir, "hdr", "hdr.tif", &sources);
    invoke(
        dir,
        &[
            "hdr",
            "--preview",
            "--patch=101,0",
            "-o",
            "bad.png",
            "0.tif",
            "1.tif",
        ],
        false,
    );
    assert!(!dir.join("bad.png").exists());
}

#[test]
fn all_merge_modes_reopen_and_keep_frame_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (index, offset) in [0u32, 79].into_iter().enumerate() {
        ImageBuffer::from_fn(160, 96, |x, y| {
            let n = (x + offset).wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
            let n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
            Rgb([(n >> 17) as u16 + 14000; 3])
        })
        .save(root.join(format!("{index}.tif")))
        .unwrap();
    }
    for mode in ["fusion", "focus", "panorama"] {
        let out = format!("{mode}.tif");
        let second = if mode == "panorama" { "1.tif" } else { "0.tif" };
        invoke(root, &[mode, "-o", &out, "0.tif", second], true);
        verify_corner_preview(root, mode, &out, &["0.tif", second]);
        let report = reopen(root, &[&out, second, "0.tif"], true);
        assert_eq!(report["mode"], mode);
        if mode == "panorama" {
            assert_eq!(report["input_order"], serde_json::json!([2, 1]));
            assert_eq!(
                report["registration"][0]["output_origin"],
                serde_json::json!([79, 0])
            );
        } else {
            assert_eq!(report["input_order"], serde_json::json!([1, 2]));
            assert_eq!(
                report["registration"][0]["offset"],
                serde_json::json!([0, 0])
            );
        }
        let copy = format!("copy-{mode}.tif");
        reopen(root, &[&out, "-o", &copy, second, "0.tif"], true);
        assert_eq!(
            image::open(root.join(copy)).unwrap().into_rgb16(),
            image::open(root.join(out)).unwrap().into_rgb16()
        );
    }
}

#[test]
fn invalid_or_unrelated_descriptions_never_trigger_work() {
    use tiff::{
        encoder::{colortype::RGB16, TiffEncoder},
        tags::Tag,
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let saved = serde_json::json!({"engine":"Kehpt Studio","version":"0.5.0","mode":"focus",
        "source_sha256":["a".repeat(64),"b".repeat(64)],"width":1,"height":1,"float":false,
        "filmic":false,"ev":[],"detail":0.1,"exposure":0.0,"model":"unknown.onnx",
        "inputs":["never-open-me.dng"],"output":"never.tif"});
    for (key, value) in [
        ("mode", serde_json::json!("enhance")),
        ("width", serde_json::json!(3)),
        ("detail", serde_json::json!(2.0)),
        ("source_sha256", serde_json::json!(["bad", "hash"])),
        ("version", serde_json::json!("0.5.0")),
    ] {
        let mut recipe = saved.clone();
        recipe[key] = value;
        {
            let file = fs::File::create(root.join("recipe.tif")).unwrap();
            let mut enc = TiffEncoder::new(file).unwrap();
            let mut frame = enc.new_image::<RGB16>(1, 1).unwrap();
            frame
                .encoder()
                .write_tag(Tag::ImageDescription, recipe.to_string().as_str())
                .unwrap();
            frame.write_data(&[0u16; 3]).unwrap();
        }
        let report = reopen(root, &["recipe.tif"], key == "version");
        for field in ["model", "inputs", "output"] {
            assert!(report.get(field).is_none());
        }
        assert!(!root.join("never.tif").exists());
    }
}
