//! Private face groups on cached previews. Visual similarity is a browsing
//! aid only. A group membership is always a photographer's explicit choice.
use crate::{faces, models, photo, storage::*};
use anyhow::{ensure, Context, Result};
use image::imageops;
use rusqlite::{params, Connection, TransactionBehavior::Immediate};
use serde_json::{json, Value};
use std::path::Path;

pub fn index(dir: &Path, conn: &mut Connection, drive: Option<&str>, clear: bool) -> Result<Value> {
    let drive_id: Option<i64> = drive
        .map(|name| conn.query_row("SELECT id FROM drives WHERE name=?", [name], |r| r.get(0)))
        .transpose()
        .context("Unknown drive")?;
    if clear {
        let id = drive_id.context("Specify --drive to clear its face groups")?;
        let count = conn.execute(
            "DELETE FROM face_scans WHERE asset IN (SELECT id FROM assets WHERE drive=?)",
            [id],
        )?;
        return Ok(json!({"cleared":count}));
    }
    let items=rows(conn,"SELECT a.id,a.preview FROM assets a LEFT JOIN face_scans s ON s.asset=a.id AND s.preview=a.preview
           WHERE a.present=1 AND a.preview IS NOT NULL AND s.asset IS NULL AND (?1 IS NULL OR a.drive=?1) ORDER BY a.id",[drive_id])?;
    let mut total = 0;
    for item in &items {
        let id = int(&item["id"]);
        let name = text(&item["preview"]);
        let im = models::cached_image(dir, name)?;
        let (boxes, _, _) = faces::detect(&im);
        let tx = conn.transaction_with_behavior(Immediate)?;
        tx.execute(
            "DELETE FROM face_scans WHERE asset=? AND preview<>?",
            params![id, name],
        )?;
        ensure!(tx.execute("INSERT INTO face_scans(asset,preview,pixels_w,pixels_h) SELECT id,preview,?,? FROM assets WHERE id=? AND present=1 AND preview=?
                 ON CONFLICT(asset) DO NOTHING",
                 params![im.width(),im.height(),id,name])?==1,"Catalogue changed while finding faces. Run again.");
        for (x, y, w, h) in boxes {
            if w == 0 || h == 0 {
                continue;
            }
            let crop = imageops::crop_imm(&im, x, y, w, h).to_image();
            let signature = photo::phash(&crop) as i64;
            tx.execute(
                "INSERT INTO face_regions(asset,x,y,width,height,signature) VALUES(?,?,?,?,?,?)",
                params![id, x, y, w, h, signature],
            )?;
            total += 1;
        }
        tx.commit()?;
    }
    Ok(json!({"indexed":items.len(),"faces":total}))
}

const FROM:&str="FROM face_regions f JOIN face_scans s ON s.asset=f.asset
  JOIN assets a ON a.id=s.asset AND a.preview=s.preview AND a.present=1 JOIN drives d ON d.id=a.drive";

pub fn crop(dir: &Path, db: &Connection, id: i64) -> Result<Vec<u8>> {
    let (name, x, y, w, h): (String, u32, u32, u32, u32) = db.query_row(
        &format!("SELECT s.preview,f.x,f.y,f.width,f.height {FROM} WHERE f.id=?"),
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let im = models::cached_image(dir, &name)?;
    ensure!(
        w > 0 && h > 0 && x.saturating_add(w) <= im.width() && y.saturating_add(h) <= im.height(),
        "Invalid face crop"
    );
    let left = x.saturating_sub(w / 5);
    let top = y.saturating_sub(h / 5);
    let right = (x + w + w / 5).min(im.width());
    let bottom = (y + h + h / 5).min(im.height());
    photo::jpeg(
        &imageops::crop_imm(&im, left, top, right - left, bottom - top).to_image(),
        90,
    )
}

/// Compare each confirmed crop with labelled crops from other photographs.
/// Use the browser's hash distance and face ID tie-break. Group numbers are
/// local to this query and are never written to the evaluation report.
pub fn evaluate(db: &Connection, drive: &str, k: usize) -> Result<Value> {
    let mut stmt = db.prepare(&format!(
        "SELECT f.id,f.asset,f.signature,dense_rank() OVER (ORDER BY f.person)
         {FROM} WHERE d.name=? AND f.person IS NOT NULL ORDER BY f.id LIMIT 5001"
    ))?;
    let faces = stmt
        .query_map([drive], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(
        faces.len() <= 5000,
        "Use a smaller People evaluation set (up to 5,000 labelled faces)"
    );
    let groups = faces.iter().map(|f| f.3).max().unwrap_or_default();
    ensure!(
        groups >= 2,
        "Confirm at least two different people on the reference drive"
    );
    let (mut eligible, mut first, mut found) = (0, 0, 0);
    for &(_, asset, signature, person) in &faces {
        let mut nearest = None;
        for &(id, photo, hash, label) in &faces {
            if photo != asset && label == person {
                let key = (crop_distance(signature, hash), id);
                nearest = Some(nearest.map_or(key, |previous| key.min(previous)));
            }
        }
        let Some(target) = nearest else { continue };
        let before = faces
            .iter()
            .filter(|&&(id, photo, hash, _)| {
                photo != asset && (crop_distance(signature, hash), id) < target
            })
            .take(k)
            .count();
        eligible += 1;
        first += i32::from(before == 0);
        found += i32::from(before < k);
    }
    ensure!(
        eligible > 0,
        "Confirm the same person on at least two different photos"
    );
    Ok(
        json!({"labelled_faces":faces.len(),"groups":groups,"eligible":eligible,"k":k,
        "top_one":f64::from(first)/f64::from(eligible),"hit_rate":f64::from(found)/f64::from(eligible)}),
    )
}

fn crop_distance(a: i64, b: i64) -> i64 {
    (a ^ b).count_ones() as i64
}

pub fn page(db: &Connection, q: &Value) -> Result<Value> {
    let person = q["person"].as_str().filter(|v| !v.is_empty());
    let unnamed = q["unnamed"] == "1";
    let reference = q["like"]
        .as_str()
        .filter(|v| !v.is_empty())
        .map(str::parse::<i64>)
        .transpose()?;
    let offset = text(&q["offset"])
        .parse::<i64>()
        .unwrap_or_default()
        .clamp(0, 1_000_000_000);
    let order = if let Some(id) = reference {
        let hash: i64 = db
            .query_row(
                &format!("SELECT signature {FROM} WHERE f.id=?"),
                [id],
                |r| r.get(0),
            )
            .context("Reference no longer available")?;
        db.create_scalar_function(
            "crop_distance",
            1,
            rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            move |ctx| Ok(crop_distance(ctx.get::<i64>(0)?, hash)),
        )?;
        "crop_distance(f.signature),"
    } else {
        ""
    };
    let mut list = rows(
        db,
        &format!(
            "SELECT f.id,f.revision,f.person,a.path,d.name source,a.id asset {FROM}
        WHERE (?1 IS NULL OR f.person=?1) AND (?2=0 OR f.person IS NULL)
        ORDER BY (f.id IS ?4) DESC,{order} f.id LIMIT 61 OFFSET ?3"
        ),
        params![person, unnamed, offset, reference],
    )?;
    let more = list.len() > 60;
    list.truncate(60);
    let groups=rows(db,&format!("SELECT f.person AS name,count(distinct f.asset) photos {FROM} WHERE f.person IS NOT NULL GROUP BY f.person ORDER BY f.person"),[])?;
    Ok(
        json!({"faces":list,"groups":groups,"person":person,"reference":reference,"unnamed":unnamed,"offset":offset,"more":more}),
    )
}

pub fn assign(conn: &mut Connection, data: &Value) -> Result<Value> {
    let selection = data["selection"].as_array().context("Select faces")?;
    ensure!((1..=60).contains(&selection.len()), "Select up to 60 faces");
    let name = data["name"].as_str().context("Expected a name")?.trim();
    ensure!(
        name.chars().count() <= 80 && !name.chars().any(char::is_control),
        "Use a name up to 80 characters"
    );
    let person = (!name.is_empty()).then_some(name);
    let tx = conn.transaction_with_behavior(Immediate)?;
    for face in selection {
        let id = face["id"].as_i64().context("Invalid face")?;
        let revision = face["revision"].as_i64().context("Invalid revision")?;
        let n=tx.execute("UPDATE face_regions SET person=?,revision=revision+1 WHERE id=? AND revision=? AND asset IN
        (SELECT a.id FROM assets a JOIN face_scans s ON s.asset=a.id AND a.preview=s.preview WHERE a.present=1)",params![person,id,revision])?;
        ensure!(
            n == 1,
            "Face selection changed. Reload People and try again."
        );
    }
    tx.commit()?;
    Ok(json!({"updated":selection.len()}))
}

/// A single read snapshot binds confirmed groups to deep-scanned originals.
/// Emit only gallery-local numbers and fractional rectangles on issued photos.
pub struct ProofGroups {
    conn: Connection,
    groups: std::collections::HashMap<String, usize>,
}
impl ProofGroups {
    pub fn open() -> Result<Self> {
        let dir = std::env::var_os("KEHPT_CATALOG")
            .map(std::path::PathBuf::from)
            .unwrap_or(home()?.join("catalog"));
        let conn = crate::recovery::existing(&root(&dir)?, true, true)
            .context("Open Library and name faces from a deep scan first")?;
        conn.execute_batch("BEGIN DEFERRED")?;
        Ok(Self {
            conn,
            groups: Default::default(),
        })
    }
    pub fn for_photo(&mut self, hash: &str) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        let data = rows(
            &self.conn,
            &format!(
                "SELECT lower(f.person) label,f.x,f.y,f.width,f.height,s.pixels_w,s.pixels_h
           {FROM} WHERE a.depth='deep' AND a.digest=? AND f.person IS NOT NULL ORDER BY f.id"
            ),
            [hash],
        )
        .context("Find faces in deep-scanned previews first")?;
        let mut found = std::collections::HashSet::new();
        for row in data {
            let key = text(&row["label"]);
            if !found.insert(key.to_owned()) {
                continue;
            }
            let next = self.groups.len() + 1;
            let group = *self.groups.entry(key.to_owned()).or_insert(next);
            let w = number(&row["pixels_w"]);
            let h = number(&row["pixels_h"]);
            let x = number(&row["x"]);
            let y = number(&row["y"]);
            let width = number(&row["width"]);
            let height = number(&row["height"]);
            ensure!(
                x >= 0.
                    && y >= 0.
                    && width > 0.
                    && height > 0.
                    && x + width <= w
                    && y + height <= h,
                "Invalid face region"
            );
            out.push(json!({"group":group,"x":x/w,"y":y/h,"w":width/w,"h":height/h}));
        }
        Ok(out)
    }
}
