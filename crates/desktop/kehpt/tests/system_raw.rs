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
