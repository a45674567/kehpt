//! Exercise the desktop's private pipe against the same CLI that renders exports.
use super::*;
use std::io::Read;

fn spawn(dir: &Path) -> std::process::Child {
    spawn_for(dir, "photos")
}

pub(super) fn spawn_for(dir: &Path, project: &str) -> std::process::Child {
    worker_command(dir, project).spawn().unwrap()
}

fn worker_command(dir: &Path, project: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kehpt"));
    cmd.current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .args(["project", "preview-worker", project])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

pub(super) fn request(
    child: &mut std::process::Child,
    id: u64,
    row: &Value,
    edge: u32,
    status: u8,
) -> Vec<u8> {
    send_frame(child, id, row, edge, status, false)
}

fn send_frame(
    child: &mut std::process::Child,
    id: u64,
    row: &Value,
    edge: u32,
    status: u8,
    interactive: bool,
) -> Vec<u8> {
    let mut packet = json!({"row":row,"edge":edge});
    if interactive {
        packet["interactive"] = json!(true);
    }
    let data = serde_json::to_vec(&packet).unwrap();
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
#[ignore = "paired resident preview timing, 100 edits per size in release builds"]
fn compare_linear_workers() {
    use std::time::Instant;

    #[cfg(target_arch = "x86_64")]
    let backend = is_x86_feature_detected!("avx2").then_some("avx2");
    #[cfg(target_arch = "aarch64")]
    let backend = std::arch::is_aarch64_feature_detected!("neon").then_some("neon");
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let backend: Option<&str> = None;
    let backend = backend.unwrap_or("scalar-fallback");
    let samples = if cfg!(debug_assertions) { 4 } else { 100 };
    for edge in [800, 1600] {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        fs::create_dir(dir.join("photos")).unwrap();
        // Exercise odd widths and a partial vector at the end of the image.
        let n = if cfg!(debug_assertions) {
            edge / 10
        } else {
            edge
        };
        let (w, h) = if edge == 800 {
            (n - 3, n - 1)
        } else {
            (n - 1, n - 3)
        };
        image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([x as u8, (y / 3) as u8, (x ^ y) as u8])
        })
        .save(dir.join("photos/colour.tif"))
        .unwrap();
        // Write diagnostics to files so a full stderr pipe cannot stall a worker.
        let traces = ["scalar.log", "candidate.log"].map(|name| dir.join(name));
        let mut workers = [
            worker_command(dir, "photos")
                .env("KEHPT_PREVIEW_TRACE", "1")
                .stderr(fs::File::create(&traces[0]).unwrap())
                .env("KEHPT_DISABLE_AVX2_PREVIEW", "1")
                .env_remove("KEHPT_NEON_PREVIEW")
                .spawn()
                .unwrap(),
            worker_command(dir, "photos")
                .env("KEHPT_PREVIEW_TRACE", "1")
                .stderr(fs::File::create(&traces[1]).unwrap())
                .env_remove("KEHPT_DISABLE_AVX2_PREVIEW")
                .env("KEHPT_NEON_PREVIEW", "1")
                .spawn()
                .unwrap(),
        ];
        let mut times = [vec![], vec![]];
        for i in 0..=samples {
            let row = json!({"path":"colour.tif", "settings":{
                "linear":{"warmth":i-50, "tint":31, "gains":[1.1,0.98,0.9]},
                "exposure":(f64::from(i)-50.)/25.
            }});
            let mut frames = [vec![], vec![]];
            for slot in [i as usize % 2, 1 - i as usize % 2] {
                let start = Instant::now();
                let status = if i == 0 { 1 } else { 2 };
                frames[slot] = request(&mut workers[slot], i as u64 + 1, &row, edge, status);
                if i > 0 {
                    times[slot].push(start.elapsed().as_micros());
                }
            }
            assert_eq!(frames[0].len(), 12 + (3 * w * h) as usize);
            assert!(frames[0] == frames[1], "linear mismatch {w}x{h} step {i}");
        }
        for (slot, mut child) in workers.into_iter().enumerate() {
            assert!(child.wait().unwrap().success());
            let expected = if slot == 1 && backend != "scalar-fallback" {
                w * h / 8 * 8
            } else {
                0
            };
            let log = fs::read_to_string(&traces[slot]).unwrap();
            let mut records = log
                .lines()
                .filter_map(|l| l.strip_prefix("kehpt-preview-v1 "));
            for id in 1..=samples + 1 {
                let record: Value = serde_json::from_str(records.next().unwrap()).unwrap();
                assert_eq!(record["id"], id);
                assert_eq!(
                    record["vector_pixels"], expected,
                    "worker {slot} frame {id}"
                );
            }
            assert!(records.next().is_none());
        }
        for (path, mut us) in ["scalar", backend].into_iter().zip(times) {
            us.sort_unstable();
            let n = us.len();
            println!(
                "{w}x{h} {path} n={n} median_us={} p95_us={} max_us={}",
                (us[n / 2 - 1] + us[n / 2]) / 2,
                us[(n * 95).div_ceil(100) - 1],
                us[n - 1]
            );
        }
    }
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

#[test]
fn drag_sizes_reuse_fit_and_settle_without_redecoding() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    let path = dir.join("photos/gradient.tif");
    image::RgbImage::from_fn(1800, 90, |x, y| image::Rgb([(x / 9) as u8, y as u8, 88]))
        .save(&path)
        .unwrap();
    let original = fs::read(&path).unwrap();
    let mut child = spawn(dir);
    let mut id = 0;
    let mut send = |row: &Value, edge, status, draft| {
        id += 1;
        send_frame(&mut child, id, row, edge, status, draft)
    };
    for settings in [json!({"linear":{}}), json!({"exposure":0.25})] {
        let mut row = json!({"path":"gradient.tif","settings":settings});
        let fit = send(&row, 1600, 1, false);
        assert!(fit == pixels(dir, &row, "detail", &["--edge", "1600"]));
        if settings["linear"].is_object() {
            fs::rename(dir.join(".kehpt/linear-previews"), dir.join("saved")).unwrap();
        }
        let mut expected = vec![];
        for edge in [768, 800, 1536, 768] {
            let frame = send(&row, edge, 2, true);
            assert_eq!(u32::from_le_bytes(frame[4..8].try_into().unwrap()), edge);
            if edge == 768 {
                if !expected.is_empty() {
                    assert!(frame == expected);
                }
                expected = frame.clone();
            }
            let mut adjusted = row.clone();
            adjusted["settings"]["exposure"] = json!(-1.0);
            assert!(frame != send(&adjusted, edge, 2, true));
        }
        send(&row, 801, 0, true);
        assert!(fit == send(&row, 1600, 2, false));
        if settings["linear"].is_object() {
            assert!(!dir.join(".kehpt/linear-previews").exists());
        }
        // A version change is compatible, a different source is not.
        row["id"] = json!("other");
        assert!(expected == send(&row, 768, 2, true));
    }
    let other = dir.join("photos/other.tif");
    image::RgbImage::new(80, 120).save(other).unwrap();
    let row = json!({"path":"other.tif","settings":{"exposure":1.0}});
    let small = send(&row, 768, 1, true);
    assert_eq!(u32::from_le_bytes(small[4..8].try_into().unwrap()), 80);
    assert!(small == send(&row, 1600, 2, false));
    assert!(child.wait().unwrap().success());
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn drag_uses_original_dimensions_after_a_disk_hit_in_both_orientations() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    // Rounding through 1,600 px first changes the short edge by a pixel.
    for (w, h) in [(1800, 48), (39, 1800)] {
        let name = format!("{w}.tif");
        image::RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 255]))
            .save(dir.join("photos").join(&name))
            .unwrap();
        let row = json!({"path":name,"settings":{"linear":{}}});
        let mut cold = spawn(dir);
        let fit = request(&mut cold, 1, &row, 1600, 1);
        let mut warm = spawn(dir);
        assert_eq!(request(&mut warm, 1, &row, 1600, 1), fit);
        for (i, edge) in [768, 800, 1536].into_iter().enumerate() {
            let first = send_frame(&mut cold, 2 + i as u64, &row, edge, 2, true);
            let second = send_frame(&mut warm, 2 + i as u64, &row, edge, 2, true);
            let direct = pixels(dir, &row, "detail", &["--edge", &edge.to_string()]);
            assert_eq!(&first[..12], &direct[..12]);
            assert!(first == second);
        }
        assert!(request(&mut warm, 5, &row, 1600, 2) == fit);
        assert!(cold.wait().unwrap().success());
        assert!(warm.wait().unwrap().success());
    }
}

#[test]
fn aligned_linear_draft_keeps_colour_edges_within_one_byte_of_direct_render() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    image::RgbImage::from_fn(4032, 252, |x, y| {
        let high = |b| if b { 255 } else { 0 };
        image::Rgb([
            high((x + y) % 167 < 58),
            high((x / 6 + y / 6) % 2 == 1),
            high((x + y / 2) % 120 < 2),
        ])
    })
    .save(dir.join("photos/edges.tif"))
    .unwrap();
    let mut row = json!({"path":"edges.tif","settings":{"linear":{}}});
    let mut child = spawn(dir);
    request(&mut child, 1, &row, 1600, 1);
    for (i, ev) in [-1.0, 0.0, 1.0].into_iter().enumerate() {
        row["settings"]["exposure"] = json!(ev);
        let draft = send_frame(&mut child, i as u64 + 2, &row, 800, 2, true);
        let direct = pixels(dir, &row, "detail", &["--edge", "800"]);
        assert_eq!(&draft[..12], &direct[..12]);
        let peak = draft
            .iter()
            .zip(&direct)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(peak <= 1, "peak error {peak} at EV {ev}");
    }
    assert!(child.wait().unwrap().success());
}

// Same exposure sequence at the proposed working sizes. Keep preparation,
// resident response and the final full Fit frame separate. These timings end
// on the pipe and make no claim about desktop presentation.
#[test]
#[ignore = "64 MP release fixture, thin smoke-test strip in debug"]
fn compare_drag_exposure_sizes() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    let (w, h) = if cfg!(debug_assertions) {
        (1800, 90)
    } else {
        (8000, 8000)
    };
    image::GrayImage::from_fn(w, h, |x, y| image::Luma([((x / 9 + y / 11) % 256) as u8]))
        .save(dir.join("photos/drag.tif"))
        .unwrap();
    let mut row = json!({"path":"drag.tif", "settings":{"linear":{}}});
    let cli = |row: &Value, edge: u32| pixels(dir, row, "detail", &["--edge", &edge.to_string()]);
    let mut child = spawn(dir);
    let baseline = cli(&row, 1600);
    assert!(request(&mut child, 1, &row, 1600, 1) == baseline);
    let mut id = 1;
    for edge in [768, 800, 1536] {
        let mut run = |row: &Value, edge, draft| {
            id += 1;
            let start = Instant::now();
            let frame = send_frame(&mut child, id, row, edge, 2, draft);
            (start.elapsed().as_micros(), frame)
        };
        row["settings"]["exposure"] = json!(0.);
        let (prepare, reduced) = run(&row, edge, true);
        let direct = cli(&row, edge);
        assert_eq!(direct.len(), reduced.len());
        assert_eq!(&direct[..12], &reduced[..12]);
        let mut diff = [0usize; 256];
        for (a, b) in direct[12..].iter().zip(&reduced[12..]) {
            diff[a.abs_diff(*b) as usize] += 1;
        }
        let mae = diff.iter().enumerate().map(|(v, n)| v * n).sum::<usize>() as f64
            / (direct.len() - 12) as f64;
        let worst = diff.iter().rposition(|&n| n > 0).unwrap();
        // Both fixture shapes have aligned Fit and half-size boundaries.
        // The extra rounding from the cached linear base may change one level.
        if edge == 800 {
            assert!(worst <= 1, "half-size drag error of {worst} on {w}x{h}");
        }
        let mut times = Vec::with_capacity(100);
        for i in 0..100 {
            row["settings"]["exposure"] = json!((i as f64 - 50.) / 25.);
            let (us, frame) = run(&row, edge, true);
            assert_eq!(frame == reduced, i == 50);
            times.push(us);
        }
        let (settled, full) = run(&row, 1600, false);
        assert!(
            full == cli(&row, 1600),
            "settled exposure mismatch at {edge}"
        );
        times.sort_unstable();
        println!("Drag {w}x{h} edge={edge} 100 frames, microseconds first={prepare} median={} p95={} max={} settle={settled} bytes={} zero_ev_mae={mae:.3} worst_byte_error={worst}",(times[49]+times[50])/2,times[94],times[99],reduced.len());
    }
    assert!(child.wait().unwrap().success());
}

#[test]
fn trace_distinguishes_decode_disk_and_resident_without_echoing_project_data() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    let name = "private-image.tif";
    image::RgbImage::from_pixel(900, 60, image::Rgb([28, 71, 103]))
        .save(dir.join("photos").join(name))
        .unwrap();
    for linear in [true, false] {
        let mut row = json!({"path":name,"id":"private-version","settings":{"exposure":0.875}});
        if linear {
            row["settings"]["linear"] = json!({});
        }
        let render = |trace: bool, warm: bool| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_kehpt"));
            cmd.current_dir(dir)
                .env("HOME", dir)
                .env("USERPROFILE", dir)
                .env_remove("KEHPT_PREVIEW_TRACE")
                .args(["project", "preview-worker", "photos"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if trace {
                cmd.env("KEHPT_PREVIEW_TRACE", "1");
            }
            let mut child = cmd.spawn().unwrap();
            let frame = request(&mut child, 41, &row, 1600, 1);
            let draft = send_frame(&mut child, 42, &row, 768, 2, true);
            assert!(draft.len() < frame.len());
            assert_eq!(request(&mut child, 43, &row, 1600, 2), frame);
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            let log = String::from_utf8(out.stderr).unwrap();
            assert!(!log.contains("private-") && !log.contains("0.875"));
            let records = log
                .lines()
                .filter_map(|l| l.strip_prefix("kehpt-preview-v1 "))
                .map(|l| serde_json::from_str::<Value>(l).unwrap())
                .collect::<Vec<_>>();
            if trace {
                assert_eq!(records.len(), 3);
                for (i, record) in records.iter().enumerate() {
                    assert_eq!(record["id"], 41 + i);
                    assert_eq!(record["decoded"], i == 0 && !warm);
                    assert_eq!(record["disk_hit"], i == 0 && warm);
                    if i > 0 || warm {
                        for key in ["decode_us", "resize_us", "store_us"] {
                            assert_eq!(record[key], 0);
                        }
                    }
                    if i != 1 {
                        assert_eq!(record["draft_us"], 0);
                    }
                    assert!(record
                        .as_object()
                        .unwrap()
                        .values()
                        .all(|v| v.is_u64() || v.is_boolean()));
                }
            } else {
                assert!(records.is_empty());
            }
            (frame, draft)
        };
        let cold = render(true, false);
        assert_eq!(cold, render(true, true));
        assert_eq!(cold, render(false, true));
    }
}

#[test]
fn concurrent_grid_and_fit_publish_the_same_bases_as_independent_decodes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    // Odd boundaries distinguish direct averaging from a second resize of Fit.
    image::RgbImage::from_fn(1807, 73, |x, y| {
        image::Rgb([(x * 91) as u8, (y * 33) as u8, (x ^ y) as u8])
    })
    .save(dir.join("photos/frame.tiff"))
    .unwrap();
    let render = |edge: u32| {
        let row = json!({"path":"frame.tiff","settings":{"linear":{},"exposure":if edge==300 {0.5} else {-0.25}}});
        pixels(dir, &row, "detail", &["--edge", &edge.to_string()])
    };
    let bases = dir.join(".kehpt/linear-previews");
    let jobs = dir.join(".kehpt/preview-jobs");
    let grid = render(300);
    assert_eq!(fs::read_dir(&bases).unwrap().count(), 1);
    let fit = render(1600);
    let separate = dir.join("independent");
    fs::rename(&bases, &separate).unwrap();
    assert_eq!(fs::read_dir(&separate).unwrap().count(), 2);
    let stripe = fs::read_dir(&jobs)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "key"))
        .unwrap();
    let stripe = fs::read(stripe).unwrap()[0];
    for (first, second, expected) in [(300, 1600, &grid), (1600, 300, &fit)] {
        // Model a live waiter without depending on process scheduling in CI.
        let signal = fs::File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(jobs.join(format!("want-{stripe}-{second}")))
            .unwrap();
        signal.try_lock_shared().unwrap();
        assert!(&render(first) == expected);
        drop(signal);
        for entry in fs::read_dir(&separate).unwrap() {
            let entry = entry.unwrap();
            assert!(
                fs::read(entry.path()).unwrap() == fs::read(bases.join(entry.file_name())).unwrap()
            );
        }
        fs::rename(&bases, dir.join(format!("pair-{first}"))).unwrap();
    }
    assert_eq!(fs::read_dir(dir.join("photos")).unwrap().count(), 1);
}
#[test]
#[cfg(target_endian = "little")]
fn verified_gpu_drafts_send_one_linear_image_and_preserve_cpu_release() {
    fn gpu(
        child: &mut std::process::Child,
        id: u64,
        token: u64,
        row: &Value,
        status: u8,
    ) -> Vec<u8> {
        let data =
            serde_json::to_vec(&json!({"row":row,"edge":800,"interactive":true,"gpu_base":token}))
                .unwrap();
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(&id.to_le_bytes()).unwrap();
        stdin.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        stdin.write_all(&data).unwrap();
        let stdout = child.stdout.as_mut().unwrap();
        let mut header = [0; 9];
        stdout.read_exact(&mut header).unwrap();
        assert_eq!(header[..8], id.to_le_bytes());
        assert_eq!(header[8], status, "request {id}");
        if status != 4 {
            return vec![];
        }
        let mut dims = [0; 12];
        stdout.read_exact(&mut dims).unwrap();
        assert_eq!(&dims[..4], b"KHL1");
        let w = u32::from_le_bytes(dims[4..8].try_into().unwrap());
        let h = u32::from_le_bytes(dims[8..].try_into().unwrap());
        assert_eq!((w, h), (800, 80));
        let mut base = vec![0; 12 * (w * h) as usize];
        stdout.read_exact(&mut base).unwrap();
        base
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("photos")).unwrap();
    let path = dir.join("photos/test.tif");
    image::RgbImage::from_fn(1000, 100, |x, y| image::Rgb([x as u8, y as u8, 200]))
        .save(&path)
        .unwrap();
    let mut row = invoke(dir, &["open", "photos"], None, true)["photos"][0].clone();
    row["settings"] = json!({"linear":{},"exposure":-0.5});
    let mut child = spawn(dir);
    let base = gpu(&mut child, 1, 0, &row, 4);
    // Compute a separate double-precision reference from the actual linear
    // texture. No new image data should cross the pipe for any of these edits.
    let cases = [
        (-2.5_f64, [1.; 3], 0, 0, 0),
        (0., [1.1, 0.8, 1.7], 100, -100, 25),
        (1.5, [0.25, 1.25, 4.], -70, 40, 100),
    ];
    for (i, (ev, gains, warmth, tint, rolloff)) in cases.into_iter().enumerate() {
        row["settings"] = json!({"exposure":ev,"linear":{"warmth":warmth,"tint":tint,"gains":gains,"rolloff":rolloff}});
        gpu(&mut child, 2 + i as u64 * 2, 1, &row, 5);
        let cpu = send_frame(&mut child, 3 + i as u64 * 2, &row, 800, 2, true);
        let w = 2f64.powf(f64::from(warmth) / 100.);
        let t = 2f64.powf(-f64::from(tint) / 100.);
        let exposure = ev.exp2() / (0.2126 * w + 0.7152 * t + 0.0722 / w);
        let factors = [w * gains[0], t * gains[1], gains[2] / w];
        let room = 0.008 * f64::from(rolloff);
        let knee = 1. - room;
        assert_eq!(base.len(), (cpu.len() - 12) * 4);
        for (rgb, expected) in base
            .as_chunks::<12>()
            .0
            .iter()
            .zip(cpu[12..].as_chunks::<3>().0)
        {
            let samples = rgb.as_chunks::<4>().0;
            let adjusted = [0, 1, 2]
                .map(|j| f64::from(f32::from_le_bytes(samples[j])) * factors[j] * exposure);
            let peak = adjusted.into_iter().fold(0., f64::max);
            let scale = if room > 0. && peak > knee {
                (1. - room * room / (room + peak - knee)) / peak
            } else {
                1.
            };
            for (value, expected) in adjusted.into_iter().zip(expected) {
                let v = (value * scale).clamp(0., 1.);
                let srgb = if v <= 0.0031308 {
                    12.92 * v
                } else {
                    1.055 * v.powf(1. / 2.4) - 0.055
                };
                assert!(((srgb * 255.).round() as u8).abs_diff(*expected) <= 1);
            }
        }
    }
    assert!(gpu(&mut child, 8, 999, &row, 4) == base);
    let mut invalid = row.clone();
    invalid["settings"]["crop"] = json!([0.1, 0.1, 0.9, 0.9]);
    gpu(&mut child, 9, 8, &invalid, 0);
    invalid = row.clone();
    invalid["source"] = json!("0".repeat(64));
    gpu(&mut child, 10, 8, &invalid, 0);
    assert!(
        request(&mut child, 11, &row, 1600, 2) == pixels(dir, &row, "detail", &["--edge", "1600"])
    );
    let mut id = 12;
    let plain = request(&mut child, id, &row, 1600, 2);
    for (band_index, band) in [
        "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
    ]
    .iter()
    .enumerate()
    {
        for component in ["hue", "saturation", "luminance"] {
            id += 1;
            row["settings"][format!("{component}_{band}")] =
                json!(if band_index % 2 == 0 { 40 } else { -60 });
            gpu(&mut child, id, 8, &row, 5);
        }
    }
    row["settings"]["enable_mixer"] = json!(false);
    gpu(&mut child, id + 1, 8, &row, 5);
    assert!(plain == request(&mut child, id + 2, &row, 1600, 2));
    row["settings"]["enable_mixer"] = json!(true);
    row["settings"]["vibrance"] = json!(33);
    gpu(&mut child, id + 3, 8, &row, 5);
    let mixed = request(&mut child, id + 4, &row, 1600, 2);
    assert!(mixed != plain);
    assert!(mixed == pixels(dir, &row, "detail", &["--edge", "1600"]));
    id += 5;
    for (key, bad) in [
        ("hue_blue", json!(-101)),
        ("saturation_red", json!(2.5)),
        ("hue_taupe", json!(1)),
        ("enable_mixer", json!(1)),
        ("vibrance", json!(101)),
    ] {
        let mut invalid = row.clone();
        invalid["settings"][key] = bad;
        gpu(&mut child, id, 8, &invalid, 0);
        id += 1;
    }
    fs::write(&path, b"changed").unwrap();
    gpu(&mut child, id, 8, &row, 0);
    assert!(child.wait().unwrap().success());
}
