use super::*;
use sha2::{Digest, Sha256};
use std::time::Instant;

fn cached_entry(home: &Path) -> std::path::PathBuf {
    let entries: Vec<_> = fs::read_dir(home.join(".kehpt/darkroom"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "khp"))
        .collect();
    assert_eq!(entries.len(), 1);
    entries.into_iter().next().unwrap()
}

#[test]
fn neutral_and_adjusted_previews_survive_a_torn_or_unwritable_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let mut row = invoke(d, &["open", "photos"], None, true)["photos"][0].clone();
    let src = d.join("photos/Day 1/a.JPG");
    let bytes = fs::read(&src).unwrap();
    let neutral = pixels(d, &row, "preview", &["--edge", "300"]);
    let entry = cached_entry(d);
    let intact = fs::read(&entry).unwrap();
    let broken = || fs::write(&entry, b"torn").unwrap();
    broken();
    assert_eq!(pixels(d, &row, "preview", &["--edge", "300"]), neutral);
    assert_eq!(fs::read(&entry).unwrap(), intact);
    row["settings"] = json!({"exposure":-1.5});
    let adjusted = pixels(d, &row, "preview", &["--edge", "300"]);
    let fit = pixels(d, &row, "detail", &["--edge", "300"]);
    assert_ne!(neutral, adjusted);
    broken();
    assert_eq!(pixels(d, &row, "detail", &["--edge", "300"]), fit);
    assert_eq!(fs::read(&entry).unwrap(), intact);
    let cache = d.join(".kehpt/darkroom");
    fs::rename(&cache, d.join("previous")).unwrap();
    fs::write(&cache, b"occupied").unwrap();
    assert_eq!(pixels(d, &row, "preview", &["--edge", "300"]), adjusted);
    assert_eq!(pixels(d, &row, "detail", &["--edge", "300"]), fit);
    row["settings"] = json!({});
    assert_eq!(pixels(d, &row, "preview", &["--edge", "300"]), neutral);
    assert_eq!(fs::read(cache).unwrap(), b"occupied");
    assert_eq!(fs::read(src).unwrap(), bytes);
    assert!(!d.join("photos/Day 1/a.JPG.kehpt.json").exists());
}

#[test]
fn simultaneous_requests_publish_one_valid_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    seed(d);
    let row = json!({"path":"Day 1/a.JPG","settings":{}});
    let request = || pixels(d, &row, "preview", &["--edge", "300"]);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..4).map(|_| scope.spawn(request)).collect();
        let results: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
        let again = request();
        assert!(results.iter().all(|out| *out == again));
        assert_eq!(image::load_from_memory(&again).unwrap().width(), 64);
    });
    assert!(cached_entry(d).is_file());
}

fn digest(path: &Path) -> [u8; 32] {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path).unwrap(), &mut hash).unwrap();
    hash.finalize().into()
}

#[test]
#[ignore = "requires KEHPT_RAW_SAMPLES and LibRaw"]
fn camera_preview_trial() {
    let folder = std::path::PathBuf::from(
        std::env::var_os("KEHPT_RAW_SAMPLES").expect("Set KEHPT_RAW_SAMPLES"),
    );
    assert!(folder.is_absolute() && folder.is_dir() && !folder.is_symlink());
    let mut files = vec![];
    for item in fs::read_dir(&folder).unwrap() {
        let item = item.unwrap();
        if !item.file_type().unwrap().is_file() {
            continue;
        }
        let path = item.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_uppercase();
        if matches!(
            ext.as_str(),
            "CR2"
                | "CR3"
                | "NEF"
                | "ARW"
                | "RAF"
                | "DNG"
                | "RW2"
                | "PEF"
                | "ORF"
                | "X3F"
                | "NRW"
                | "SRF"
                | "SR2"
                | "PTX"
                | "3FR"
                | "IIQ"
                | "ERF"
                | "MRW"
        ) {
            files.push((ext, path));
        }
    }
    assert!(
        !files.is_empty(),
        "No supported RAW files in the sample folder"
    );
    files.sort();
    for (i, (format, path)) in files.iter().enumerate() {
        let tmp = tempfile::tempdir().unwrap();
        let before = digest(path);
        let row = json!({"path":path.file_name().unwrap().to_str().unwrap(),"settings":{}});
        let request = || {
            let start = Instant::now();
            let bytes = project_pixels(
                tmp.path(),
                folder.to_str().unwrap(),
                &row,
                "preview",
                &["--edge", "300"],
            );
            (bytes, start.elapsed())
        };
        let (first, cold) = request();
        let image = image::load_from_memory_with_format(&first, image::ImageFormat::Jpeg).unwrap();
        assert!(image.width().max(image.height()) <= 300);
        let entry = cached_entry(tmp.path());
        let valid = fs::read(&entry).unwrap();
        let (second, warm) = request();
        assert!(first == second, "cache hit changed the JPEG");
        fs::write(&entry, b"torn").unwrap();
        let (third, repair) = request();
        assert!(first == third, "repair changed the JPEG");
        assert!(fs::read(&entry).unwrap() == valid, "invalid cache repair");
        assert_eq!(before, digest(path));
        eprintln!(
            "{} {format} {}x{} cold={cold:.3?} warm={warm:.3?} repair={repair:.3?}",
            i + 1,
            image.width(),
            image.height()
        );
    }
}
