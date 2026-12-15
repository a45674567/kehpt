//! Searches with extra constraints live in separate tables. A client which
//! doesn't understand a constraint should never run a broader search instead.
use super::{source, Find};
use crate::{models, storage::*};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const BINS: &str = "
 SELECT name,query,mode,drive,folder,album,duplicates,similar,reference_key,negative
 FROM visual_searches
 UNION ALL
 SELECT f.name,f.query,f.mode,f.drive,f.folder,f.album,f.duplicates,NULL,NULL,NULL
 FROM filtered_searches f
 WHERE NOT EXISTS (SELECT 1 FROM visual_searches v WHERE v.name=f.name)
 UNION ALL
 SELECT s.name,s.query,m.mode,NULL,NULL,NULL,NULL,NULL,NULL,NULL
 FROM searches s LEFT JOIN search_modes m USING(name)
 WHERE NOT EXISTS (SELECT 1 FROM filtered_searches f WHERE f.name=s.name)
   AND NOT EXISTS (SELECT 1 FROM visual_searches v WHERE v.name=s.name)";

pub(crate) fn bins(db: &Connection) -> Result<Vec<Value>> {
    rows(db, &format!("{BINS} ORDER BY name COLLATE NOCASE"), [])
}

// The drive's mount point may change. Neither it nor a file's original path is
// sent to the browser. Strictly bind the relative path and the scanned revision.
pub(crate) fn reference_key(row: &Value) -> String {
    let data = json!([
        row["id"],
        row["drive"],
        row["path"],
        row["size"],
        row["mtime"],
        row["digest"],
        row["preview"],
        row["phash"],
        row["rgb"]
    ]);
    format!("{:x}", Sha256::digest(data.to_string().as_bytes()))
}

fn current_reference(
    db: &Connection,
    id: i64,
    expected: Option<&str>,
    semantic: bool,
) -> Result<String> {
    let row = rows(
        db,
        "SELECT a.*,d.root,d.name source FROM assets a JOIN drives d ON d.id=a.drive
        WHERE a.id=? AND a.present=1 AND a.preview IS NOT NULL",
        [id],
    )?
    .pop()
    .context("Reference photo missing. Rescan the source or choose another photo.")?;
    let key = reference_key(&row);
    ensure!(
        expected.is_none_or(|prior| prior == key),
        "The reference photo has changed. Choose it again and save a new search."
    );
    // A disconnected drive is supported. If mounted, don't mistake deletion
    // or replacement since the last scan for the original reference.
    if Path::new(text(&row["root"])).is_dir() {
        source(&row).context("Reference photo missing or changed. Rescan this source.")?;
    }
    if semantic {
        models::reference(db, id)?;
    } else {
        u64::from_str_radix(text(&row["phash"]), 16).context("Reference needs a fresh preview")?;
        let _: [f64; 3] =
            serde_json::from_str(text(&row["rgb"])).context("Reference needs a fresh preview")?;
    }
    Ok(key)
}

pub(crate) fn bind_reference(db: &Connection, f: &mut Find) -> Result<()> {
    if let Some(id) = f.similar {
        f.reference_key = Some(current_reference(
            db,
            id,
            f.reference_key.as_deref(),
            f.semantic,
        )?);
    } else {
        ensure!(f.reference_key.is_none(), "Select a reference photo first");
    }
    Ok(())
}

pub(crate) fn load_search(db: &Connection, name: &str, f: &mut Find) -> Result<()> {
    ensure!(
        f.query.is_empty()
            && !f.semantic
            && f.similar.is_none()
            && f.negative.is_none()
            && f.reference_key.is_none(),
        "Choose a saved search or a query"
    );
    let row = rows(
        db,
        &format!("SELECT * FROM ({BINS}) WHERE name=? COLLATE NOCASE"),
        [name.trim()],
    )?
    .pop()
    .context("This saved search no longer exists.")?;
    f.query = text(&row["query"]).into();
    f.semantic = row["mode"] == "semantic";
    for (key, current) in [
        ("drive", &mut f.drive),
        ("folder", &mut f.folder),
        ("album", &mut f.album),
    ] {
        if let Some(stored) = row[key].as_str() {
            ensure!(
                current.as_deref().is_none_or(|v| v == stored),
                "Conflicting saved {key} filter"
            );
            *current = Some(stored.to_owned());
        }
    }
    f.duplicates |= row["duplicates"] == "1";
    f.negative = row["negative"].as_str().map(str::to_owned);
    f.similar = row["similar"].as_i64();
    f.reference_key = row["reference_key"].as_str().map(str::to_owned);
    ensure!(
        f.similar.is_some() == f.reference_key.is_some(),
        "Incomplete reference in saved search"
    );
    bind_reference(db, f)
}

fn remove(db: &Connection, name: &str) -> Result<usize> {
    let plain = db.execute("DELETE FROM searches WHERE name=?", [name])?;
    let filtered = db.execute("DELETE FROM filtered_searches WHERE name=?", [name])?;
    let visual = db.execute("DELETE FROM visual_searches WHERE name=?", [name])?;
    Ok(plain + filtered + visual)
}

pub(crate) fn forget(db: &Connection, name: &str) -> Result<()> {
    let tx = db.unchecked_transaction()?;
    ensure!(remove(&tx, name.trim())? > 0, "Unknown saved search");
    tx.commit()?;
    Ok(())
}

pub(crate) fn save(db: &Connection, name: &str, f: &Find) -> Result<()> {
    ensure!(
        f.person.is_none() && f.place.is_none(),
        "Remove People and Places filters before saving"
    );
    let q = f.query.trim();
    let name = name.trim();
    let folder = f.folder.as_deref().filter(|p| !p.is_empty());
    let filtered = f.drive.is_some() || folder.is_some() || f.album.is_some() || f.duplicates;
    let negative = f
        .negative
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    ensure!(
        (1..=100).contains(&name.chars().count())
            && !name.chars().any(char::is_control)
            && (!q.is_empty() || f.similar.is_some() || filtered && !f.semantic)
            && q.chars().count() <= 500
            && q.split_whitespace().count() <= 30,
        "Supply a name and a query, reference photo or filter"
    );
    if let Some(avoid) = negative {
        ensure!(
            f.semantic && avoid.chars().count() <= 500 && !avoid.eq_ignore_ascii_case(q),
            "Use a different negative description in Photo Content, up to 500 characters."
        );
    }
    for field in [folder, f.drive.as_deref(), f.album.as_deref()]
        .into_iter()
        .flatten()
    {
        ensure!(
            !field.trim().is_empty() && field.len() <= 4096 && !field.chars().any(char::is_control),
            "Invalid search filter"
        );
    }
    let mode = f.semantic.then_some("semantic");
    let duplicates = f.duplicates.then_some("1");
    let tx = db.unchecked_transaction()?;
    ensure!(
        f.similar.is_some() == f.reference_key.is_some(),
        "Reopen the reference photo before saving"
    );
    if let Some(id) = f.similar {
        current_reference(&tx, id, f.reference_key.as_deref(), f.semantic)?;
    }
    remove(&tx, name)?;
    if f.similar.is_some() || negative.is_some() {
        tx.execute(
            "INSERT INTO visual_searches
             (name,query,mode,drive,folder,album,duplicates,similar,reference_key,negative)
             VALUES(?,?,?,?,?,?,?,?,?,?)",
            params![
                name,
                q,
                mode,
                f.drive,
                folder,
                f.album,
                duplicates,
                f.similar,
                f.reference_key,
                negative
            ],
        )?;
    } else if filtered {
        tx.execute(
            "INSERT INTO filtered_searches(name,query,mode,drive,folder,album,duplicates)
             VALUES(?,?,?,?,?,?,?)",
            params![name, q, mode, f.drive, folder, f.album, duplicates],
        )?;
    } else {
        tx.execute("INSERT INTO searches VALUES(?,?)", [name, q])?;
        if f.semantic {
            tx.execute("INSERT INTO search_modes VALUES(?,'semantic')", [name])?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Result<Connection> {
        let db = Connection::open_in_memory()?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
        db.execute_batch(include_str!("../catalog.sql"))?;
        db.execute_batch(
            "INSERT INTO drives(id,name,root) VALUES(1,'Trial','/missing-trial-device');
             INSERT INTO assets(id,drive,path,present,preview,phash,rgb,size,mtime,digest)
             VALUES(1,1,'Portrait.jpg',1,'old.jpg','10','[1,2,3]',8,12,'abc');",
        )?;
        let blob: Vec<u8> = [1.0_f32; 512]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        db.execute(
            "INSERT INTO photo_vectors VALUES(1,'old.jpg',?,?)",
            params![models::VERSION, blob],
        )?;
        Ok(db)
    }

    fn mixed(db: &Connection) -> Result<Find> {
        let mut f = Find {
            semantic: true,
            query: "night ceremony".into(),
            similar: Some(1),
            negative: Some("crowds".into()),
            drive: Some("Trial".into()),
            album: Some("Prints".into()),
            folder: Some("Event/".into()),
            duplicates: true,
            ..Default::default()
        };
        bind_reference(db, &mut f)?;
        Ok(f)
    }

    #[test]
    fn reference_and_negative_searches_round_trip_without_legacy_fallback() -> Result<()> {
        let db = catalogue()?;
        let f = mixed(&db)?;
        save(&db, "Ceremony", &f)?;
        let mut replay = Find::default();
        load_search(&db, "CEREMONY", &mut replay)?;
        assert_eq!(replay.query, f.query);
        assert!(replay.semantic && replay.duplicates);
        assert_eq!(replay.negative, f.negative);
        assert_eq!(replay.similar, f.similar);
        assert_eq!(replay.reference_key, f.reference_key);
        assert_eq!(replay.drive, f.drive);
        assert_eq!(replay.album, f.album);
        assert_eq!(replay.folder, f.folder);
        assert!(!db
            .prepare("SELECT name FROM searches UNION SELECT name FROM filtered_searches")?
            .exists([])?);
        assert!(load_search(
            &db,
            "ceremony",
            &mut Find {
                drive: Some("Other".into()),
                ..Default::default()
            }
        )
        .is_err());
        save(
            &db,
            "Ceremony",
            &Find {
                query: "wedding".into(),
                negative: Some("birds".into()),
                semantic: true,
                ..Default::default()
            },
        )?;
        let mut replay = Find::default();
        load_search(&db, "ceremony", &mut replay)?;
        assert!(replay.similar.is_none());
        assert_eq!(replay.negative.as_deref(), Some("birds"));
        assert!(save(
            &db,
            "Ceremony",
            &Find {
                negative: Some("birds".into()),
                semantic: true,
                ..Default::default()
            }
        )
        .is_err());
        assert_eq!(bins(&db)?.len(), 1);
        forget(&db, "CEREMONY")?;
        assert!(bins(&db)?.is_empty());
        Ok(())
    }

    #[test]
    fn stale_references_never_match_replacements_or_destroy_existing_searches() -> Result<()> {
        let db = catalogue()?;
        let f = mixed(&db)?;
        save(&db, "Example", &f)?;
        save(
            &db,
            "Old",
            &Find {
                query: "legacy".into(),
                ..Default::default()
            },
        )?;
        db.execute("UPDATE assets SET digest='changed' WHERE id=1", [])?;
        assert!(load_search(&db, "Example", &mut Find::default()).is_err());
        assert!(save(&db, "Old", &f).is_err());
        let mut old = Find::default();
        load_search(&db, "Old", &mut old)?;
        assert_eq!(old.query, "legacy");
        db.execute("UPDATE assets SET digest='abc',present=0 WHERE id=1", [])?;
        assert!(load_search(&db, "Example", &mut Find::default()).is_err());
        db.execute("UPDATE assets SET present=1 WHERE id=1", [])?;
        db.execute("UPDATE photo_vectors SET version='obsolete'", [])?;
        assert!(load_search(&db, "Example", &mut Find::default()).is_err());
        db.execute("UPDATE photo_vectors SET version=?", [models::VERSION])?;
        load_search(&db, "Example", &mut Find::default())?;
        db.execute("DELETE FROM assets WHERE id=1", [])?;
        assert!(load_search(&db, "Example", &mut Find::default()).is_err());
        forget(&db, "Example")?;
        Ok(())
    }

    #[test]
    fn saved_search_detects_missing_origin_on_mounted_drive_but_works_disconnected() -> Result<()> {
        let db = catalogue()?;
        let mut f = Find {
            similar: Some(1),
            ..Default::default()
        };
        bind_reference(&db, &mut f)?;
        save(&db, "Reference", &f)?;
        let mounted = tempfile::tempdir()?;
        db.execute(
            "UPDATE drives SET root=?",
            [mounted.path().canonicalize()?.to_string_lossy()],
        )?;
        assert!(load_search(&db, "Reference", &mut Find::default()).is_err());
        db.execute("UPDATE drives SET root='/missing-trial-device'", [])?;
        load_search(&db, "Reference", &mut Find::default())?;
        save(
            &db,
            "reference",
            &Find {
                drive: Some("Trial".into()),
                ..Default::default()
            },
        )?;
        let mut replay = Find::default();
        load_search(&db, "Reference", &mut replay)?;
        assert!(replay.similar.is_none() && !replay.semantic);
        assert_eq!(replay.drive.as_deref(), Some("Trial"));
        Ok(())
    }
}
