//! Exercise the standalone CLI with a distribution build of LibRaw. Keep
//! this separate from the installed suites that must use the bundled codec.
#![cfg(target_os = "linux")]
#[path = "../../../../test_data/image/dng.rs"]
mod dng;

#[test]
#[ignore = "requires system LibRaw with OpenMP"]
fn standalone_raw_cull_with_system_workers() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let negative = dng::test_negative();
    for i in 0..4 {
        std::fs::write(t.join(format!("frame-{i}.dng")), &negative).unwrap();
    }
    for stage in [
        &["cull", ".", "--no-export", "--workers", "2"][..],
        &["status", "."],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_kehpt"))
            .current_dir(t)
            .args(stage)
            .env_remove("KEHPT_LIBRAW")
            .env("OMP_NUM_THREADS", "4")
            .env("KEHPT_FACE_BACKEND", "haar")
            .env("HOME", t)
            .env("KEHPT_CONFIG", t.join("config.json"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{stage:?} exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        if stage[0] == "status" {
            let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["total_images"], 4);
        }
    }
}

#[test]
#[ignore = "requires system LibRaw"]
fn unreadable_raw_identifies_the_stage_and_preserves_the_input() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let broken = b"incomplete camera file";
    std::fs::write(t.join("sample.dng"), broken).unwrap();
    let launch = |args: &[&str]| {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_kehpt"));
        cmd.current_dir(t)
            .env_remove("KEHPT_LIBRAW")
            .env("HOME", t)
            .env("KEHPT_CONFIG", t.join("config.json"))
            .arg("project")
            .args(args);
        cmd
    };
    let opened = launch(&["open", "."]).output().unwrap();
    assert!(
        opened.status.success(),
        "{}",
        String::from_utf8_lossy(&opened.stderr)
    );
    let project: serde_json::Value = serde_json::from_slice(&opened.stdout).unwrap();
    let mut detail = launch(&["detail", "."])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(detail.stdin.take().unwrap(), &project["photos"][0]).unwrap();
    let result = detail.wait_with_output().unwrap();
    let message = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success() && result.stdout.is_empty());
    assert!(
        message.contains("open this DNG") && message.contains("LibRaw"),
        "{message}"
    );
    assert_eq!(std::fs::read(t.join("sample.dng")).unwrap(), broken);
    assert!(!t.join("sample.dng.kehpt.json").exists());
}
