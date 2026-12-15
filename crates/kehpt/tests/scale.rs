//! Run the same workload against a built or installed Rust engine.
mod common;
use rusqlite::Connection;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;

/// End-to-end throughput and decision stability on a generated shoot. Separate
/// processes measure actual startup and database work. No test media required.
#[test]
#[ignore = "large generated shoot, run explicitly in release mode"]
fn repeatable_shoot() {
    use std::time::Instant;
    let frames = std::env::var("KEHPT_BENCH_FRAMES")
        .unwrap_or_else(|_| "4000".into())
        .parse::<usize>()
        .unwrap();
    assert!((4..=100_000).contains(&frames) && frames.is_multiple_of(4));
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let shoot = root.join("shoot");
    fs::create_dir(&shoot).unwrap();
    // Filename timestamps put four identical captures into a burst. Each new
    // scene starts ten seconds later. Keep sources small to stress catalogue I/O.
    for burst in 0..frames / 4 {
        let chart = image::RgbImage::from_fn(96, 72, |x, y| {
            image::Rgb([
                (x * 2 + burst as u32) as u8,
                (y * 3 + burst as u32 / 4) as u8,
                (x ^ y) as u8,
            ])
        });
        let jpg = shoot.join(format!("shot-{:07}.jpg", burst * 10));
        chart.save(&jpg).unwrap();
        for n in 1..4 {
            fs::copy(&jpg, shoot.join(format!("shot-{:07}.jpg", burst * 10 + n))).unwrap();
        }
    }
    let snapshot = || {
        let db = Connection::open(shoot.join(".kehpt.db")).unwrap();
        let mut stmt=db.prepare("SELECT image_id,group_id,selected,star,reason FROM groups JOIN selections USING(image_id) ORDER BY image_id").unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(rows.len(), frames);
        rows
    };
    let mut first = None;
    for (label, extra) in [
        ("fresh", &[][..]),
        ("cached", &[][..]),
        ("select", &["--stages", "select"][..]),
        ("select-repeat", &["--stages", "select"][..]),
    ] {
        let mut args = vec!["cull", "shoot", "--no-export", "--target", "25"];
        args.extend(extra);
        let start = Instant::now();
        let output = common::engine()
            .current_dir(root)
            .env("HOME", root)
            .env("USERPROFILE", root)
            .env("KEHPT_CONFIG", root.join("config.json"))
            .args(&args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(result["total_images"], frames);
        assert_eq!(result["total_groups"], frames / 4);
        assert_eq!(result["kept"], frames / 4);
        let rows = snapshot();
        if let Some(expected) = &first {
            assert!(expected == &rows, "Decisions changed during {label}");
        } else {
            first = Some(rows);
        }
        println!(
            "{label}   {frames} frames   {ms:.1} ms   {:.1} frames/s",
            frames as f64 * 1000. / ms
        );
    }
    let fingerprint = Sha256::digest(serde_json::to_vec(&first.unwrap()).unwrap());
    println!("Decisions SHA-256 {fingerprint:x}");
    let previews = fs::read_dir(shoot.join(".kehpt_previews"))
        .unwrap()
        .map(|f| f.unwrap().metadata().unwrap().len())
        .collect::<Vec<_>>();
    assert_eq!(previews.len(), frames);
    println!(
        "Database {} bytes   previews {} bytes",
        shoot.join(".kehpt.db").metadata().unwrap().len(),
        previews.iter().sum::<u64>()
    );
}
