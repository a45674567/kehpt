//! Private face groups on cached previews. Visual similarity is a browsing
//! aid only. A group membership is always a photographer's explicit choice.
pub mod duplicates;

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
    crate::transfer::progress("Finding faces", 0, items.len(), 0);
    for (i, item) in items.iter().enumerate() {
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
        crate::transfer::progress("Finding faces", i + 1, items.len(), 0);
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
    let rejected = q["rejected"] == "1";
    let excluded = q["excluded"] == "1";
    let reference = q["like"]
        .as_str()
        .filter(|v| !v.is_empty())
        .map(str::parse::<i64>)
        .transpose()?;
    ensure!(!excluded || reference.is_some(), "Choose a reference first");
    let offset = text(&q["offset"])
        .parse::<i64>()
        .unwrap_or_default()
        .clamp(0, 1_000_000_000);
    let mut anchor = Value::Null;
    let order = if let Some(id) = reference {
        anchor = rows(
            db,
            &format!(
                "SELECT f.id,f.revision,f.person,f.signature {FROM}
            WHERE f.id=? AND NOT EXISTS(SELECT 1 FROM rejected_faces WHERE face=f.id)"
            ),
            [id],
        )?
        .pop()
        .context("Reference no longer available")?;
        let hash = int(&anchor["signature"]);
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
          AND EXISTS(SELECT 1 FROM rejected_faces WHERE face=f.id)=?5
          AND EXISTS(SELECT 1 FROM face_exclusions WHERE anchor=min(?4,f.id)
                      AND candidate=max(?4,f.id))=?6
        ORDER BY (f.id IS ?4) DESC,{order} f.id LIMIT 61 OFFSET ?3"
        ),
        params![person, unnamed, offset, reference, rejected, excluded],
    )?;
    let more = list.len() > 60;
    list.truncate(60);
    let groups = rows(
        db,
        &format!(
            "SELECT f.person AS name,count(distinct f.asset) photos
        {FROM} WHERE f.person IS NOT NULL GROUP BY f.person ORDER BY f.person"
        ),
        [],
    )?;
    let hidden: i64 = db.query_row(
        &format!(
            "SELECT count(*) {FROM}
        JOIN rejected_faces r ON r.face=f.id"
        ),
        [],
        |r| r.get(0),
    )?;
    Ok(
        json!({"faces":list,"groups":groups,"person":person,"reference":reference,
        "anchor":anchor,"rejected":rejected,"excluded":excluded,"hidden":hidden,
        "unnamed":unnamed,"offset":offset,"more":more}),
    )
}

pub fn assign(conn: &mut Connection, data: &Value) -> Result<Value> {
    let selection = data["selection"].as_array().context("Select faces")?;
    ensure!((1..=60).contains(&selection.len()), "Select up to 60 faces");
    let action = data.get("action").map_or("name", text);
    let tx = conn.transaction_with_behavior(Immediate)?;
    let mut anchor = 0;
    let mut label: Option<String> = None;
    match action {
        "confirm" | "exclude" | "undo" => {
            anchor = data["anchor"]["id"]
                .as_i64()
                .context("Choose a reference")?;
            let revision = data["anchor"]["revision"]
                .as_i64()
                .context("Missing reference revision")?;
            label = tx
                .query_row(
                    &format!(
                        "SELECT f.person {FROM} WHERE f.id=? AND f.revision=?
                   AND NOT EXISTS(SELECT 1 FROM rejected_faces WHERE face=f.id)"
                    ),
                    params![anchor, revision],
                    |r| r.get(0),
                )
                .context("Reference changed. Reload People and try again.")?;
            ensure!(
                action != "confirm" || label.is_some(),
                "Name the reference first"
            );
        }
        "name" => {
            let name = data["name"].as_str().context("Expected a name")?.trim();
            ensure!(
                name.chars().count() <= 80 && !name.chars().any(char::is_control),
                "Use a name up to 80 characters"
            );
            label = (!name.is_empty()).then(|| name.into());
        }
        "reject" | "restore" => {}
        _ => anyhow::bail!("Unknown face review action"),
    }
    for face in selection {
        let id = face["id"].as_i64().context("Invalid face")?;
        let revision = face["revision"].as_i64().context("Invalid revision")?;
        ensure!(
            id != anchor,
            "Select other faces to compare with this reference"
        );
        let n = tx.execute(
            "UPDATE face_regions SET revision=revision+1 WHERE id=? AND revision=?
             AND asset IN (SELECT a.id FROM assets a JOIN face_scans s
                           ON s.asset=a.id AND a.preview=s.preview WHERE a.present=1)
             AND EXISTS(SELECT 1 FROM rejected_faces WHERE face=face_regions.id)=?",
            params![id, revision, action == "restore"],
        )?;
        ensure!(
            n == 1,
            "Face selection changed. Reload People and try again."
        );
        let pair = [id.min(anchor), id.max(anchor)];
        match action {
            "exclude" => {
                ensure!(
                    tx.execute(
                        "INSERT OR IGNORE INTO face_exclusions(anchor,candidate)
                    SELECT ?,? WHERE NOT EXISTS(SELECT 1 FROM face_regions
                    WHERE id=? AND person=?)",
                        params![pair[0], pair[1], id, label]
                    )? == 1,
                    "Already reviewed. Remove a confirmed name before rejecting a match."
                );
            }
            "undo" => {
                ensure!(
                    tx.execute(
                        "DELETE FROM face_exclusions WHERE anchor=? AND candidate=?",
                        pair
                    )? == 1,
                    "This match is no longer rejected"
                );
            }
            "reject" => {
                ensure!(
                    tx.execute(
                        "INSERT INTO rejected_faces(face)
                    SELECT id FROM face_regions WHERE id=? AND person IS NULL",
                        [id]
                    )? == 1,
                    "Remove a confirmed name before marking it as a false detection"
                );
            }
            "restore" => {
                tx.execute("DELETE FROM rejected_faces WHERE face=?", [id])?;
            }
            _ => {
                ensure!(
                    tx.execute(
                        "UPDATE face_regions SET person=? WHERE id=?
                    AND (?=0 OR person IS NULL)",
                        params![label, id, action == "confirm"]
                    )? == 1,
                    "Only confirm unnamed matches. Remove previous names first."
                );
                // An explicit correction supersedes earlier rejected matches to this group.
                tx.execute(
                    "DELETE FROM face_exclusions WHERE
                    (anchor=?1 AND candidate IN (SELECT id FROM face_regions WHERE person=?2))
                    OR (candidate=?1 AND anchor IN (SELECT id FROM face_regions WHERE person=?2))",
                    params![id, label],
                )?;
            }
        }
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

#[cfg(test)]
mod review_tests {
    use super::*;

    fn catalog() -> Result<Connection> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA foreign_keys=ON;")?;
        db.execute_batch(include_str!("catalog.sql"))?;
        db.execute_batch(
            "INSERT INTO drives(id,name) VALUES(1,'Studio');
          INSERT INTO assets(id,drive,path,preview,present) VALUES
            (1,1,'one.jpg','a.jpg',1),(2,1,'two.jpg','b.jpg',1);
          INSERT INTO face_scans VALUES(1,'a.jpg',90,90),(2,'b.jpg',90,90);
          INSERT INTO face_regions(id,asset,x,y,width,height,signature,person) VALUES
            (1,1,1,2,10,10,12,'A & B'),(2,2,2,3,10,10,13,NULL),(3,2,3,4,10,10,15,NULL);",
        )?;
        Ok(db)
    }

    #[test]
    fn face_review_excludes_only_the_chosen_pair_and_confirms_explicitly() -> Result<()> {
        let mut db = catalog()?;
        let action = |name: &str, revision: i64| {
            json!({"action":name,
            "anchor":{"id":1,"revision":0},"selection":[{"id":2,"revision":revision}]})
        };
        assign(&mut db, &action("exclude", 0))?;
        let list = page(&db, &json!({"like":"1"}))?;
        assert_eq!(list["faces"][1]["id"], 3);
        assert!(list["faces"][2].is_null());
        assert_eq!(
            page(&db, &json!({"like":"2","excluded":"1"}))?["faces"][0]["id"],
            1
        );
        assert_eq!(page(&db, &json!({"unnamed":"1"}))?["faces"][0]["id"], 2);
        assert!(assign(&mut db, &action("confirm", 0)).is_err());
        let mut templates = minijinja::Environment::new();
        templates.add_template(
            "people.html",
            include_str!("../../../../kehpt/ui/templates/people.html"),
        )?;
        let html = templates.get_template("people.html")?.render(list)?;
        assert!(html.contains("Confirm as A &amp; B") && html.contains("Different person"));
        assign(&mut db, &action("undo", 1))?;
        assign(&mut db, &action("confirm", 2))?;
        assert_eq!(page(&db, &json!({}))?["groups"][0]["photos"], 2);
        assert!(assign(&mut db, &action("exclude", 3)).is_err());
        Ok(())
    }

    #[test]
    fn false_detections_are_restorable_and_rescan_clears_the_review() -> Result<()> {
        let mut db = catalog()?;
        let review =
            |action: &str, rev: i64| json!({"action":action,"selection":[{"id":3,"revision":rev}]});
        assign(&mut db, &review("reject", 0))?;
        assert_eq!(page(&db, &json!({"rejected":"1"}))?["faces"][0]["id"], 3);
        assert_eq!(
            page(&db, &json!({"unnamed":"1"}))?["faces"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assign(&mut db, &review("restore", 1))?;
        assert_eq!(page(&db, &json!({}))?["hidden"], 0);
        assign(&mut db, &review("reject", 2))?;
        assign(
            &mut db,
            &json!({"action":"exclude","anchor":{"id":1,"revision":0},
            "selection":[{"id":2,"revision":0}]}),
        )?;
        db.execute("UPDATE assets SET preview='changed.jpg' WHERE id=2", [])?;
        let count: i64 = db.query_row(
            "SELECT (SELECT count(*) FROM rejected_faces)+
            (SELECT count(*) FROM face_exclusions)",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
        Ok(())
    }
}
