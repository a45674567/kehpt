//! Desktop JSON stream. Publish counts immediately, then one thumbnail at a time.
//! Cards and unculled folders must stay untouched, even when previews fail.
use super::{pairs, preview_rows};
use crate::{photo::*, recovery, storage::*};
use anyhow::Result;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, io::Write, path::Path};

const LIMIT: usize = 6;

// Bound card reads and GPU allocations to one page. Walk in the same stable
// order for every request. Never open project data or write a card cache.
const PAGE: usize = 12;

fn emit_tile(dir: &Path, path: &Path, out: &mut impl Write) -> Result<()> {
    let image = preview_bytes(dir, path, 600).ok().map(base64::encode);
    let filename = path.strip_prefix(dir)?.to_string_lossy();
    writeln!(out, "{}", json!({"tile":filename,"jpeg":image}))?;
    out.flush()?;
    Ok(())
}

fn contact_page(dir: &Path, offset: usize, out: &mut impl Write) -> Result<()> {
    // A session hint, never evidence that media is verified. Include the
    // mounted directory and ordered names, with a bounded metadata sample.
    let mut card = Sha256::new();
    let root = dir.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        card.update(root.dev().to_le_bytes());
        card.update(root.ino().to_le_bytes());
    }
    card.update(format!("{:?}", root.modified().ok()));
    let mut files = 0_usize;
    // A card can contain tens of thousands of files. Later pages reuse the
    // first count's size estimate and avoid per-file metadata calls.
    let mut bytes = (offset == 0).then_some(0_u64);
    let mut deferred = Vec::with_capacity(PAGE);
    for entry in walk_files(walkdir::WalkDir::new(dir).sort_by_file_name()) {
        let path = entry?;
        if !photo(&path) {
            continue;
        }
        let name = path.strip_prefix(dir)?.as_os_str().as_encoded_bytes();
        card.update((name.len() as u64).to_le_bytes());
        card.update(name);
        if files < 4 || files.is_multiple_of(256) {
            card.update(format!("{:?}", stamp(&path).ok()));
        }
        let index = files;
        files += 1;
        bytes = bytes.and_then(|sum| sum.checked_add(path.metadata().ok()?.len()));
        if files == 1 || files.is_multiple_of(128) {
            writeln!(out, "{}", json!({"found":files}))?;
        }
        if index == offset {
            emit_tile(dir, &path, out)?;
        } else if index > offset && index - offset < PAGE {
            deferred.push(path);
        }
    }
    writeln!(
        out,
        "{}",
        json!({"files":files,"bytes":bytes,"frames":[],"card":format!("{:x}",card.finalize())})
    )?;
    out.flush()?;
    for path in deferred {
        emit_tile(dir, &path, out)?;
    }
    Ok(())
}

pub fn overview(dir: &Path, source: bool, out: &mut impl Write) -> Result<()> {
    if source {
        if let Ok(offset) = std::env::var("KEHPT_CONTACT_OFFSET") {
            return contact_page(dir, offset.parse()?, out);
        }
    }
    let photos: Vec<_> = walk(dir)?.into_iter().filter(|p| photo(p)).collect();
    // File size is a card estimate only. Sidecars and duplicate handling are
    // accounted for during Check import. Avoid a stat per file on other tabs.
    let bytes = if source {
        photos.iter().try_fold(0_u64, |sum, path| {
            sum.checked_add(path.metadata().ok()?.len())
        })
    } else {
        None
    };
    // Never consult a database supplied with a camera card.
    let db = if source {
        None
    } else {
        recovery::existing(dir, false, true).ok()
    };
    let kept = db.as_ref().and_then(|db| {
        db.query_row(
            "SELECT count(*) FROM selections WHERE selected=1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .ok()
    });
    let frames = db
        .as_ref()
        .and_then(|db| preview_rows(db, dir).ok())
        .unwrap_or_default();
    let pairs = pairs::plan(&photos).unwrap_or_default();
    writeln!(
        out,
        "{}",
        json!({
            "files": photos.len(), "bytes": bytes, "pairs": pairs.len(), "kept": kept, "frames": frames
        })
    )?;
    if !frames.is_empty() || photos.is_empty() {
        return Ok(());
    }

    // Skip developing the RAW half of pairs. Sample across the shoot, with
    // bounded retries when an original is corrupt or its codec is unavailable.
    let skip: HashSet<_> = pairs.iter().map(|&(raw, _)| raw).collect();
    let candidates: Vec<_> = photos
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (!skip.contains(&i)).then_some(p))
        .collect();
    let slots = candidates.len().min(LIMIT);
    for slot in 0..slots {
        let start = slot * candidates.len() / slots;
        let end = (slot + 1) * candidates.len() / slots;
        for path in candidates[start..end].iter().take(2) {
            let Ok(image) = preview_bytes(dir, path, 960) else {
                continue;
            };
            let filename = path.file_name().unwrap_or_default().to_string_lossy();
            writeln!(
                out,
                "{}",
                json!({"filename":filename,"image":base64::encode(image)})
            )?;
            break;
        }
    }
    Ok(())
}

fn preview_bytes(dir: &Path, path: &Path, edge: u32) -> Result<Vec<u8>> {
    let image = decode(&within(dir, path)?)?;
    let longest = image.width().max(image.height());
    let image = if longest > edge {
        let scaled = |v: u32| ((u64::from(v) * u64::from(edge) / u64::from(longest)) as u32).max(1);
        image::imageops::thumbnail(&image, scaled(image.width()), scaled(image.height()))
    } else {
        image
    };
    jpeg(&image, 86)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::fs;

    fn events(dir: &Path, source: bool) -> Vec<Value> {
        let mut stream = Vec::new();
        overview(dir, source, &mut stream).unwrap();
        serde_json::Deserializer::from_slice(&stream)
            .into_iter()
            .collect::<serde_json::Result<_>>()
            .unwrap()
    }

    #[test]
    fn contact_sheet_starts_before_totals_and_pages_even_past_corrupt_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let jpeg = jpeg(&image::RgbImage::new(16, 10), 95).unwrap();
        for i in 0..27 {
            fs::write(dir.join(format!("{i:02}.jpg")), &jpeg).unwrap();
        }
        fs::write(dir.join("03.jpg"), b"broken").unwrap();
        fs::write(dir.join(".hidden.jpg"), b"ignore").unwrap();
        let mut names = Vec::new();
        for start in [0, 12, 24] {
            let mut stream = Vec::new();
            contact_page(dir, start, &mut stream).unwrap();
            let records: Vec<Value> = serde_json::Deserializer::from_slice(&stream)
                .into_iter()
                .collect::<serde_json::Result<_>>()
                .unwrap();
            assert_eq!(records[0]["found"], 1);
            assert_eq!(records[1]["tile"], format!("{start:02}.jpg"));
            assert_eq!(records[2]["files"], 27);
            if start == 0 {
                assert_eq!(records[2]["bytes"], 26 * jpeg.len() + 6);
            } else {
                assert!(records[2]["bytes"].is_null());
            }
            for record in records {
                if let Some(name) = record["tile"].as_str() {
                    assert_eq!(record["jpeg"].is_null(), name == "03.jpg");
                    names.push(name.to_owned());
                }
            }
        }
        assert_eq!(
            names,
            (0..27).map(|i| format!("{i:02}.jpg")).collect::<Vec<_>>()
        );
        assert_eq!(dir.read_dir().unwrap().count(), 28);
    }

    #[test]
    fn card_hint_is_page_independent_and_detects_a_changed_sample() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("A.jpg");
        let hint = |offset| {
            let mut out = Vec::new();
            contact_page(tmp.path(), offset, &mut out).unwrap();
            serde_json::Deserializer::from_slice(&out)
                .into_iter::<Value>()
                .map(Result::unwrap)
                .find(|v| v["card"].is_string())
                .unwrap()["card"]
                .clone()
        };
        fs::write(&path, b"first").unwrap();
        let a = hint(0);
        assert_eq!(a, hint(12));
        fs::write(&path, b"replacement").unwrap();
        assert_ne!(a, hint(12));
    }

    #[test]
    fn before_cull_pairs_and_samples_do_not_write_anything() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let jpeg = jpeg(&image::RgbImage::new(1000, 10), 95).unwrap();
        fs::write(dir.join("001.JPG"), &jpeg).unwrap();
        fs::write(dir.join("001.NEF"), b"paired").unwrap();
        fs::write(dir.join("002.jpg"), b"invalid").unwrap();
        fs::write(dir.join(".hidden.jpg"), b"hidden").unwrap();
        fs::write(dir.join("notes.txt"), b"other").unwrap();
        let result = events(dir, false);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0]["files"], 3);
        assert_eq!(result[0]["pairs"], 1);
        assert!(result[0]["kept"].is_null());
        assert_eq!(result[1]["filename"], "001.JPG");
        let bytes = base64::decode(result[1]["image"].as_str().unwrap()).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 960);
        assert!(result[0]["bytes"].is_null());
        let source = events(dir, true);
        assert_eq!(
            source[0]["bytes"],
            jpeg.len() + b"paired".len() + b"invalid".len()
        );
        assert_eq!(dir.read_dir().unwrap().count(), 5);
    }

    #[test]
    fn import_ignores_project_counts_and_previews() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let cache = dir.join(".kehpt_previews");
        fs::create_dir(&cache).unwrap();
        let path = cache.join("one.jpg");
        fs::write(&path, b"cached").unwrap();
        let conn = db(dir, false, true).unwrap();
        conn.execute("INSERT INTO images(path,filename,ext,preview_path) VALUES('one.jpg','one.jpg','jpg',?)",[utf(&path).unwrap()]).unwrap();
        conn.execute("INSERT INTO selections(image_id,selected) VALUES(1,1)", [])
            .unwrap();
        let result = events(dir, false);
        assert_eq!(result[0]["kept"], 1);
        assert_eq!(result[0]["frames"][0]["filename"], "one.jpg");
        let source = events(dir, true);
        assert!(source[0]["kept"].is_null());
        assert_eq!(source[0]["frames"], json!([]));
    }
}
