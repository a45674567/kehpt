//! External-codec acceptance check. The desktop package itself does not
//! require FFmpeg to run.
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn ffmpeg(t: &Path, args: &[&str]) -> Vec<u8> {
    let out = Command::new("ffmpeg")
        .current_dir(t)
        .args(["-nostdin", "-loglevel", "error", "-filter_threads", "2"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn jitter(t: &Path, name: &str) -> f64 {
    let raw = ffmpeg(
        t,
        &[
            "-i",
            name,
            "-an",
            "-vf",
            "crop=240:160",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    let (frames, extra) = raw.as_chunks::<{ 240 * 160 }>();
    assert!(extra.is_empty());
    assert_eq!(frames.len(), 72);
    let error: u64 = frames
        .windows(2)
        .map(|pair| {
            pair[0]
                .iter()
                .zip(&pair[1])
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum::<u64>()
        })
        .sum();
    error as f64 / raw.len() as f64
}

#[test]
#[ignore = "requires FFmpeg with libx264 and libvidstab, plus FFprobe"]
fn stabilise_and_grade_sdr_clip() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    image::RgbImage::from_fn(400, 320, |x, y| {
        let n = (x / 7 * 31 + y / 7 * 67 + x / 7 * (y / 7) * 13) as u8;
        image::Rgb([n, n, n])
    })
    .save(t.join("chart.png"))
    .unwrap();
    let source = "hand held.mp4";
    ffmpeg(
        t,
        &[
            "-loop",
            "1",
            "-framerate",
            "24",
            "-i",
            "chart.png",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-t",
            "3",
            "-vf",
            "crop=320:240:40+12*sin(n*0.91):40+9*sin(n*1.17)",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-metadata",
            "location=+51.5000-000.2500/",
            source,
        ],
    );
    let original = fs::read(t.join(source)).unwrap();
    let export = |args: &[&str]| -> Output {
        Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args(["video", source])
            .args(args)
            .output()
            .unwrap()
    };
    let out = export(&["stable", "--stabilize"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let before = jitter(t, source);
    let after = jitter(t, "stable/video.mp4");
    println!("Mean frame difference before {before:.2} and after {after:.2}");
    assert!(after < before * 0.7);
    let meta: serde_json::Value =
        serde_json::from_slice(&fs::read(t.join("stable/manifest.json")).unwrap()).unwrap();
    assert_eq!(meta["video"]["audio"], true);
    assert_eq!(meta["video"]["width"], 320);
    assert_eq!(
        meta["sha256"],
        format!(
            "{:x}",
            Sha256::digest(fs::read(t.join("stable/video.mp4")).unwrap())
        )
    );
    assert!(!export(&["stable"]).status.success());
    fs::write(
        t.join("grade, one.cube"),
        "LUT_3D_SIZE 2\n".to_owned() + &"1 0 0\n".repeat(8),
    )
    .unwrap();
    let out = export(&["graded", "--lut", "grade, one.cube", "--stabilize"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bytes = ffmpeg(
        t,
        &[
            "-i",
            "graded/video.mp4",
            "-an",
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    assert!(bytes[0] > 245 && bytes[1] < 10 && bytes[2] < 10);
    assert_eq!(original, fs::read(t.join(source)).unwrap());
}

#[test]
#[ignore = "requires FFmpeg and FFprobe"]
fn clip_search_and_locations_work_after_disconnect() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let lib = |args: &[&str]| -> serde_json::Value {
        let output = Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .env("KEHPT_CATALOG", t.join("store"))
            .arg("library")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    };
    fs::create_dir(t.join("drive")).unwrap();
    ffmpeg(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:duration=0.6:rate=24",
            "-metadata",
            "location=+51.5000-000.2500/",
            "-c:v",
            "libx264",
            "drive/clip.mp4",
        ],
    );
    fs::copy(t.join("drive/clip.mp4"), t.join("drive/copy.mp4")).unwrap();
    let scan = ["scan", "drive", "--name", "Session", "--depth", "deep"];
    assert_eq!(lib(&[&scan[..], &["--places"]].concat())["located"], 2);
    let index = ["index-videos", "Session"];
    assert_eq!(lib(&index)["indexed"], 2);
    assert_eq!(lib(&index)["cached"], 2);
    fs::rename(t.join("drive"), t.join("offline")).unwrap();
    let matches = lib(&["find", "--similar", "1", "--place", "world"]);
    assert_eq!(matches[0]["id"], 2);
    assert_eq!(matches[0]["longitude"], -0.25);
    let path = t
        .join("store/previews")
        .join(matches[0]["preview"].as_str().unwrap());
    assert!(image::open(path).is_ok());
    fs::rename(t.join("offline"), t.join("drive")).unwrap();
    assert_eq!(lib(&scan)["located"], 0);
    assert_eq!(lib(&["find", "--place", "world"]), serde_json::json!([]));
    assert_eq!(lib(&["find", "h264"]).as_array().unwrap().len(), 2);
}
