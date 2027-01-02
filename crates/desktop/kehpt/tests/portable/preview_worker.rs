//! Exercise the desktop's private pipe against the same CLI that renders exports.
use super::*;
use std::io::Read;

fn spawn(dir: &Path) -> std::process::Child {
    spawn_for(dir, "photos")
}

pub(super) fn spawn_for(dir: &Path, project: &str) -> std::process::Child {
    Command::new(env!("CARGO_BIN_EXE_kehpt"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .args(["project", "preview-worker", project])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

pub(super) fn request(
    child: &mut std::process::Child,
    id: u64,
    row: &Value,
    edge: u32,
    status: u8,
) -> Vec<u8> {
    let data = serde_json::to_vec(&json!({"row":row,"edge":edge})).unwrap();
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(&id.to_le_bytes()).unwrap();
    stdin.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
    stdin.write_all(&data).unwrap();
    let stdout = child.stdout.as_mut().unwrap();
    let mut header = [0; 9];
    stdout.read_exact(&mut header).unwrap();
    assert_eq!(header[..8], id.to_le_bytes());
    assert_eq!(header[8], status, "request {id}");
    if status == 0 {
        return vec![];
    }
    let mut frame = vec![0; 12];
    stdout.read_exact(&mut frame).unwrap();
    assert_eq!(&frame[..4], b"KHP1");
    let w = u32::from_le_bytes(frame[4..8].try_into().unwrap());
    let h = u32::from_le_bytes(frame[8..].try_into().unwrap());
    assert!(w.max(h) <= edge && w.min(h) > 0);
    frame.resize((12 + 3 * w * h) as usize, 0);
    stdout.read_exact(&mut frame[12..]).unwrap();
    frame
}

#[test]
fn worker_keeps_one_base_across_exposure_and_version_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    let source = dir.join("photos/frame.tif");
    image::RgbImage::from_fn(105, 80, |x, y| image::Rgb([x as u8, y as u8, 128]))
        .save(&source)
        .unwrap();
    let bytes = fs::read(&source).unwrap();
    let mut row = invoke(dir, &["open", "photos"], None, true)["photos"][0].clone();
    let mut child = spawn(dir);
    let cli = |v: &Value| pixels(dir, v, "detail", &["--edge", "96"]);
    row["settings"] = json!({"linear":{}});
    let original = request(&mut child, 1, &row, 96, 1);
    assert_eq!(original, cli(&row));
    // Even if the disk cache disappears, warm requests must not decode again.
    fs::rename(dir.join(".kehpt/linear-previews"), dir.join("removed")).unwrap();
    for i in 0..100 {
        row["settings"]["exposure"] = json!((i as f64 - 50.) / 25.);
        let frame = request(&mut child, i + 2, &row, 96, 2);
        assert_eq!(frame == original, i == 50);
    }
    assert!(!dir.join(".kehpt/linear-previews").exists());
    row["id"] = json!("alternate");
    row["revision"] = json!("changed");
    row["settings"] = json!({"exposure":0.45,"linear":{"warmth":35,"tint":-15,"rolloff":20},
        "crop":[0.1,0.2,0.9,1.0],"distortion":-40,"rotation":[1,0]});
    assert_eq!(request(&mut child, 102, &row, 96, 2), cli(&row));
    row["settings"]["linear"]["negative"] = json!({"base":[0.9,0.67,0.54]});
    assert_eq!(request(&mut child, 103, &row, 96, 1), cli(&row));
    request(&mut child, 104, &row, 72, 1);
    row["settings"] = json!({"exposure":-0.5});
    assert_eq!(request(&mut child, 105, &row, 96, 1), cli(&row));
    row["settings"]["contrast"] = json!(1.25);
    assert_eq!(request(&mut child, 106, &row, 96, 2), cli(&row));
    assert_eq!(bytes, fs::read(&source).unwrap());
    assert!(!source.with_file_name("frame.tif.kehpt.json").exists());
    assert!(child.wait().unwrap().success());
}

#[test]
fn worker_rejects_bad_requests_and_invalidates_changed_originals() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    seed(dir);
    let mut child = spawn(dir);
    let mut row = invoke(dir, &["open", "photos"], None, true)["photos"][0].clone();
    row["settings"] = json!({"linear":{}});
    let frame = request(&mut child, 1, &row, 96, 1);
    request(&mut child, 2, &row, 1601, 0);
    let mut bad = row.clone();
    bad["path"] = json!("../elsewhere.jpg");
    request(&mut child, 3, &bad, 96, 0);
    bad = row.clone();
    bad["source"] = json!("0".repeat(64));
    request(&mut child, 33, &bad, 96, 0);
    bad = row.clone();
    bad["settings"]["exposure"] = json!(500);
    request(&mut child, 4, &bad, 96, 0);
    assert_eq!(request(&mut child, 5, &row, 96, 2), frame);
    let source = dir.join("photos/Day 1/a.JPG");
    image::RgbImage::from_pixel(196, 160, image::Rgb([244, 92, 78]))
        .save(&source)
        .unwrap();
    request(&mut child, 6, &row, 96, 0);
    row["stamp"] = Value::Null;
    let next = request(&mut child, 7, &row, 96, 1);
    assert_ne!(frame, next);
    assert_eq!(next, pixels(dir, &row, "detail", &["--edge", "96"]));
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(&8u64.to_le_bytes()).unwrap();
    stdin.write_all(&u32::MAX.to_le_bytes()).unwrap();
    assert!(!child.wait().unwrap().success());
}

// Compare transports in the same build. Keep this separate from real-camera
// and display trials. CI records observations, never a machine-specific gate.
#[test]
#[ignore = "64 MP synthetic TIFF in release builds, compact smoke test in debug"]
fn compare_cached_exposure_paths() {
    use std::time::Instant;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    let (size, edge) = if cfg!(debug_assertions) {
        (256, 128)
    } else {
        (8000, 1600)
    };
    image::GrayImage::from_fn(size, size, |x, y| {
        image::Luma([((x / 9 + y / 11) % 256) as u8])
    })
    .save(dir.join("photos/gradient.tif"))
    .unwrap();
    let mut row = json!({"path":"gradient.tif","settings":{"linear":{}}});
    let cli = |v: &Value| pixels(dir, v, "detail", &["--edge", &edge.to_string()]);
    let baseline = cli(&row);
    let mut child = spawn(dir);
    assert_eq!(request(&mut child, 1, &row, edge, 1), baseline);
    let mut direct = vec![];
    let mut resident = vec![];
    fn timed(times: &mut Vec<u128>, render: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
        let start = Instant::now();
        let result = render();
        times.push(start.elapsed().as_micros());
        result
    }
    for i in 0..100 {
        row["settings"]["exposure"] = json!((i as f64 - 50.) / 25.);
        let mut run_cli = || timed(&mut direct, || cli(&row));
        let mut run_worker = || timed(&mut resident, || request(&mut child, i + 2, &row, edge, 2));
        let (a, b) = if i % 2 == 0 {
            (run_cli(), run_worker())
        } else {
            (run_worker(), run_cli())
        };
        assert!(a == b, "preview mismatch at step {i}");
    }
    assert!(child.wait().unwrap().success());
    println!(
        "Synthetic TIFF {size}x{size} fit={edge} bytes per frame={}",
        baseline.len()
    );
    for (label, mut times) in [("cli", direct), ("resident", resident)] {
        times.sort_unstable();
        println!(
            "{label} 100 frames, microseconds median={} p95={} max={}",
            (times[49] + times[50]) / 2,
            times[94],
            times[99]
        );
    }
}
