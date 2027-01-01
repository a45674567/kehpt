use super::*;

// Project rays into an infinite stationary chart using Rodrigues' formula.
// This fixture never calls the exporter's quaternion or projection code.
fn chart(t: &Path, axis: [f64; 3], vfr: bool) {
    let [a, b, c] = axis;
    let omega = 4. * std::f64::consts::PI;
    let angle = 0.04;
    let mut log = String::from(
        "GYROFLOW IMU LOG\nversion,1.3\norientation,Yzx\ntscale,0.001\ngscale,1\nt,gx,gy,gz\n",
    );
    for ms in (0..=2250).step_by(5) {
        let rate = angle * omega * (omega * (ms as f64 - 125.) / 1000.).cos();
        // Signed permutation Yzx, expressed in the GCSV right/up/back convention.
        log.push_str(&format!("{ms},{},{},{}\n", rate * c, rate * a, rate * b));
    }
    fs::write(t.join("sensor.gcsv"), log).unwrap();
    let mut frames = Vec::with_capacity(320 * 240 * 48);
    for n in 0..48 {
        let (s, k) = (angle * (omega * n as f64 / 24.).sin()).sin_cos();
        for j in 0..240 {
            let y = (j as f64 - 119.5) / 160.;
            for i in 0..320 {
                let x = (i as f64 - 159.5) / 160.;
                let d = (1. - k) * (a * x + b * y + c);
                let u = k * x + s * (b - c * y) + a * d;
                let v = k * y + s * (c * x - a) + b * d;
                let z = k + s * (a * y - b * x) + c * d;
                frames.push(
                    (138. + 46. * (38. * u / z).sin() + 44. * (48. * v / z).cos()).round() as u8,
                );
            }
        }
    }
    fs::write(t.join("chart.gray"), frames).unwrap();
    ffmpeg(
        t,
        &[
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "-s",
            "320x240",
            "-framerate",
            "24",
            "-i",
            "chart.gray",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=2",
            "-vf",
            if vfr {
                "select='not(eq(mod(n,5),1))'"
            } else {
                "null"
            },
            "-fps_mode",
            "passthrough",
            "-c:v",
            "libx264",
            "-crf",
            "12",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "take.mp4",
        ],
    );
}

#[test]
#[ignore = "requires FFmpeg 6.1+ with perspective, libx264 and AAC, plus FFprobe"]
fn three_axis_chart_recovers_pitch_yaw_and_combined_rotation_with_sound() {
    for (name, axis, vfr) in [
        ("pitch", [1., 0., 0.], false),
        ("yaw", [0., 1., 0.], true),
        ("mixed", [0.48, -0.64, 0.60], true),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        chart(t, axis, vfr);
        let source = fs::read(t.join("take.mp4")).unwrap();
        let log = fs::read(t.join("sensor.gcsv")).unwrap();
        let export = |dest: &str, options: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_kehpt"))
                .current_dir(t)
                .args([
                    "video",
                    "take.mp4",
                    dest,
                    "--gyro",
                    "sensor.gcsv",
                    "--gyro-offset-ms",
                    "125",
                ])
                .args(options)
                .output()
                .unwrap()
        };
        let out = export("review", &["--gyro-hfov", "90"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(t.join("review/manifest.json")).unwrap()).unwrap();
        let gyro = &manifest["gyro"];
        assert_eq!(gyro["axis"], "three-axis");
        assert_eq!(gyro["renderer"], "perspective");
        assert_eq!(gyro["orientation"], "Yzx");
        assert_eq!(gyro["horizontal_fov"], 90.);
        assert_eq!(gyro["crop_fraction"], result["gyro_crop_fraction"]);
        assert_eq!(gyro["output_horizontal_fov"], result["gyro_output_hfov"]);
        assert!((0.0..=0.25).contains(&gyro["crop_fraction"].as_f64().unwrap()));
        assert_eq!(manifest["video"]["audio"], true);
        assert_eq!(manifest["video"]["width"], 320);
        assert_eq!(manifest["video"]["height"], 240);
        let count = if vfr { 38 } else { 48 };
        let before = frame_difference(t, "take.mp4", count);
        let after = frame_difference(t, "review/video.mp4", count);
        println!(
            "{name} frame difference {before:.3} -> {after:.3}, crop {}",
            gyro["crop_fraction"]
        );
        assert!(after < before * 0.35);
        let pixels = ffmpeg(
            t,
            &[
                "-i",
                "review/video.mp4",
                "-an",
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "-",
            ],
        );
        assert!(pixels.iter().all(|p| *p > 15), "black edge");
        if name == "pitch" {
            for args in [
                &[][..],
                &["--gyro-hfov", "nan"],
                &["--gyro-hfov", "15"],
                &["--gyro-hfov", "121"],
            ] {
                assert!(!export("bad", args).status.success(), "{args:?}");
                assert!(!t.join("bad").exists());
            }
        }
        assert_eq!(fs::read(t.join("take.mp4")).unwrap(), source);
        assert_eq!(fs::read(t.join("sensor.gcsv")).unwrap(), log);
        assert_eq!(fs::read_dir(t.join("review")).unwrap().count(), 2);
    }
}

#[test]
#[ignore = "requires FFmpeg 6.1+ with perspective, v360, sendcmd, libx264 and FFprobe"]
fn short_script_and_long_command_stream_keep_the_same_framing() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let mut log = String::from(
        "GYROFLOW IMU LOG\nversion,1.3\norientation,XYZ\ntscale,0.001\ngscale,1\nt,gx,gy,gz\n",
    );
    for ms in (0..=5500).step_by(5) {
        let rate = 0.40 * (4. * std::f64::consts::PI * ms as f64 / 1000.).cos();
        log.push_str(&format!("{ms},0,{rate},0\n"));
    }
    fs::write(t.join("sensor.gcsv"), log).unwrap();
    let render = |count: usize, renderer: &str| {
        let src = format!("bars-{count}.mp4");
        ffmpeg(
            t,
            &[
                "-f",
                "lavfi",
                "-i",
                "smptebars=size=192x128:rate=100",
                "-frames:v",
                &count.to_string(),
                "-c:v",
                "libx264",
                "-crf",
                "12",
                &src,
            ],
        );
        let out = Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args([
                "video",
                &src,
                renderer,
                "--gyro",
                "sensor.gcsv",
                "--gyro-offset-ms",
                "125",
                "--gyro-hfov",
                "90",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(t.join(renderer).join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(manifest["gyro"]["renderer"], renderer);
        assert_eq!(fs::read_dir(t.join(renderer)).unwrap().count(), 2);
        let pixels = ffmpeg(
            t,
            &[
                "-i",
                &format!("{renderer}/video.mp4"),
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "rawvideo",
                "-",
            ],
        );
        assert_eq!(pixels.len(), count * 192 * 128 * 3 / 2);
        (manifest["gyro"]["crop_fraction"].clone(), pixels)
    };
    // At this resolution 192 frames reach the per-pixel budget. The graph
    // exceeds the Windows command line limit. Compare native YUV samples
    // directly so that chroma upsampling does not bias the result.
    let (crop, short) = render(192, "perspective");
    let (long_crop, long) = render(193, "v360");
    assert_eq!(crop, long_crop);
    let error = short
        .iter()
        .zip(long)
        .map(|(x, y)| f64::from(x.abs_diff(y)))
        .sum::<f64>()
        / short.len() as f64;
    println!("Mean colour difference at the renderer boundary {error:.3}");
    assert!(error < 3.);
}
