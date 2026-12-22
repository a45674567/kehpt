use crate::{
    check,
    wire::{identity, Record, Records},
    Result,
};
use std::collections::{BTreeMap, BTreeSet};

fn timestamp(s: &str) -> bool {
    if s.len() != 20
        || !s.bytes().zip(b"0000-00-00T00:00:00Z").all(|(b, &t)| {
            if t == b'0' {
                b.is_ascii_digit()
            } else {
                b == t
            }
        })
    {
        return false;
    }
    let year: i32 = s[..4].parse().unwrap();
    let Ok(month) = time::Month::try_from(s[5..7].parse::<u8>().unwrap()) else {
        return false;
    };
    year > 0
        && time::Date::from_calendar_date(year, month, s[8..10].parse().unwrap()).is_ok()
        && &s[11..13] < "24"
        && &s[14..16] < "60"
        && &s[17..19] < "60"
}

pub fn portable(s: &str) -> bool {
    s.len() <= 1024
        && s.split('/').all(|part| {
            if !(1..=200).contains(&part.len())
                || part.starts_with('.')
                || part.ends_with('.')
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_~.-".contains(&b))
            {
                return false;
            }
            let stem = part.split('.').next().unwrap().to_ascii_uppercase();
            !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !matches!(
                    stem.as_bytes(),
                    [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']
                )
        })
}

fn label(s: &str) -> bool {
    s.len() <= 63
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn digest(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn mime_part(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"!#$&^_.+-".contains(&b))
}

fn validate_file(f: &Record, db: &Records) -> Result<()> {
    let path = f.get("path");
    check(
        path.starts_with("data/") && portable(path),
        "invalid recovery path",
    )?;
    check(
        f.get("mime")
            .split_once('/')
            .is_some_and(|(a, b)| mime_part(a) && mime_part(b)),
        "invalid MIME type",
    )?;
    check(
        f.get("size").parse::<u64>()?.to_string() == f.get("size"),
        "noncanonical size",
    )?;
    check(
        digest(f.get("sha256"), 64) && f.values("sha512").all(|s| digest(s, 128)),
        "bad digest",
    )?;

    for key in ["alternative", "requires", "derivedFrom"] {
        for target in f.values(key) {
            check(
                db.get(target).is_some_and(|r| r.kind == "file"),
                "bad dependency target",
            )?;
        }
    }
    let derived = f.get("derivedFrom");
    match f.get("role") {
        "proxy" | "preview" => {
            check(f.values("derivedFrom").count() == 1, "expected one source")?;
            let src = &db[derived];
            check(
                matches!(src.get("role"), "original" | "derivative")
                    && src.get("asset") == f.get("asset"),
                "wrong source",
            )?;
        }
        "derivative" => check(!derived.is_empty(), "missing lineage")?,
        "original" | "sidecar" | "edit" | "document" => {
            check(derived.is_empty(), "unexpected lineage")?
        }
        _ => return Err("unknown role".into()),
    }

    if f.get("role") == "edit" {
        let needs: BTreeSet<_> = f.values("requires").collect();
        check(
            f.values("alternative").all(|id| !needs.contains(id)),
            "alternative also required",
        )?;
        let gaps = !f.get("unresolved").is_empty();
        match f.get("coverage") {
            "complete" if !gaps && !needs.is_empty() => (),
            "partial" if gaps => (),
            "unknown" => (),
            _ => return Err("inconsistent coverage".into()),
        }
        let method = !f.get("method").is_empty();
        match f.get("discovery") {
            "manual" | "unspecified" if !method => (),
            "scan" | "mixed" if method => (),
            _ => return Err("inconsistent discovery".into()),
        }
    } else {
        check(
            ["coverage", "discovery", "method", "alternative"]
                .iter()
                .all(|k| f.get(k).is_empty()),
            "edit-only field",
        )?;
    }
    Ok(())
}

// Kahn's algorithm handles long dependency chains without recursive calls.
// Count both edges if the same file is a requirement and a source.
fn acyclic(db: &Records) -> Result<()> {
    let mut incoming: BTreeMap<_, usize> = db
        .iter()
        .filter(|(_, r)| r.kind == "file")
        .map(|(&k, _)| (k, 0))
        .collect();
    for f in db.values().filter(|r| r.kind == "file") {
        for to in f.values("requires").chain(f.values("derivedFrom")) {
            *incoming.get_mut(to).unwrap() += 1;
        }
    }
    let mut queue: Vec<_> = incoming
        .iter()
        .filter(|&(_, n)| *n == 0)
        .map(|(&k, _)| k)
        .collect();
    let mut seen = 0;
    while let Some(id) = queue.pop() {
        seen += 1;
        let f = &db[id];
        for to in f.values("requires").chain(f.values("derivedFrom")) {
            let n = incoming.get_mut(to).unwrap();
            *n -= 1;
            if *n == 0 {
                queue.push(to);
            }
        }
    }
    check(
        seen == incoming.len(),
        "cycle in dependency or lineage graph",
    )
}

pub struct Index<'a> {
    pub project: &'a str,
    pub package: BTreeSet<&'a str>,
}

pub fn validate<'a>(db: &Records<'a>) -> Result<Index<'a>> {
    let mut projects = db.iter().filter(|(_, r)| r.kind == "project");
    let (&project, p) = projects.next().ok_or("missing project")?;
    check(projects.next().is_none(), "multiple projects")?;
    check(timestamp(p.get("published")), "invalid publication date")?;
    let mut ids: BTreeSet<_> = db.keys().copied().collect();
    for id in p.values("parent").chain(p.values("revision")) {
        check(
            identity(id) && ids.insert(id),
            "invalid or conflicting revision",
        )?;
    }
    let mut assets = BTreeSet::new();
    let mut copied = BTreeSet::new();
    let mut package = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut claims = BTreeMap::new();
    for (&id, r) in db {
        match r.kind {
            "file" => {
                validate_file(r, db)?;
                check(r.values("alternative").all(|a| a != id), "self alternative")?;
                check(
                    db.get(r.get("asset")).is_some_and(|a| a.kind == "asset"),
                    "missing asset",
                )?;
                assets.insert(r.get("asset"));
                check(
                    paths.insert(r.get("path").to_ascii_lowercase()),
                    "path collision",
                )?;
            }
            "copy" => {
                let target = r.get("file");
                let file = db
                    .get(target)
                    .filter(|f| f.kind == "file")
                    .ok_or("bad copy target")?;
                copied.insert(target);
                let locator = (r.get("store"), r.get("key"), r.get("version"));
                let (store, key, version) = locator;
                check(
                    label(store) && r.values("domain").all(label),
                    "bad alias or domain",
                )?;
                check(portable(key), "bad storage key")?;
                check(
                    version.len() <= 256
                        && version
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._~+-".contains(&b)),
                    "bad object version",
                )?;
                if store == "package" {
                    check(
                        package.insert(target) && key == file.get("path") && version.is_empty(),
                        "bad package copy",
                    )?;
                }
                // Keep each algorithm independently, including SHA-512 first
                // encountered after an earlier copy omitted it.
                for field in ["size", "sha256", "sha512"] {
                    for value in file.values(field) {
                        check(
                            *claims.entry((locator, field)).or_insert(value) == value,
                            "conflicting copy claims",
                        )?;
                    }
                }
            }
            "event" => {
                check(
                    db.get(r.get("copy")).is_some_and(|c| c.kind == "copy"),
                    "bad event target",
                )?;
                check(
                    timestamp(r.get("at")) && r.get("at") <= p.get("published"),
                    "bad event time",
                )?;
                check(
                    matches!(
                        r.get("outcome"),
                        "verified" | "mismatch" | "missing" | "unreachable"
                    ),
                    "unknown outcome",
                )?;
            }
            _ => (),
        }
    }
    check(!assets.is_empty(), "no owned files")?;
    for (&id, r) in db {
        if r.kind == "asset" {
            check(assets.contains(id), "empty asset")?;
        }
        if r.kind == "file" {
            check(copied.contains(id), "file lacks copy")?;
        }
    }
    for path in &paths {
        for (i, _) in path.match_indices('/') {
            check(!paths.contains(&path[..i]), "file used as directory")?;
        }
    }
    acyclic(db)?;
    Ok(Index { project, package })
}
