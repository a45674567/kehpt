//! Photo companions are opaque payloads. Only an explicit authoring choice
//! designates the photos as originals. Recovery always follows declared edges.
use super::{Selected, pack::Entry};
use anyhow::{Context, Result, ensure};
use oml_rust::wire::Record;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn photo(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "arw"
            | "cr2"
            | "cr3"
            | "crw"
            | "dng"
            | "erf"
            | "fff"
            | "iiq"
            | "mos"
            | "mrw"
            | "nef"
            | "nrw"
            | "orf"
            | "pef"
            | "raf"
            | "raw"
            | "rw2"
            | "rwl"
            | "srw"
            | "x3f"
            | "heic"
            | "heif"
            | "jpg"
            | "jpeg"
            | "tif"
            | "tiff"
            | "png"
            | "avif"
            | "webp"
    )
}

// The same finite set of slots is used to identify a companion in the
// inventory and to synthesize a local name from a portable photo path.
fn slots(photo: &str) -> [String; 8] {
    let (dir, base) = photo
        .rsplit_once('/')
        .map_or(("", photo), |(_, s)| (&photo[..photo.len() - s.len()], s));
    let stem = photo.rsplit_once('.').map_or(photo, |(s, _)| s);
    [
        format!("{photo}.gcd"),
        format!("{dir}.greycard/{base}.gcd"),
        format!("{photo}.gcd.other"),
        format!("{dir}.greycard/{base}.gcd.other"),
        format!("{stem}.xmp"),
        format!("{stem}.XMP"),
        format!("{photo}.xmp"),
        format!("{photo}.XMP"),
    ]
}

fn review(slots: &BTreeSet<usize>) -> Vec<&'static str> {
    let mut notes = Vec::new();
    if slots.contains(&0) && slots.contains(&1) {
        notes.push("two-greycard-locations");
    }
    if slots.contains(&2) || slots.contains(&3) {
        notes.push("greycard-other");
    }
    if (4..8).filter(|i| slots.contains(i)).count() > 1 {
        notes.push("multiple-xmp");
    }
    notes
}

pub(super) fn link(entries: &mut [Entry], log: &mut Value) {
    let by_name: BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.name.clone(), i))
        .collect();
    let mut owners: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut groups = vec![];
    for i in 0..entries.len() {
        if !photo(&entries[i].name) {
            continue;
        }
        entries[i].role = "original";
        let mut matched = BTreeSet::new();
        let mut paths = Vec::new();
        for (slot, name) in slots(&entries[i].name).into_iter().enumerate() {
            if let Some(&j) = by_name.get(&name) {
                entries[j].role = "sidecar";
                owners.entry(j).or_default().push(i);
                matched.insert(slot);
                entries[i].requires.push(j);
                paths.push(entries[j].path.clone());
            }
        }
        groups
            .push(json!({"photo":entries[i].path, "companions":paths, "review":review(&matched)}));
    }
    let mut shared = Vec::new();
    for (j, parents) in owners {
        if let [i] = parents.as_slice() {
            let [side, original] = entries
                .get_disjoint_mut([j, *i])
                .expect("Photo and companion indices are distinct");
            side.asset.clone_from(&original.asset);
        } else {
            shared.push(entries[j].path.clone());
        }
    }
    let unmatched = entries
        .iter()
        .filter(|e| {
            e.role == "document"
                && [".gcd", ".gcd.other", ".xmp", ".XMP"]
                    .iter()
                    .any(|s| e.name.ends_with(s))
        })
        .map(|e| &e.path)
        .collect::<Vec<_>>();
    log["photos"] = json!({"groups":groups,"shared":shared,"unmatched":unmatched});
}

fn label<'a>(file: &Record<'a>) -> &'a str {
    match file.get("sourcePath") {
        "" => &file.get("path")[5..],
        name => name,
    }
}

pub(super) fn layout(
    items: &[Selected<'_>],
    path: &str,
    log: &mut Value,
) -> Result<BTreeMap<String, String>> {
    let primary = items
        .iter()
        .find(|i| i.record.get("path") == path)
        .context("Missing photo")?;
    let record = primary.record;
    ensure!(
        record.get("role") == "original" && photo(path) && photo(label(record)),
        "PHOTO: select one original photo"
    );
    let expected = slots(label(record));
    let names = slots(path);
    let mut used = BTreeSet::new();
    let mut matched = BTreeSet::new();
    let direct = record.values("requires").collect::<BTreeSet<_>>();
    let mut paths = BTreeMap::from([(path.to_owned(), path.to_owned())]);
    for item in items {
        if item.id == primary.id {
            continue;
        }
        let side = item.record;
        ensure!(
            side.get("role") == "sidecar" && direct.contains(item.id),
            "PHOTO: unexpected dependency"
        );
        let slot = expected
            .iter()
            .position(|v| v == label(side))
            .context("PHOTO: unrelated sidecar")?;
        let dest = &names[slot];
        ensure!(
            used.insert(dest.to_ascii_lowercase()),
            "PHOTO: conflicting sidecar names"
        );
        matched.insert(slot);
        paths.insert(side.get("path").to_owned(), dest.clone());
    }
    log["photoLayout"] = json!({"paths":paths,"review":review(&matched)});
    Ok(paths)
}
