//! Join only recorded, checked copies. A digest alone cannot distinguish
//! unrelated edits or two different originals with the same bytes.
use super::*;
use crate::project::relative;
use std::collections::BTreeSet;

type Problems<'a> = BTreeMap<(usize, &'a Path), &'static str>;

pub(super) fn status(error: &anyhow::Error) -> &'static str {
    if let Some(io) = error.downcast_ref::<std::io::Error>() {
        return if io.kind() == std::io::ErrorKind::NotFound {
            "missing"
        } else {
            "unreadable"
        };
    }
    match error.to_string().as_str() {
        "Size changed" | "SHA-256 changed" => "changed",
        _ => "unreadable",
    }
}

fn item(path: &Path, i: usize, problems: &Problems) -> Result<Value> {
    let state = problems.get(&(i, path)).copied().unwrap_or("verified");
    Ok(json!({"path":relative(path)?, "status": state}))
}

pub(super) fn issues(
    summary: &Summary,
    problems: &Problems,
    dirs: &[Option<PathBuf>; 2],
    stop: &impl Fn() -> bool,
) -> Result<Value> {
    if problems.is_empty() {
        return Ok(json!([]));
    }
    let mut photos = BTreeMap::<_, BTreeSet<_>>::new();
    let mut copies = BTreeMap::<_, BTreeSet<&Path>>::new();
    let mut sources = HashMap::new();
    let mut files = vec![];
    for entry in &summary.entries {
        if stop() {
            return Err(ingest::stopped(
                "Import review stopped. No files were changed.",
            ));
        }
        let (i, path) = if let Ok(p) = entry.dest.strip_prefix(&summary.destination) {
            (0, p)
        } else {
            (
                1,
                entry
                    .dest
                    .strip_prefix(summary.backup.as_ref().context("Missing backup")?)?,
            )
        };
        if dirs[i].is_none() {
            continue;
        }
        if dirs[1].is_some() {
            if let Some(source) = entry.source.as_ref().filter(|s| !s.as_os_str().is_empty()) {
                let key = (source, &entry.sha256, entry.bytes);
                sources
                    .entry(key)
                    .or_insert_with(|| [BTreeSet::new(), BTreeSet::new()])[i]
                    .insert(path);
            }
        }
        if photo(path) {
            for full in [false, true] {
                for ext in ["xmp", "XMP"] {
                    let edit = xmp_name(path, full, ext)?;
                    if problems.contains_key(&(i, &edit)) {
                        photos.entry((i, edit)).or_default().insert(path);
                    }
                }
            }
        }
    }
    // A shared stem XMP on the card can follow two separately renamed
    // photos in the library. Do not guess at many-to-many associations.
    for [library, backup] in sources.values() {
        if library.len() > 1 && backup.len() > 1 {
            continue;
        }
        for (i, here, there) in [(0, library, backup), (1, backup, library)] {
            for &path in here {
                if problems.contains_key(&(i, path)) {
                    copies
                        .entry((i, path))
                        .or_default()
                        .extend(there.iter().copied());
                }
            }
        }
    }
    for (&(i, path), &status) in problems {
        if stop() {
            return Err(ingest::stopped(
                "Import review stopped. No files were changed.",
            ));
        }
        let (kind, owners) = if photo(path) {
            ("photo", vec![item(path, i, problems)?])
        } else if let Some((_, owner)) = greycard_owner(path) {
            ("greycard", vec![item(&owner, i, problems)?])
        } else {
            let owners = photos.remove(&(i, path.to_owned())).unwrap_or_default();
            (
                "xmp",
                owners
                    .into_iter()
                    .map(|p| item(p, i, problems))
                    .collect::<Result<Vec<_>>>()?,
            )
        };
        let other = copies
            .remove(&(i, path))
            .unwrap_or_default()
            .into_iter()
            .map(|p| item(p, 1 - i, problems))
            .collect::<Result<Vec<_>>>()?;
        files.push(
            json!({"location":(["library","backup"][i]), "path":relative(path)?,
            "status":status,"kind":kind,"photos":owners,"copies":other}),
        );
    }
    Ok(Value::Array(files))
}
