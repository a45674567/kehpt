//! Optional linked video export. The installer suites also run on clean
//! machines without Bloodshot or FFmpeg, including their ignored tests.
use serde_json::Value;
use std::process::Command;
use tempfile::tempdir;

#[test]
#[ignore = "requires Bloodshot, FFmpeg with reset_sar, libx264 and FFprobe"]
fn linked_mixed_rate_camera_clips_keep_cuts_across_a_partial_export() {
    let temp = tempdir().unwrap();
    let t = temp.path();
    let tool = |program: &str, args: &[&str]| {
        let out = Command::new(program)
            .current_dir(t)
            .args(args)
            .output()
            .unwrap_or_else(|e| panic!("Could not run {program}: {e}"));
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    for (name, color, frames) in [
        ("a.mp4", "red", 24),
        ("b.mp4", "blue", 30),
        ("c.mp4", "green", 60),
    ] {
        tool(
            "ffmpeg",
            &[
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c={color}:r={frames}000/1001:s=128x72"),
                "-frames:v",
                &frames.to_string(),
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                name,
            ],
        );
    }
    let engine = env!("CARGO_BIN_EXE_kehpt");
    let made: Value = serde_json::from_slice(&tool(
        engine,
        &[
            "film", "assemble", "mix.json", "a.mp4", "b.mp4", "c.mp4", "--size", "128x72", "--fps",
            "29.97",
        ],
    ))
    .unwrap();
    assert_eq!(made["frames"], 90);
    assert_eq!(made["rate"], "30000/1001");
    tool(
        engine,
        &[
            "film",
            "render",
            "mix.json",
            "range.mp4",
            "--bloodshot",
            "--from",
            "25",
            "--to",
            "65",
        ],
    );
    let info: Value = serde_json::from_slice(&tool(
        "ffprobe",
        &[
            "-v",
            "error",
            "-of",
            "json",
            "-show_entries",
            "stream=avg_frame_rate,nb_frames",
            "range.mp4",
        ],
    ))
    .unwrap();
    assert_eq!(info["streams"][0]["avg_frame_rate"], "30000/1001");
    assert_eq!(info["streams"][0]["nb_frames"], "40");
    let pixels = tool(
        "ffmpeg",
        &[
            "-v",
            "error",
            "-i",
            "range.mp4",
            "-vf",
            "scale=1:1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ],
    );
    assert_eq!(pixels.len(), 40 * 3);
    for (i, pixel) in pixels.as_chunks::<3>().0.iter().enumerate() {
        let channel = if i < 5 {
            0
        } else if i < 35 {
            2
        } else {
            1
        };
        assert!(
            pixel[channel] > 100 && pixel[(channel + 1) % 3] < 20 && pixel[(channel + 2) % 3] < 20,
            "Frame {i}: {pixel:?}"
        );
    }
}
