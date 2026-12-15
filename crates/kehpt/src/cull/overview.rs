//! Desktop JSON stream. Publish counts immediately, then one thumbnail at a time.
//! Cards and unculled folders must stay untouched, even when previews fail.
use super::{pairs, preview_rows};
use crate::{photo::*, recovery, storage::*};
use anyhow::Result;
use serde_json::json;
use std::{collections::HashSet, io::Write, path::Path};

const LIMIT: usize = 6;

pub fn overview(dir: &Path, source: bool, out: &mut impl Write) -> Result<()> {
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
            let Ok(image) = preview_bytes(dir, path) else {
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

fn preview_bytes(dir: &Path, path: &Path) -> Result<Vec<u8>> {
    let image = decode(&within(dir, path)?)?;
    let longest = image.width().max(image.height());
    let image = if longest > 960 {
        let scaled = |v: u32| ((u64::from(v) * 960 / u64::from(longest)) as u32).max(1);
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
