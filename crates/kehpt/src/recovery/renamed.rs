//! Repair missing originals inside the recorded shoot. Never infer identity
//! from EXIF, basename, size alone or a similar-looking thumbnail.
use super::*;
use std::collections::{HashMap, HashSet};

struct Missing {
    id: i64,
    old: PathBuf,
    size: Value,
}

pub fn reconnect(dir: &Path, dry: bool, expected: Option<&str>) -> Result<Value> {
    let dir = root(dir)?;
    let mut conn = existing(&dir, false, dry)?;
    let tx = begin(&mut conn, dry)?;
    ensure!(
        meta(&tx, "directory")? == json!(dir),
        "Reconnect the whole shoot at its recorded location first."
    );
    let mut missing = HashMap::new();
    let mut known = HashSet::new();
    let mut indexed = HashMap::new();
    for row in rows(&tx, "SELECT id,path,size_bytes FROM images ORDER BY id", [])? {
        let id = int(&row["id"]);
        let old = within(&dir, Path::new(text(&row["path"])))?;
        known.insert(old.clone());
        if old.try_exists()? {
            ensure!(old.is_file(), "Original path is no longer a file");
            indexed.insert(id, old);
            continue;
        }
        let hash = meta(&tx, &key(id))?;
        let hash = hash.as_str().context(
            "Missing previous checksum. Restore the original and verify the shoot before renaming.",
        )?;
        let index = (photo::ext(&old), hash.to_owned());
        ensure!(missing.insert(index,Missing{id,old,size:row["size_bytes"].clone()}).is_none(),
            "Multiple missing originals have identical contents. Restore their original names first.");
    }
    ensure!(!missing.is_empty(), "No missing originals in this shoot.");
    let candidates: Vec<_> = walk(&dir)?
        .into_iter()
        .filter(|p| photo::photo(p) && !known.contains(p))
        .collect();
    let sizes: HashSet<_> = missing.values().map(|m| m.size.as_u64()).collect();
    let mut plan = vec![];
    let mut changes = vec![];
    for (i, path) in candidates.iter().enumerate() {
        transfer::progress("Matching missing originals", i + 1, candidates.len(), 0);
        let path = within(&dir, path)?;
        if !sizes.contains(&None) && !sizes.contains(&Some(path.metadata()?.len())) {
            continue;
        }
        let hash = digest(&path)?;
        let Some(m) = missing.get(&(photo::ext(&path), hash)) else {
            continue;
        };
        ensure!(
            indexed.insert(m.id, path.clone()).is_none(),
            "Several files match {}. Leave only one match in the shoot.",
            m.old.display()
        );
        let file = Original::read(m.id, path, &m.size)?;
        ensure!(
            check(&tx, m.id, &file.path, &file.hash)?,
            "Missing previous checksum"
        );
        changes.push(json!({"id":m.id, "from":m.old.strip_prefix(&dir)?, "to":file.path.strip_prefix(&dir)?}));
        plan.push(file);
    }
    ensure!(
        plan.len() == missing.len(),
        "Matched {} of {} missing originals. Restore all missing files before reconnecting.",
        plan.len(),
        missing.len()
    );
    // An existing pair must remain an unambiguous pair after the repair.
    let ids: Vec<_> = indexed.keys().copied().collect();
    let paths: Vec<_> = ids.iter().map(|id| indexed[id].clone()).collect();
    let pairs: HashSet<_> = photo::raw_jpeg_pairs(&paths, false)?
        .into_iter()
        .map(|(a, b)| (ids[a], ids[b]))
        .collect();
    for pair in rows(&tx, "SELECT raw_id,jpeg_id FROM raw_jpeg_pairs", [])? {
        ensure!(
            pairs.contains(&(int(&pair["raw_id"]), int(&pair["jpeg_id"]))),
            "Keep RAW and JPEG partners together with the same filename stem."
        );
    }
    // walk() sorts by path. Bind the preview to both the names and the bytes
    // of every proposed replacement so moving a match invalidates approval.
    let hashes: Vec<_> = plan.iter().map(|f| &f.hash).collect();
    let token = digest_reader(serde_json::to_vec(&(&dir, &changes, hashes))?.as_slice())?;
    ensure!(
        expected.is_none_or(|v| v == token),
        "The matches changed. Run Find Matches again."
    );
    let snapshot = if dry {
        None
    } else {
        Some(backup(&dir, false, &tx)?)
    };
    if !dry {
        for f in &plan {
            let preview =
                photo::thumbnail(&f.path, &dir.join(".kehpt_previews"), 1024, Some(&f.hash))?;
            tx.execute(
                "UPDATE images SET path=?,filename=?,preview_path=? WHERE id=?",
                params![utf(&f.path)?, file_name(&f.path)?, utf(&preview)?, f.id],
            )?;
            tx.execute(
                "DELETE FROM project_meta WHERE key=?",
                [format!("native:score:{}", f.id)],
            )?;
        }
        for m in missing.values() {
            ensure!(
                !m.old.try_exists()? && !m.old.is_symlink(),
                "An original reappeared during recovery. Check again."
            );
        }
        for f in &plan {
            f.unchanged()?;
            ensure!(
                digest(&within(&dir, &f.path)?)? == f.hash,
                "Original changed during recovery. Check again."
            );
        }
    }
    tx.commit()?;
    Ok(
        json!({"planToken":token,"files":plan.len(),"renamed":changes,"backup":snapshot,"dry_run":dry,"relinked":!dry}),
    )
}
