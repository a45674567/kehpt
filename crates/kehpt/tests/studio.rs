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
    let result = invoke(
        dir,
        &[
            "hdr",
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
    fixture(&dir.join("photo.tif"));
    let load = |path: &str| -> Rgb32FImage { image::open(dir.join(path)).unwrap().into_rgb32f() };
    for (name, gpu) in [("gpu.tif", true), ("cpu.tif", false)] {
        let mut args = vec![
            "develop",
            "--detail=0.74",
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
