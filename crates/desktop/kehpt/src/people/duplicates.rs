//! Compare offline preview content. A pixel match is deliberately distinct
//! from the whole-file checksum used for exact duplicates and safe copying.
use crate::{models, photo, storage::*};
use anyhow::{ensure, Context, Result};
use image::{imageops, RgbImage};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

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
    dismissed: BTreeSet<(i64, i64)>,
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
    fn nearest(&self, asset: i64, hashes: &[u64; 4], colors: &[u8]) -> Option<(i64, usize)> {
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
                        && !self.dismissed.contains(&(candidate.asset, asset))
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
            if !self.dismissed.contains(&(other, asset)) {
                return Some((other, 0, true));
            }
            return self
                .nearest(asset, &hashes, &colors)
                .map(|(id, turns)| (id, turns, false));
        }
        let found = self.nearest(asset, &hashes, &colors);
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

fn fingerprint_row(row: &rusqlite::Row<'_>) -> Result<Fingerprint> {
    let hashes: Vec<u8> = row.get(2)?;
    let colors: Vec<u8> = row.get(3)?;
    ensure!(
        hashes.len() == 32 && colors.len() == 200,
        "Invalid comparison index"
    );
    Ok(Fingerprint {
        pixels: row.get(1)?,
        hashes: std::array::from_fn(|i| {
            u64::from_le_bytes(std::array::from_fn(|n| hashes[i * 8 + n]))
        }),
        colors,
    })
}

fn info(db: &Connection, asset: i64) -> Result<(Value, Fingerprint)> {
    let mut stmt = db.prepare(
        "SELECT a.id,v.pixels,v.hashes,v.colors,a.path,d.name,a.digest,a.preview,a.size,a.mtime
         FROM assets a JOIN drives d ON a.drive=d.id
         JOIN visual_fingerprints v ON v.asset=a.id AND v.preview=a.preview
         WHERE a.id=? AND a.present=1 AND v.pixels IS NOT NULL",
    )?;
    let mut rows = stmt.query([asset])?;
    let row = rows
        .next()?
        .context("The previews changed. Reload Similar Copies.")?;
    let data = json!({"id":asset,"path":row.get::<_,String>(4)?, "drive":row.get::<_,String>(5)?,
        "digest":row.get::<_,Option<String>>(6)?,"preview":row.get::<_,String>(7)?,
        "size":row.get::<_,Option<i64>>(8)?,"mtime":row.get::<_,Option<i64>>(9)?});
    Ok((data, fingerprint_row(row)?))
}

// Recheck the actual pair, independent of its current position in the rankings.
// The snapshot token guards against stale tabs across rescans and relinks.
fn pair(db: &Connection, left: i64, right: i64) -> Result<Value> {
    let (a, first) = info(db, left)?;
    let (b, second) = info(db, right)?;
    let exact = a["digest"]
        .as_str()
        .zip(b["digest"].as_str())
        .is_some_and(|(x, y)| x.len() == 64 && x.eq_ignore_ascii_case(y));
    let token = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(
            &a,
            &b,
            &first.pixels,
            &second.pixels
        ))?)
    );
    let (reason, rotation) = if exact {
        ("Same file contents", 0)
    } else if first.pixels == second.pixels {
        ("Same preview pixels", 0)
    } else {
        let turns = second
            .hashes
            .iter()
            .enumerate()
            .map(|(turns, hash)| ((first.hashes[0] ^ hash).count_ones(), turns))
            .filter(|&(bits, turns)| bits <= 4 && compatible(&first.colors, &second.colors, turns))
            .min()
            .context("The comparison changed. Reload Similar Copies.")?
            .1;
        (
            if turns == 0 {
                "Similar appearance"
            } else {
                "Rotated match"
            },
            turns * 90,
        )
    };
    Ok(json!({"photos":[a,b],"reason":reason,"rotation":rotation,"exact":exact,"token":token}))
}

pub fn review(db: &mut Connection, data: &Value) -> Result<Value> {
    let left = data["left"].as_i64().context("Missing first photo")?;
    let right = data["right"].as_i64().context("Missing second photo")?;
    ensure!(left > 0 && left < right, "Invalid photo pair");
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let current = pair(&tx, left, right)?;
    ensure!(
        current["exact"] != true,
        "Exact duplicates cannot be dismissed"
    );
    ensure!(
        current["token"] == data["token"],
        "The photos changed. Reload Similar Copies."
    );
    let previews = &current["photos"];
    let args = (
        left,
        right,
        text(&previews[0]["preview"]),
        text(&previews[1]["preview"]),
    );
    let changed = match text(&data["action"]) {
        "dismiss" => tx.execute(
            "INSERT INTO dismissed_copies(left_id,right_id,left_preview,right_preview)
            VALUES(?,?,?,?) ON CONFLICT(left_id,right_id) DO NOTHING",
            args,
        )?,
        "restore" => tx.execute(
            "DELETE FROM dismissed_copies WHERE left_id=? AND right_id=?
            AND left_preview=? AND right_preview=?",
            args,
        )?,
        _ => anyhow::bail!("Choose Dismiss or Restore"),
    };
    ensure!(
        changed == 1,
        "This pair was already reviewed. Reload Similar Copies."
    );
    tx.commit()?;
    Ok(json!({"updated":changed}))
}

fn dismissed(db: &Connection) -> Result<BTreeSet<(i64, i64)>> {
    // Recheck both preview keys and checksums even if a different client
    // imported the catalogue without running our invalidation trigger.
    let mut stmt = db.prepare(
        "SELECT p.left_id,p.right_id FROM dismissed_copies p
        JOIN assets a ON a.id=p.left_id AND a.preview=p.left_preview AND a.present=1
        JOIN assets b ON b.id=p.right_id AND b.preview=p.right_preview AND b.present=1
        JOIN visual_fingerprints x ON x.asset=a.id AND x.preview=a.preview AND x.pixels IS NOT NULL
        JOIN visual_fingerprints y ON y.asset=b.id AND y.preview=b.preview AND y.pixels IS NOT NULL
        WHERE a.digest IS NULL OR b.digest IS NULL OR length(a.digest)<>64
          OR a.digest<>b.digest COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn page(_dir: &Path, conn: &Connection, q: &Value) -> Result<Value> {
    let snapshot = conn.unchecked_transaction()?;
    let db = &snapshot;
    let offset = text(&q["offset"])
        .parse::<usize>()
        .unwrap_or_default()
        .min(1_000_000_000);
    let hidden = q["dismissed"] == "1";
    let mut search = Search {
        dismissed: dismissed(db)?,
        ..Default::default()
    };
    let mut originals = HashMap::new();
    let mut results = Vec::new();
    let mut suggested = 0;
    let mut skipped = 0;
    let mut checked = 0;
    let mut stmt = db.prepare(
        "SELECT v.asset,v.pixels,v.hashes,v.colors,a.digest FROM visual_fingerprints v
        JOIN assets a ON a.id=v.asset AND a.preview=v.preview WHERE a.present=1 ORDER BY v.asset",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if row.get_ref(1)?.data_type() == rusqlite::types::Type::Null {
            skipped += 1;
            continue;
        }
        let asset = row.get(0)?;
        let fp = fingerprint_row(row)?;
        checked += 1;
        let visual = search.add(asset, fp.pixels, fp.hashes, fp.colors);
        // A whole-file match always wins, even when several unrelated
        // originals happen to render the same preview.
        let exact = row
            .get::<_, Option<String>>(4)?
            .filter(|h| h.len() == 64)
            .map(|h| *originals.entry(h.to_ascii_lowercase()).or_insert(asset))
            .filter(|&other| other != asset);
        if let Some(other) = exact.or_else(|| visual.map(|v| v.0)) {
            if !hidden && suggested >= offset && results.len() < PAGE {
                results.push(pair(db, other, asset)?);
            }
            suggested += 1;
        }
    }
    let count = search.dismissed.len();
    if hidden {
        for &(left, right) in search.dismissed.iter().skip(offset).take(PAGE) {
            results.push(pair(db, left, right)?);
        }
    }
    Ok(
        json!({"pairs":results,"matches":if hidden {count}else{suggested},
        "suggested":suggested,"dismissed":count,"hidden":hidden,"skipped":skipped,"checked":checked,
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
            include_str!("../../../../../kehpt/ui/templates/duplicates.html"),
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

    fn review_catalog(db: &Connection, count: i64) -> Result<()> {
        db.execute_batch("PRAGMA foreign_keys=ON;")?;
        db.execute_batch(include_str!("../catalog.sql"))?;
        db.execute("INSERT INTO drives(id,name) VALUES(1,'Studio')", [])?;
        for id in 1..=count {
            let preview = format!("frame-{id}.jpg");
            db.execute(
                "INSERT INTO assets(id,drive,path,preview,present) VALUES(?,1,?,?,1)",
                params![id, preview, preview],
            )?;
            db.execute(
                "INSERT INTO visual_fingerprints(asset,preview,pixels,hashes,colors)
                VALUES(?,?,'same pixels',zeroblob(32),zeroblob(200))",
                params![id, preview],
            )?;
        }
        Ok(())
    }

    fn decision(pair: &Value, action: &str) -> Value {
        json!({"action":action,"left":pair["photos"][0]["id"],
            "right":pair["photos"][1]["id"],"token":pair["token"]})
    }

    #[test]
    fn dismissed_pairs_survive_reopen_and_can_be_restored_without_changing_assets() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let file = dir.join("catalog.sqlite3");
        let mut db = Connection::open(&file)?;
        review_catalog(&db, 3)?;
        let before = rows(&db, "SELECT * FROM assets ORDER BY id", [])?;
        let results = page(dir, &db, &json!({}))?;
        let dismiss = decision(&results["pairs"][0], "dismiss");
        assert_eq!(review(&mut db, &dismiss)?["updated"], 1);
        assert!(review(&mut db, &dismiss).is_err());
        drop(db);
        let mut db = Connection::open(&file)?;
        let suggestions = page(dir, &db, &json!({}))?;
        assert_eq!(suggestions["suggested"], 1);
        assert_eq!(suggestions["pairs"][0]["photos"][1]["id"], 3);
        let hidden = page(dir, &db, &json!({"dismissed":"1"}))?;
        assert_eq!(hidden["matches"], 1);
        assert_eq!(hidden["pairs"][0]["photos"][1]["id"], 2);
        let mut templates = minijinja::Environment::new();
        templates.add_template(
            "duplicates.html",
            include_str!("../../../../../kehpt/ui/templates/duplicates.html"),
        )?;
        let html = templates.get_template("duplicates.html")?.render(&hidden)?;
        assert!(html.contains("Restore Pair") && !html.contains("Dismiss Pair"));
        let restore = decision(&hidden["pairs"][0], "restore");
        review(&mut db, &restore)?;
        assert!(review(&mut db, &restore).is_err());
        assert_eq!(page(dir, &db, &json!({}))?["matches"], 2);
        assert_eq!(rows(&db, "SELECT * FROM assets ORDER BY id", [])?, before);
        Ok(())
    }

    #[test]
    fn either_changed_preview_expires_dismissal_and_rejects_stale_browser_requests() -> Result<()> {
        let dir = Path::new(".");
        for id in [1, 2] {
            let mut db = Connection::open_in_memory()?;
            review_catalog(&db, 2)?;
            let dismiss = decision(&pair(&db, 1, 2)?, "dismiss");
            review(&mut db, &dismiss)?;
            db.execute("UPDATE assets SET present=0 WHERE id=?", [id])?;
            assert!(dismissed(&db)?.is_empty());
            db.execute("UPDATE assets SET present=1 WHERE id=?", [id])?;
            assert_eq!(dismissed(&db)?.len(), 1);
            db.execute(
                "UPDATE assets SET preview='replacement.jpg' WHERE id=?",
                [id],
            )?;
            assert_eq!(
                db.query_row("SELECT count(*) FROM dismissed_copies", [], |r| r
                    .get::<_, i64>(0))?,
                0
            );
            db.execute(
                "INSERT INTO visual_fingerprints(asset,preview,pixels,hashes,colors)
                VALUES(?,'replacement.jpg','same pixels',zeroblob(32),zeroblob(200))",
                [id],
            )?;
            assert!(review(&mut db, &dismiss).is_err());
            assert_eq!(page(dir, &db, &json!({}))?["matches"], 1);
            let mut invalid = decision(&pair(&db, 1, 2)?, "delete");
            assert!(review(&mut db, &invalid).is_err());
            invalid["action"] = json!("dismiss");
            invalid["left"] = json!(2);
            assert!(review(&mut db, &invalid).is_err());
            assert!(dismissed(&db)?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn rejecting_one_perceptual_pair_keeps_the_next_eligible_candidate() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        review_catalog(&db, 3)?;
        let colors = fingerprint(&scene()).colors;
        // Equal color signatures and one differing bit between adjacent frames.
        for (id, hash) in [(1, 0_u64), (2, 1), (3, 3)] {
            let bytes = hash.to_le_bytes().repeat(4);
            db.execute(
                "UPDATE visual_fingerprints SET pixels=?,hashes=?,colors=? WHERE asset=?",
                params![format!("pixels-{id}"), bytes, colors, id],
            )?;
        }
        let dir = Path::new(".");
        let start = page(dir, &db, &json!({}))?;
        let nearest = &start["pairs"][1];
        assert_eq!(nearest["reason"], "Similar appearance");
        assert_eq!(nearest["photos"][0]["id"], 2);
        review(&mut db, &decision(nearest, "dismiss"))?;
        let after = page(dir, &db, &json!({}))?;
        assert_eq!(after["dismissed"], 1);
        assert_eq!(after["suggested"], 2);
        assert_eq!(after["pairs"][1]["photos"][0]["id"], 1);
        assert_eq!(after["pairs"][1]["photos"][1]["id"], 3);
        Ok(())
    }

    #[test]
    fn checksum_matches_take_priority_even_if_older_catalogue_hid_the_pair() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        review_catalog(&db, 3)?;
        let old = decision(&pair(&db, 2, 3)?, "dismiss");
        review(&mut db, &old)?;
        db.execute(
            "UPDATE assets SET digest=? WHERE id IN (2,3)",
            ["a".repeat(64)],
        )?;
        // Simulate a stale decision imported by a different client.
        db.execute(
            "INSERT INTO dismissed_copies VALUES(2,3,'frame-2.jpg','frame-3.jpg')",
            [],
        )?;
        let list = page(Path::new("."), &db, &json!({}))?;
        assert_eq!(list["dismissed"], 0);
        let exact = &list["pairs"][1];
        assert_eq!(exact["exact"], true);
        assert_eq!(exact["photos"][0]["id"], 2);
        assert_eq!(exact["photos"][1]["id"], 3);
        let request = decision(exact, "dismiss");
        db.execute("DELETE FROM dismissed_copies", [])?;
        assert!(review(&mut db, &request).is_err());
        assert!(dismissed(&db)?.is_empty());
        let mut templates = minijinja::Environment::new();
        templates.add_template(
            "duplicates.html",
            include_str!("../../../../../kehpt/ui/templates/duplicates.html"),
        )?;
        let html = templates.get_template("duplicates.html")?.render(&list)?;
        assert_eq!(html.matches("Dismiss Pair").count(), 1);
        assert!(html.contains("Same file contents"));
        Ok(())
    }
}
