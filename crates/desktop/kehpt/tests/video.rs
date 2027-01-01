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

#[path = "video/lens.rs"]
mod lens;

#[path = "video/three_axes.rs"]
mod three_axes;

fn jitter(t: &Path, name: &str) -> f64 {
    frame_difference(t, name, 72)
}

fn frame_difference(t: &Path, name: &str, count: usize) -> f64 {
    let raw = ffmpeg(
        t,
        &[
            "-i",
            name,
            "-an",
            "-vf",
            "crop=240:160",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    let (frames, extra) = raw.as_chunks::<{ 240 * 160 }>();
    assert!(extra.is_empty());
    assert_eq!(frames.len(), count);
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

mod common;
#[path = "common/session.rs"]
#[allow(dead_code)]
mod session;

#[test]
#[ignore = "requires FFmpeg with libx264, AAC and FFprobe"]
fn browser_review_produces_only_the_requested_interval_and_rechecks_the_source() {
    let temp = tempfile::tempdir().unwrap();
    let t = temp.path();
    fs::create_dir(t.join("drive")).unwrap();
    let source = "drive/day one.mkv";
    ffmpeg(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            "color=blue:size=160x90:rate=12:duration=20",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=160x90:rate=12:duration=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=22",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0[v]",
            "-map",
            "[v]",
            "-map",
            "2:a",
            "-metadata",
            "title=PRIVATE-TITLE",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
            source,
        ],
    );
    check_review_interval(t, source, 20);
}

#[test]
#[ignore = "requires FFmpeg with libx264, AC-3, bwdif and FFprobe"]
fn interlaced_avchd_keeps_time_and_audio_across_review_and_export() {
    let temp = tempfile::tempdir().unwrap();
    let t = temp.path();
    fs::create_dir(t.join("drive")).unwrap();
    let source = "drive/00123.MTS";
    ffmpeg(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            "color=blue:size=160x96:rate=50:duration=20",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=160x96:rate=50:duration=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=22",
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1:a=0,tinterlace=mode=interleave_top[v]",
            "-map",
            "[v]",
            "-map",
            "2:a",
            "-c:v",
            "libx264",
            "-flags",
            "+ildct+ilme",
            "-x264-params",
            "tff=1",
            "-g",
            "25",
            "-c:a",
            "ac3",
            "-mpegts_m2ts_mode",
            "1",
            "-f",
            "mpegts",
            source,
        ],
    );
    let original = fs::read(t.join(source)).unwrap();
    fs::copy(t.join(source), t.join("second.m2ts")).unwrap();
    let out = common::engine()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .current_dir(t)
        .args(["video", "second.m2ts", "export"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(t.join("export/manifest.json")).unwrap()).unwrap();
    assert_eq!(report["deinterlaced"], true);
    assert_eq!(report["source_codec"], "h264");
    assert_eq!(report["video"]["interlaced"], false);
    assert_eq!(report["video"]["audio"], true);
    assert!((report["video"]["duration"].as_f64().unwrap() - 22.).abs() < 0.4);
    assert!(fs::read(t.join("second.m2ts")).unwrap() == original);
    check_review_interval(t, source, 20);
}

#[test]
#[ignore = "requires FFmpeg with DV, MPEG-2, bwdif, libx264 and FFprobe"]
fn widescreen_tape_review_preserves_aspect_audio_and_field_handling() {
    for (source, codec, params) in [
        (
            "drive/tape.DV",
            "dvvideo",
            &[
                "-c:v",
                "dvvideo",
                "-threads",
                "1",
                "-c:a",
                "pcm_s16le",
                "-f",
                "dv",
            ][..],
        ),
        (
            "drive/tape.m2t",
            "mpeg2video",
            &[
                "-c:v",
                "mpeg2video",
                "-top",
                "1",
                "-c:a",
                "mp2",
                "-f",
                "mpegts",
            ][..],
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let t = temp.path();
        fs::create_dir(t.join("drive")).unwrap();
        let field = if codec == "dvvideo" {
            "tinterlace=mode=interleave_bottom,setsar=64/45"
        } else {
            "tinterlace=mode=interleave_top,setsar=64/45"
        };
        ffmpeg(
            t,
            &[
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "color=red:size=720x576:rate=50:duration=2,drawbox=x=100:y=100:w=500:h=400:color=black:t=fill:enable='mod(n,2)'",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=sample_rate=48000:duration=2",
                    "-ac",
                    "2",
                    "-vf",
                    field,
                    "-flags",
                    "+ildct+ilme",
                    "-pix_fmt",
                    "yuv420p",
                ][..],
                params,
                &[source],
            ]
            .concat(),
        );
        let original = fs::read(t.join(source)).unwrap();
        let output = common::engine()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .current_dir(t)
            .args(["video", source, "export"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(t.join("export/manifest.json")).unwrap()).unwrap();
        assert_eq!(report["source_codec"], codec);
        assert_eq!(report["deinterlaced"], true);
        assert_eq!(report["video"]["audio"], true);
        assert_eq!(report["video"]["interlaced"], false);
        assert_eq!(fs::read(t.join(source)).unwrap(), original);
        // Alternate a black rectangle between fields. In the middle of
        // the frame the interleaved source has alternating dark/red rows.
        let row_contrast = |path: &str| {
            let pixels = ffmpeg(
                t,
                &[
                    "-i",
                    path,
                    "-an",
                    "-vf",
                    "crop=32:32",
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "gray",
                    "-f",
                    "rawvideo",
                    "-",
                ],
            );
            assert_eq!(pixels.len(), 32 * 32);
            let means = pixels
                .as_chunks::<32>()
                .0
                .iter()
                .map(|row| row.iter().map(|p| u32::from(*p)).sum::<u32>() / 32)
                .collect::<Vec<_>>();
            means
                .windows(2)
                .map(|rows| rows[0].abs_diff(rows[1]))
                .sum::<u32>()
                / 31
        };
        assert!(row_contrast(source) > 50);
        check_review_interval(t, source, 0);
        for path in ["export/video.mp4", "preview.mp4"] {
            assert!(row_contrast(path) < 5);
            let probe = Command::new("ffprobe")
                .current_dir(t)
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream=display_aspect_ratio",
                    "-of",
                    "csv=p=0",
                    path,
                ])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "16:9");
        }
        let jpeg = fs::read_dir(t.join("library/previews"))
            .unwrap()
            .flatten()
            .find(|entry| entry.file_name().to_string_lossy().starts_with("clip-"))
            .unwrap();
        assert_eq!(image::image_dimensions(jpeg.path()).unwrap(), (640, 360));
    }
}

fn check_review_interval(t: &Path, source: &str, start_second: u64) {
    use serde_json::json;
    use std::{
        io::{BufRead, BufReader},
        process::Stdio,
    };

    let original = fs::read(t.join(source)).unwrap();
    let engine = || {
        let mut command = common::engine();
        command.env("PATH", std::env::var_os("PATH").unwrap());
        command
            .current_dir(t)
            .env("KEHPT_CATALOG", t.join("library"))
            .arg("library");
        command
    };
    let out = engine()
        .args(["scan", "drive", "--name", "Local", "--depth", "deep"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let index = engine().args(["index-videos", "Local"]).output().unwrap();
    assert!(
        index.status.success(),
        "{}",
        String::from_utf8_lossy(&index.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&index.stdout).unwrap()["indexed"],
        1
    );
    let start = |path: std::ffi::OsString| {
        let mut child = engine()
            .env("PATH", path)
            .args(["browse", "--no-browser", "--port", "0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let host = line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .strip_prefix("http://")
            .unwrap()
            .trim_end_matches('/')
            .to_owned();
        session::Server { child, host }
    };
    let request = json!({"start":start_second});
    let path = "/review/1";
    {
        let no_tools = start("".into());
        let err = no_tools.request(path, Some(&request), "", 400);
        assert!(String::from_utf8_lossy(&err).contains("ffprobe"));
    }
    let server = start(std::env::var_os("PATH").unwrap());
    let page = String::from_utf8(server.get("/")).unwrap();
    assert!(page.contains("data-review=\"1\""));
    if source.ends_with(".MTS") {
        assert!(page.contains("top field first"));
    }
    server.request(path, None, "", 400);
    server.request(path, Some(&request), "Origin: https://example.org\r\n", 403);
    for v in [json!(-1), json!(0.1), json!(22), json!("10")] {
        server.request(path, Some(&json!({"start":v})), "", 400);
    }
    let preview = server.post(path, &request);
    assert!(!preview.windows(13).any(|b| b == b"PRIVATE-TITLE"));
    fs::write(t.join("preview.mp4"), preview).unwrap();
    let metadata = Command::new("ffprobe")
        .current_dir(t)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name:format=duration",
            "-of",
            "json",
            "preview.mp4",
        ])
        .output()
        .unwrap();
    let info: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
    assert_eq!(info["streams"][0]["codec_name"], "h264");
    assert_eq!(info["streams"][1]["codec_name"], "aac");
    let duration: f64 = info["format"]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((duration - 2.).abs() < 0.4, "Preview duration {duration}");
    let frame = ffmpeg(
        t,
        &[
            "-i",
            "preview.mp4",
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
    assert!(frame[0] > 230 && frame[1] < 15 && frame[2] < 15);
    assert!(fs::read(t.join(source)).unwrap() == original);
    assert_eq!(fs::read_dir(t.join("drive")).unwrap().count(), 1);
    fs::write(t.join(source), b"replacement").unwrap();
    let error = server.request(path, Some(&request), "", 400);
    assert!(String::from_utf8_lossy(&error).contains("Source changed"));
}

#[test]
#[ignore = "requires FFmpeg with 10-bit libx265, ProRes, libx264 and FFprobe"]
fn ten_bit_sdr_camera_codecs_and_hdr_guard() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    for (source, codec, transfer, flags) in [
        (
            "sdr.mov",
            "prores",
            "bt709",
            &[
                "-c:v",
                "prores_ks",
                "-profile:v",
                "2",
                "-pix_fmt",
                "yuv422p10le",
            ][..],
        ),
        (
            "sdr.mp4",
            "hevc",
            "bt709",
            &[
                "-c:v",
                "libx265",
                "-x265-params",
                "pools=1:frame-threads=1",
                "-pix_fmt",
                "yuv420p10le",
            ],
        ),
        ("pq.mp4", "h264", "smpte2084", &["-c:v", "libx264"]),
        ("hlg.mp4", "h264", "arib-std-b67", &["-c:v", "libx264"]),
    ] {
        ffmpeg(
            t,
            &[
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=192x108:rate=24:duration=0.5",
                    "-threads",
                    "1",
                    "-vf",
                    &format!("setparams=color_trc={transfer}"),
                    "-color_trc",
                    transfer,
                ][..],
                flags,
                &[source],
            ]
            .concat(),
        );
        let bytes = fs::read(t.join(source)).unwrap();
        let dest = format!("{source}.review");
        let output = Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args(["video", source, &dest])
            .output()
            .unwrap();
        assert!(bytes == fs::read(t.join(source)).unwrap());
        let err = String::from_utf8_lossy(&output.stderr);
        if transfer != "bt709" {
            assert!(
                !output.status.success() && err.contains("HDR"),
                "{source} {err}"
            );
            assert!(!t.join(dest).exists());
            continue;
        }
        assert!(output.status.success(), "{source} {err}");
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(t.join(dest).join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["source_codec"], codec);
        assert_eq!(manifest["deinterlaced"], false);
        assert_eq!(manifest["video"]["codec"], "h264");
        assert_eq!(manifest["video"]["width"], 192);
        assert_eq!(manifest["video"]["height"], 108);
        assert_eq!(manifest["video"]["audio"], false);
    }
}

#[test]
#[ignore = "requires FFmpeg with libx264, rotate and sendcmd, plus FFprobe"]
fn synced_roll_correction_uses_frame_times_keeps_sound_and_rejects_short_logs() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let sidecar = "motion, take 1.gcsv";
    let mut log = String::from("GYROFLOW IMU LOG\nversion,1.3\nid,chart\norientation,YxZ\ntscale,0.001\ngscale,0.001\nt,gx,gy,gz\n");
    // Sample the angular velocity of the chart motion at 200 Hz. The logger
    // starts 125 ms before the clip and its timestamp counter starts at 400.
    let omega = 4. * std::f64::consts::PI;
    for ms in (0..=3250).step_by(5) {
        let rate = 40. * omega * (omega * f64::from(ms - 125) / 1000.).cos();
        log.push_str(&format!("{},0,0,{rate}\n", ms + 400));
    }
    fs::write(t.join(sidecar), &log).unwrap();
    for (mode, extra, frames) in [
        ("cfr", "", 72),
        ("vfr", ",select='not(eq(mod(n,5),1))'", 57),
    ] {
        let clip = format!("{mode}.mp4");
        let graph = format!("rotate=0.04*sin(4*PI*t),crop=320:240{extra}");
        ffmpeg(
            t,
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=400x320:rate=24",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-t",
                "3",
                "-vf",
                &graph,
                "-fps_mode",
                "passthrough",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                &clip,
            ],
        );
        let source = fs::read(t.join(&clip)).unwrap();
        let preview = Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args(["clip-overview", "--", &clip])
            .output()
            .unwrap();
        assert!(
            preview.status.success(),
            "{}",
            String::from_utf8_lossy(&preview.stderr)
        );
        let records = serde_json::Deserializer::from_slice(&preview.stdout)
            .into_iter::<serde_json::Value>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["clip"], "320 × 240   ·   H264   ·   0:03");
        assert_eq!(records[1]["filename"], clip);
        let jpeg = base64::decode(records[1]["image"].as_str().unwrap()).unwrap();
        assert_eq!(
            image::load_from_memory(&jpeg)
                .unwrap()
                .to_rgb8()
                .dimensions(),
            (640, 480)
        );
        assert!(!t.join(".kehpt.db").exists());
        let export = |dest: &str, more: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_kehpt"))
                .current_dir(t)
                .args(["video", &clip, dest, "--gyro", sidecar])
                .args(more)
                .output()
                .unwrap()
        };
        let out = export(mode, &["--gyro-offset-ms", "125"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(t.join(mode).join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["video"]["audio"], true);
        let duration = if mode == "cfr" { 3. } else { 71. / 24. };
        assert!((manifest["video"]["picture_duration"].as_f64().unwrap() - duration).abs() < 0.001);
        assert_eq!(manifest["gyro"]["offset_ms"], 125);
        assert_eq!(
            manifest["gyro"]["source_sha256"],
            format!("{:x}", Sha256::digest(log.as_bytes()))
        );
        assert!(!manifest.to_string().contains(sidecar));
        let before = frame_difference(t, &clip, frames);
        let after = frame_difference(t, &format!("{mode}/video.mp4"), frames);
        println!("{mode}: frame difference {before:.3} -> {after:.3}");
        assert!(after < before * 0.6);
        let synced = format!("{mode}-synced");
        let out = export(&synced, &["--gyro-auto-sync"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let offset = result["matched_gyro_offset_ms"].as_u64().unwrap();
        assert!(offset.abs_diff(125) <= 2);
        let auto = frame_difference(t, &format!("{synced}/video.mp4"), frames);
        assert!(auto < before * 0.6);
        for opts in [
            &["--stabilize"][..],
            &["--gyro-offset-ms", "500"],
            &["--gyro-offset-ms", "125", "--gyro-auto-sync"],
        ] {
            assert!(!export("invalid", opts).status.success());
            assert!(!t.join("invalid").exists());
        }
        assert_eq!(fs::read(t.join(&clip)).unwrap(), source);
        assert_eq!(fs::read_to_string(t.join(sidecar)).unwrap(), log);
    }
}

#[test]
#[ignore = "requires FFmpeg with libx264 and AAC, plus FFprobe"]
fn film_range_pads_a_short_recording_to_the_frame_clock() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    image::RgbImage::new(64, 64)
        .save(dir.join("shot.png"))
        .unwrap();
    fs::write(
        dir.join("film.json"),
        serde_json::json!({
            "version":1, "size":[64,64], "rate":"24", "media":{"frame":"shot.png"},
            "markers":{"start":6},
            "clips":[{"id":"shot","src":"frame","track":0,"at":0,"in":0,"duration":40}]
        })
        .to_string(),
    )
    .unwrap();
    ffmpeg(
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "0.75",
            "silence.wav",
        ],
    );
    let out = Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(dir)
        .args([
            "film",
            "render",
            "film.json",
            "film.mp4",
            "--from",
            "6",
            "--to",
            "36",
            "--audio",
            "silence.wav",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let probe = Command::new("ffprobe")
        .current_dir(dir)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=duration,nb_frames,codec_name",
            "-of",
            "json",
            "film.mp4",
        ])
        .output()
        .unwrap();
    assert!(probe.status.success());
    let data: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    let streams = data["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 2);
    assert_eq!(streams[0]["nb_frames"], "30");
    assert_eq!(streams[1]["codec_name"], "aac");
    for stream in streams {
        let duration = stream["duration"].as_str().unwrap().parse::<f64>().unwrap();
        assert!((duration - 1.25).abs() < 0.001, "{stream}");
    }
}

#[test]
#[ignore = "requires FFmpeg with libx264, AAC, rotate and sendcmd, plus FFprobe"]
fn synced_roll_matches_drifting_clocks_and_preserves_variable_rate_video() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let source = "chart.mp4";
    // Three non-repeating angular components. Keep the last frame at 16 s.
    let graph = "rotate=0.014*sin(14*t+0.15*t*t)+0.008*sin(24*t+0.31*t*t)+0.005*sin(47*t+sin(3*t)),crop=320:240,select='not(eq(mod(n,5),1))'";
    ffmpeg(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=400x320:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-t",
            "16.02",
            "-vf",
            graph,
            "-fps_mode",
            "passthrough",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            source,
        ],
    );
    let original = fs::read(t.join(source)).unwrap();
    let export = |dest: &str, extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args(["video", source, dest, "--gyro", "chart.gcsv"])
            .args(extra)
            .output()
            .unwrap()
    };
    let before = frame_difference(t, source, 385);
    for drift in [-60, 60] {
        let scale = 1. + f64::from(drift) / 16000.;
        let mut log = String::from(
            "GYROFLOW IMU LOG\nversion,1.3\norientation,XYZ\ntscale,0.001\ngscale,1\nt,gx,gy,gz\n",
        );
        for ms in (0..=17000).step_by(2) {
            let x = (f64::from(ms) - 200.) / (1000. * scale);
            let rate = (0.014 * (14. + 0.30 * x) * (14. * x + 0.15 * x * x).cos()
                + 0.008 * (24. + 0.62 * x) * (24. * x + 0.31 * x * x).cos()
                + 0.005 * (47. + 3. * (3. * x).cos()) * (47. * x + (3. * x).sin()).cos())
                / scale;
            log.push_str(&format!("{ms},0,0,{rate}\n"));
        }
        fs::write(t.join("chart.gcsv"), &log).unwrap();
        let mut errors = Vec::new();
        for (name, opts) in [
            ("fixed", vec!["--gyro-offset-ms", "200"]),
            (
                "manual",
                vec![
                    "--gyro-offset-ms",
                    "200",
                    "--gyro-drift-ms",
                    if drift < 0 { "-60" } else { "60" },
                ],
            ),
            ("auto", vec!["--gyro-auto-sync", "--gyro-auto-drift"]),
        ] {
            let dest = format!("{name}-{drift}");
            let out = export(&dest, &opts);
            assert!(
                out.status.success(),
                "{dest} {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let m: serde_json::Value =
                serde_json::from_slice(&fs::read(t.join(&dest).join("manifest.json")).unwrap())
                    .unwrap();
            assert_eq!(m["video"]["audio"], true);
            let gyro = &m["gyro"];
            if name == "auto" {
                let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
                assert_eq!(result["matched_gyro_drift_ms"], gyro["drift_ms"]);
                assert_eq!(gyro["window_correlations"].as_array().unwrap().len(), 3);
                assert!(gyro["offset_ms"].as_u64().unwrap().abs_diff(200) <= 3);
                assert!((gyro["drift_ms"].as_i64().unwrap() - i64::from(drift)).abs() <= 4);
                println!("matched {gyro}");
            } else {
                assert_eq!(gyro["drift_ms"], if name == "fixed" { 0 } else { drift });
            }
            errors.push(frame_difference(t, &format!("{dest}/video.mp4"), 385));
        }
        println!("drift {drift} ms, input {before:.3}, fixed/manual/matched {errors:.3?}");
        assert!(errors[1] < errors[0] * 0.72 && errors[2] < errors[0] * 0.72);
        assert!(errors[2] < before * 0.7);
        assert_eq!(fs::read_to_string(t.join("chart.gcsv")).unwrap(), log);
    }
    for args in [
        &["--gyro-drift-ms", "81"][..],
        &["--gyro-auto-drift"],
        &["--gyro-auto-sync", "--gyro-drift-ms", "-10"],
        &["--gyro-offset-ms", "1000", "--gyro-drift-ms", "10"],
    ] {
        assert!(!export("invalid", args).status.success());
        assert!(!t.join("invalid").exists());
    }
    assert_eq!(fs::read(t.join(source)).unwrap(), original);
}

#[test]
#[ignore = "requires FFmpeg with ProRes and FFprobe"]
fn film_fractional_ranges_keep_contiguous_audio_at_the_hour_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    image::RgbImage::new(64, 64)
        .save(t.join("frame.png"))
        .unwrap();
    let project = serde_json::json!({
        "version":1,"size":[64,64],"rate":"30000/1001","media":{"a":"frame.png"},
        "clips":[{"id":"a","src":"a","track":0,"at":0,"in":0,"duration":107892}]
    });
    fs::write(t.join("film.json"), project.to_string()).unwrap();
    ffmpeg(
        t,
        &[
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "0.25",
            "short.wav",
        ],
    );
    let mut samples = 0;
    for (first, end, name) in [(107862, 107876, "a.mov"), (107876, 107892, "b.mov")] {
        let out = Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args([
                "film",
                "render",
                "film.json",
                name,
                "--codec",
                "prores",
                "--audio",
                "short.wav",
                "--from",
                &first.to_string(),
                "--to",
                &end.to_string(),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let info = Command::new("ffprobe")
            .current_dir(t)
            .args([
                "-v",
                "error",
                "-of",
                "json",
                "-show_entries",
                "stream=avg_frame_rate,nb_frames,codec_name",
                name,
            ])
            .output()
            .unwrap();
        let data: serde_json::Value = serde_json::from_slice(&info.stdout).unwrap();
        let streams = &data["streams"];
        assert_eq!(streams[0]["avg_frame_rate"], "30000/1001");
        assert_eq!(streams[0]["nb_frames"], (end - first).to_string());
        assert_eq!(streams[1]["codec_name"], "pcm_s16le");
        let count = streams[1]["nb_frames"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        let sample = |f: u32| (u64::from(f) * 8008 + 2) / 5;
        assert_eq!(count, sample(end) - sample(first));
        samples += count;
    }
    assert_eq!(samples, 48048);
}
