//! Compare offline preview content. A pixel match is deliberately distinct
//! from the whole-file checksum used for exact duplicates and safe copying.
use crate::{models, photo, storage::*};
use anyhow::{ensure, Result};
use image::{imageops, RgbImage};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::Path};

const PENDING: &str = "FROM assets a LEFT JOIN visual_fingerprints v
    ON v.asset=a.id AND v.preview=a.preview
    WHERE a.present=1 AND a.preview IS NOT NULL AND v.asset IS NULL";
const PAGE: usize = 16;

struct Fingerprint {
    pixels: String,
    hashes: [u64; 4],
    colors: Vec<u8>,
}

fn fingerprint(image: &RgbImage) -> Fingerprint {
    let mut digest = Sha256::new();
    digest.update(image.width().to_be_bytes());
    digest.update(image.height().to_be_bytes());
    digest.update(image.as_raw());
    let mut sample = imageops::resize(image, 32, 32, imageops::FilterType::Lanczos3);
    let mut colors = imageops::resize(&sample, 8, 8, imageops::FilterType::Triangle).into_raw();
    colors.extend(image.width().to_be_bytes());
    colors.extend(image.height().to_be_bytes());
    let mut hashes = [0u64; 4];
    for hash in &mut hashes {
        *hash = photo::phash(&sample);
        sample = imageops::rotate90(&sample);
    }
    Fingerprint {
        pixels: format!("{:x}", digest.finalize()),
        hashes,
        colors,
    }
}

// Small, resumable batches so the browser can show progress and pause.
// A missing preview must not block indexing the rest of the catalogue.
pub fn index(dir: &Path, db: &mut Connection) -> Result<Value> {
    let batch = rows(
        db,
        &format!("SELECT a.id,a.preview {PENDING} ORDER BY a.id LIMIT 48"),
        [],
    )?;
    let entries = batch
        .iter()
        .map(|row| {
            let fp = models::cached_image(dir, text(&row["preview"]))
                .ok()
                .map(|im| fingerprint(&im));
            (row, fp)
        })
        .collect::<Vec<_>>();
    let tx = db.transaction()?;
    for (row, fp) in entries {
        let hashes = fp.as_ref().map(|f| {
            f.hashes
                .iter()
                .flat_map(|n| n.to_le_bytes())
                .collect::<Vec<_>>()
        });
        tx.execute(
            "INSERT INTO visual_fingerprints(asset,preview,pixels,hashes,colors)
             SELECT id,preview,?,?,? FROM assets WHERE present=1 AND id=? AND preview=?
             ON CONFLICT(asset) DO UPDATE SET preview=excluded.preview,pixels=excluded.pixels,
             hashes=excluded.hashes,colors=excluded.colors",
            params![
                fp.as_ref().map(|f| &f.pixels),
                hashes,
                fp.as_ref().map(|f| &f.colors),
                int(&row["id"]),
                text(&row["preview"])
            ],
        )?;
    }
    tx.commit()?;
    Ok(json!({"processed": batch.len(), "remaining":pending(db)?}))
}

fn pending(db: &Connection) -> Result<usize> {
    Ok(db.query_row(&format!("SELECT count(*) {PENDING}"), [], |row| row.get(0))?)
}

fn rotate(index: usize, turns: usize) -> usize {
    (0..turns).fold(index, |i, _| (i % 8) * 8 + 7 - i / 8)
}

fn compatible(left: &[u8], right: &[u8], turns: usize) -> bool {
    let aspect = |bytes: &[u8]| {
        let dimension =
            |start: usize| u32::from_be_bytes(std::array::from_fn(|n| bytes[start + n]));
        f64::from(dimension(192)) / f64::from(dimension(196))
    };
    let ratio = if turns.is_multiple_of(2) {
        aspect(left) / aspect(right)
    } else {
        aspect(left) * aspect(right)
    };
    if !(0.97..=1.03).contains(&ratio) {
        return false;
    }
    let mut error = 0;
    for i in 0..64 {
        for channel in 0..3 {
            error +=
                usize::from(left[rotate(i, turns) * 3 + channel].abs_diff(right[i * 3 + channel]));
        }
        if error > 192 * 8 {
            return false;
        }
    }
    true
}

struct Candidate {
    asset: i64,
    hash: u64,
    colors: Vec<u8>,
}

#[derive(Default)]
struct Search {
    pixels: HashMap<String, i64>,
    previous: Vec<Candidate>,
    bands: HashMap<(u8, u16), Vec<usize>>,
}

// With five disjoint bands, any hash within four bits shares a band.
// Bound pathological flat-image buckets. Exact pixel lookup stays lossless.
fn bands(hash: u64) -> impl Iterator<Item = (u8, u16)> {
    (0..5).map(move |i| (i, ((hash >> (i * 12)) & 0xfff) as u16))
}

impl Search {
    fn nearest(&self, hashes: &[u64; 4], colors: &[u8]) -> Option<(i64, usize)> {
        let mut best = None;
        for (turns, &hash) in hashes.iter().enumerate() {
            for band in bands(hash) {
                let Some(ids) = self.bands.get(&band) else {
                    continue;
                };
                for &index in ids.iter().rev().take(128) {
                    let candidate = &self.previous[index];
                    let bits = (candidate.hash ^ hash).count_ones();
                    if bits <= 4
                        && best.is_none_or(|key| (bits, turns, candidate.asset) < key)
                        && compatible(&candidate.colors, colors, turns)
                    {
                        best = Some((bits, turns, candidate.asset));
                        if bits == 0 {
                            return Some((candidate.asset, turns));
                        }
                    }
                }
            }
        }
        best.map(|(_, turns, asset)| (asset, turns))
    }

    fn add(
        &mut self,
        asset: i64,
        pixels: String,
        hashes: [u64; 4],
        colors: Vec<u8>,
    ) -> Option<(i64, usize, bool)> {
        if let Some(&other) = self.pixels.get(&pixels) {
            return Some((other, 0, true));
        }
        let found = self.nearest(&hashes, &colors);
        self.pixels.insert(pixels, asset);
        for band in bands(hashes[0]) {
            self.bands
                .entry(band)
                .or_default()
                .push(self.previous.len());
        }
        self.previous.push(Candidate {
            asset,
            hash: hashes[0],
            colors,
        });
        found.map(|(id, turns)| (id, turns, false))
    }
}

fn info(db: &Connection, asset: i64) -> Result<Value> {
    Ok(db.query_row(
        "SELECT a.path,d.name,a.digest FROM assets a JOIN drives d ON a.drive=d.id WHERE a.id=?",
        [asset],
        |r| {
            Ok(json!({"id":asset,"path":r.get::<_,String>(0)?,
            "drive":r.get::<_,String>(1)?,"digest":r.get::<_,Option<String>>(2)?}))
        },
    )?)
}

pub fn page(_dir: &Path, db: &Connection, q: &Value) -> Result<Value> {
    let offset = text(&q["offset"])
        .parse::<usize>()
        .unwrap_or_default()
        .min(1_000_000_000);
    let mut search = Search::default();
    let mut results = Vec::new();
    let mut matches = 0;
    let mut skipped = 0;
    let mut checked = 0;
    let mut stmt = db.prepare(
        "SELECT v.asset,v.pixels,v.hashes,v.colors FROM visual_fingerprints v
        JOIN assets a ON a.id=v.asset AND a.preview=v.preview WHERE a.present=1 ORDER BY v.asset",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let Some(pixels) = row.get::<_, Option<String>>(1)? else {
            skipped += 1;
            continue;
        };
        let asset = row.get(0)?;
        let hashes: Vec<u8> = row.get(2)?;
        let colors: Vec<u8> = row.get(3)?;
        ensure!(
            hashes.len() == 32 && colors.len() == 200,
            "Invalid comparison index"
        );
        let hashes =
            std::array::from_fn(|i| u64::from_le_bytes(std::array::from_fn(|n| hashes[i * 8 + n])));
        checked += 1;
        if let Some((other, turns, same)) = search.add(asset, pixels, hashes, colors) {
            if matches >= offset && results.len() < PAGE {
                let left = info(db, other)?;
                let right = info(db, asset)?;
                let exact = left["digest"]
                    .as_str()
                    .is_some_and(|h| h.len() == 64 && right["digest"] == h);
                let reason = if exact {
                    "Same file contents"
                } else if same {
                    "Same preview pixels"
                } else if turns > 0 {
                    "Rotated match"
                } else {
                    "Similar appearance"
                };
                results.push(json!({"photos":[left,right],"reason":reason,"rotation":turns*90}));
            }
            matches += 1;
        }
    }
    Ok(
        json!({"pairs":results,"matches":matches,"skipped":skipped,"checked":checked,
        "pending":pending(db)?,"offset":offset,"next":offset+PAGE,"previous":offset.saturating_sub(PAGE)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn scene() -> RgbImage {
        RgbImage::from_fn(128, 96, |x, y| {
            Rgb([
                ((x * x + y * 3) % 238) as u8,
                ((x + y * 2) % 248) as u8,
                (x / 10 * y / 3) as u8,
            ])
        })
    }

    #[test]
    fn quarter_turns_are_verified_in_color_and_solid_colors_do_not_collide() {
        let original = scene();
        for (turns, frame) in [
            (3, imageops::rotate90(&original)),
            (2, imageops::rotate180(&original)),
            (1, imageops::rotate270(&original)),
        ] {
            let mut search = Search::default();
            let a = fingerprint(&original);
            let b = fingerprint(&frame);
            assert!(search.add(1, a.pixels, a.hashes, a.colors).is_none());
            assert_eq!(
                search.add(2, b.pixels, b.hashes, b.colors),
                Some((1, turns, false))
            );
        }
        let mut search = Search::default();
        for (i, c) in [Rgb([240, 0, 0]), Rgb([0, 240, 0])].into_iter().enumerate() {
            let f = fingerprint(&RgbImage::from_pixel(30, 30, c));
            assert!(search.add(i as i64, f.pixels, f.hashes, f.colors).is_none());
        }
    }

    #[test]
    fn preview_comparison_ignores_jpeg_metadata_resumes_and_discards_stale_matches() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        std::fs::create_dir(dir.join("previews"))?;
        let jpeg = photo::jpeg(&scene(), 93)?;
        let mut annotated = jpeg.clone();
        // A JPEG comment segment changes bytes without altering the picture.
        annotated.splice(2..2, [0xff, 0xfe, 0x00, 0x04, b'o', b'k']);
        std::fs::write(dir.join("previews/a.jpg"), &jpeg)?;
        std::fs::write(dir.join("previews/b.jpg"), &annotated)?;
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("../catalog.sql"))?;
        db.execute_batch(
            "INSERT INTO drives(id,name) VALUES(1,'Wedding'),(2,'Backup');
            INSERT INTO assets(id,drive,path,preview,present) VALUES
            (1,1,'a.jpg','a.jpg',1),(2,2,'b.jpg','b.jpg',1),(3,1,'missing.jpg','missing.jpg',1);",
        )?;
        assert_eq!(pending(&db)?, 3);
        assert_eq!(index(dir, &mut db)?["processed"], 3);
        assert_eq!(index(dir, &mut db)?["processed"], 0);
        let result = page(dir, &db, &json!({}))?;
        assert_eq!(result["matches"], 1);
        assert_eq!(result["skipped"], 1);
        assert_eq!(result["pairs"][0]["reason"], "Same preview pixels");
        let mut templates = minijinja::Environment::new();
        templates.add_template(
            "duplicates.html",
            include_str!("../../../../kehpt/ui/templates/duplicates.html"),
        )?;
        let html = templates.get_template("duplicates.html")?.render(result)?;
        assert!(html.contains("/preview/1") && html.contains("/preview/2"));
        db.execute("UPDATE assets SET preview='new.jpg' WHERE id=1", [])?;
        assert_eq!(page(dir, &db, &json!({}))?["matches"], 0);
        assert_eq!(pending(&db)?, 1);
        // Restoring a missing preview at the original path also makes it eligible.
        std::fs::write(dir.join("previews/missing.jpg"), &jpeg)?;
        db.execute("UPDATE assets SET present=1 WHERE id=3", [])?;
        assert_eq!(pending(&db)?, 2);
        assert_eq!(index(dir, &mut db)?["remaining"], 0);
        assert_eq!(page(dir, &db, &json!({}))?["matches"], 1);
        Ok(())
    }
}
