//! Synthetic test camera. Invert each measured lens model numerically,
//! project a stationary chart, then compare the rendered movie to ideal rays.
use super::*;
use serde_json::{json, Value};

const W: usize = 192;
const H: usize = 128;
const N: usize = W * H;
const OMEGA: f64 = 4. * std::f64::consts::PI;
const LOG: &str = "motion.gcsv";
const PROFILE: &str = "Lens, wide [1].json";

fn chart(x: f64, y: f64) -> f64 {
    128. + 41. * (24. * x).sin() + 46. * (31. * y).cos()
}

// Recover undistorted rays by fixed-point iteration. This fixture uses
// expanded tangential offsets, independent of the exporter's forward map.
fn invert_standard(x: f64, y: f64) -> (f64, f64) {
    let (mut u, mut v) = (x, y);
    for _ in 0..40 {
        let z = u * u + v * v;
        let inv = (1. + 0.024 * z + 0.01 * z * z - 0.002 * z.powi(3))
            / (1. - 0.18 * z + 0.065 * z * z + 0.008 * z.powi(3));
        let dx = 0.014 * u * v - 0.012 * (z + 2. * u * u) + 0.004 * z - 0.003 * z * z;
        let dy = 0.007 * (z + 2. * v * v) - 0.024 * u * v - 0.005 * z + 0.002 * z * z;
        let next = ((x - dx) * inv, (y - dy) * inv);
        if (next.0 - u).abs() + (next.1 - v).abs() < 1e-10 {
            return next;
        }
        (u, v) = next;
    }
    panic!("test camera failed to invert the lens");
}

fn input(dir: &Path, standard: bool) {
    let mut rays = Vec::with_capacity(N);
    for i in 0..N {
        let x = ((i % W) as f64 - 98.3) / 112.;
        let y = ((i / W) as f64 - 61.7) / 111.;
        if standard {
            rays.push(invert_standard(x, y));
            continue;
        }
        let r = x.hypot(y);
        let (mut lo, mut hi) = (0., 1.4);
        for _ in 0..32 {
            let t: f64 = (lo + hi) * 0.5;
            let d = t + 0.09 * t.powi(3) - 0.03 * t.powi(5) + 0.015 * t.powi(7) - 0.002 * t.powi(9);
            if d < r {
                lo = t;
            } else {
                hi = t;
            }
        }
        rays.push((x * lo.tan() / r, y * lo.tan() / r));
    }
    let mut data = Vec::new();
    for n in 0..24 {
        let (s, c) = (0.025 * (OMEGA * n as f64 / 24.).sin()).sin_cos();
        for &(x, y) in &rays {
            data.push(chart((x * c + s) / (c - x * s), y / (c - x * s)).round() as u8);
        }
        // A colour cast catches accidental grey or swapped planes.
        data.extend(vec![95u8; N]);
        data.extend(vec![165u8; N]);
    }
    fs::write(dir.join("test.yuv"), data).unwrap();
    ffmpeg(
        dir,
        &[
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv444p",
            "-s",
            "192x128",
            "-framerate",
            "24",
            "-i",
            "test.yuv",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=1",
            "-vf",
            "select='not(eq(mod(n,5),1))'",
            "-fps_mode",
            "passthrough",
            "-c:v",
            "libx264",
            "-crf",
            "10",
            "-c:a",
            "aac",
            "clip.mp4",
        ],
    );
    let mut log = String::from(
        "GYROFLOW IMU LOG\nversion,1.3\norientation,XYZ\ntscale,0.001\ngscale,1\nt,gx,gy,gz\n",
    );
    for i in (0..=1500).step_by(5) {
        let y = -OMEGA * 0.025 * (OMEGA * (i as f64 - 250.) / 1000.).cos();
        log.push_str(&format!("{i},0,{y},0\n"));
    }
    fs::write(dir.join(LOG), log).unwrap();
}

#[test]
#[ignore = "requires FFmpeg 6.1+ with PGM, movie, remap, perspective, libx264, AAC and FFprobe"]
fn calibrated_variable_rate_export_matches_rectilinear_chart() {
    check_chart(false);
}

#[test]
#[ignore = "requires FFmpeg 6.1+ with PGM, movie, remap, perspective, libx264, AAC and FFprobe"]
fn standard_rational_lens_with_decentring_and_prism_matches_chart() {
    check_chart(true);
}

fn check_chart(standard: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    input(dir, standard);
    let (model, coefficients) = if standard {
        (
            "opencv_standard",
            json!([
                -0.18, 0.065, 0.007, -0.012, 0.008, 0.024, 0.01, -0.002, 0.004, -0.003, -0.005,
                0.002
            ]),
        )
    } else {
        ("opencv_fisheye", json!([0.09, -0.03, 0.015, -0.002]))
    };
    let profile = json!({"name":"private photographer","calib_dimension":{"w":W,"h":H},
        "distortion_model":model,
        "fisheye_params":{"camera_matrix":[[112,0,98.3],[0,111,61.7],[0,0,1]],
        "distortion_coeffs":coefficients}})
    .to_string();
    fs::write(dir.join(PROFILE), &profile).unwrap();
    let originals = ["clip.mp4", LOG, PROFILE].map(|name| fs::read(dir.join(name)).unwrap());
    let export = |out: &str, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(dir)
            .args([
                "video",
                "clip.mp4",
                out,
                "--gyro",
                LOG,
                "--gyro-offset-ms",
                "250",
                "--gyro-lens",
                PROFILE,
            ])
            .args(args)
            .output()
            .unwrap()
    };
    assert!(!export("conflict", &["--gyro-hfov", "80"]).status.success());
    assert!(!dir.join("conflict").exists());
    let result = export("review", &[]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(dir.join("review/manifest.json")).unwrap()).unwrap();
    let lens = &manifest["gyro"]["lens"];
    assert_eq!(
        lens["sha256"],
        format!("{:x}", Sha256::digest(profile.as_bytes()))
    );
    assert_eq!(lens["model"], model);
    assert_eq!(report["gyro_lens_model"], model);
    assert_eq!(manifest["gyro"]["renderer"], "perspective");
    assert!(!manifest.to_string().contains("private photographer"));
    assert!(!manifest.to_string().contains(PROFILE));
    assert_eq!(manifest["video"]["audio"], true);
    // A still map’s default time base can truncate the last frame even
    // when all 19 presentation timestamps are correct.
    assert!((manifest["video"]["picture_duration"].as_f64().unwrap() - 1.).abs() < 0.001);
    assert_eq!(
        report["gyro_rectified_hfov"],
        manifest["gyro"]["horizontal_fov"]
    );
    let view = report["gyro_output_hfov"].as_f64().unwrap();
    assert!((65.0..100.0).contains(&view));
    let scale = (view.to_radians() / 2.).tan() / 96.;
    let raw = ffmpeg(
        dir,
        &[
            "-i",
            "review/video.mp4",
            "-an",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "yuv444p",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    assert_eq!(raw.len(), 19 * 3 * N);
    let mut error = 0.;
    for frame in raw.as_chunks::<{ 3 * N }>().0 {
        assert!(frame[..N].iter().all(|v| *v > 15));
        assert!(frame[N + N / 2].abs_diff(95) < 6 && frame[2 * N + N / 2].abs_diff(165) < 6);
        for (i, y) in frame[..N].iter().enumerate() {
            let expected = chart(
                ((i % W) as f64 - 95.5) * scale,
                ((i / W) as f64 - 63.5) * scale,
            );
            error += (f64::from(*y) - expected).abs();
        }
    }
    let mae = error / (19 * N) as f64;
    println!("{model} calibrated view {view:.3}°, mean luma error {mae:.3} over 19 frames");
    assert!(mae < 4.);
    assert_eq!(
        originals,
        ["clip.mp4", LOG, PROFILE].map(|name| fs::read(dir.join(name)).unwrap())
    );
    assert_eq!(fs::read_dir(dir.join("review")).unwrap().count(), 2);
    if standard {
        let mut broken: Value = serde_json::from_str(&profile).unwrap();
        broken["fisheye_params"]["distortion_coeffs"] = json!([0., 0., 0., 0., 0., -60., 0., 0.]);
        fs::write(dir.join(PROFILE), broken.to_string()).unwrap();
        let result = export("singular", &[]);
        assert!(!result.status.success() && !dir.join("singular").exists());
        assert!(String::from_utf8_lossy(&result.stderr).contains("No usable rectilinear view"));
    }
    fs::write(dir.join(PROFILE), profile.replace("192", "193")).unwrap();
    let bad = export("mismatch", &[]);
    assert!(!bad.status.success() && !dir.join("mismatch").exists());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("dimensions"));
}
