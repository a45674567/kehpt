//! Pair only one RAW and one JPEG with an exact stem in the same folder.
//! A case-folded collision would make XMP export ambiguous on other platforms.
use crate::{edit, storage::*};
use anyhow::{ensure, Result};
use rusqlite::Connection;
use std::{collections::HashSet, path::PathBuf};

pub(super) fn plan(files: &[PathBuf]) -> Result<Vec<(usize, usize)>> {
    crate::photo::raw_jpeg_pairs(files, true)
}

pub(super) fn replace(db: &Connection, pairs: &[(usize, usize)], ids: &[i64]) -> Result<()> {
    db.execute("DELETE FROM raw_jpeg_pairs", [])?;
    let mut manual =
        db.prepare("SELECT 1 FROM selections WHERE image_id=? AND human_override<>0")?;
    let mut insert = db.prepare("INSERT INTO raw_jpeg_pairs(raw_id,jpeg_id) VALUES(?,?)")?;
    for &(raw, jpeg) in pairs {
        let j = ids[jpeg];
        let words = meta(db, &edit::keyword_key(j))?;
        ensure!(
            !manual.exists([j])?
                && meta(db, &edit::key(j))?.is_null()
                && words["words"].as_array().is_none_or(Vec::is_empty),
            "JPEG {} already has a manual decision, saved edit or keywords. Disable pairing to preserve its independent review.",
            db.query_row("SELECT filename FROM images WHERE id=?", [j], |r| r.get::<_, String>(0))?
        );
        insert.execute([ids[raw], j])?;
    }
    Ok(())
}

pub(super) fn companions(db: &Connection) -> Result<HashSet<i64>> {
    let mut stmt = db.prepare("SELECT jpeg_id FROM raw_jpeg_pairs")?;
    let result = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_keeps_ambiguous_groups_and_unrelated_jpegs() {
        let files = [
            "a/image.NEF",
            "a/image.Jpeg",
            "b/image.JPG",
            "c/x.raw",
            "c/x.jpg",
            "d/sample.cr3",
            "d/Sample.jpg",
            "e/image.tif",
            "e/image.jpg",
            "f/shot.NEF",
            "f/shot.dng",
            "f/shot.jpg",
            "g/p.dng",
            "g/p.jpg",
            "g/p.jpeg",
        ]
        .map(PathBuf::from);
        assert_eq!(
            crate::photo::raw_jpeg_pairs(&files, false).unwrap(),
            [(0, 1)]
        );
    }

    #[test]
    fn pair_only_unambiguous_siblings() {
        let find = |files: &[&str]| plan(&files.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(
            find(&["a/i.JpEg", "b/i.nef", "a/i.CR3", "b/i.JPG", "c/i.tif", "c/i.jpg"]).unwrap(),
            [(2, 0), (1, 3)]
        );
        assert!(find(&["x.nef", "X.jpg"]).is_err());
        assert!(find(&["x.nef", "x.jpg", "x.tiff"]).is_err());
        assert!(find(&["x.nef", "x.cr2", "x.jpeg"]).is_err());
        assert!(find(&["x.nef", "x.jpg", "x.jpeg"]).is_err());
        assert!(find(&["a/i.jpg", "b/i.dng"]).unwrap().is_empty());
    }
}
