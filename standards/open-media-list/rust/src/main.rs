mod validate;
mod wire;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use time::{macros::format_description, OffsetDateTime};
use uuid::Uuid;
use validate::{validate, Index};
use wire::{encode, parse, Record, Records};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: u64 = 32 * 1024 * 1024;

fn check(ok: bool, why: &'static str) -> Result<()> {
    if !ok {
        return Err(why.into());
    }
    Ok(())
}

fn plan(db: &Records, index: &Index, path: Option<&str>) -> Result<Value> {
    let mut pending: Vec<_> = db
        .iter()
        .filter(|(_, r)| r.kind == "file" && path.is_none_or(|p| r.get("path") == p))
        .map(|(&id, _)| id)
        .collect();
    check(!pending.is_empty(), "selection path not found")?;
    let mut selected = BTreeSet::new();
    let mut unresolved = BTreeSet::new();
    let mut edits = Vec::new();
    let (mut total, mut external) = (0u128, 0u128);
    while let Some(id) = pending.pop() {
        if !selected.insert(id) {
            continue;
        }
        let file = &db[id];
        pending.extend(file.values("requires"));
        unresolved.extend(file.values("unresolved"));
        if matches!(file.get("coverage"), "partial" | "unknown") {
            edits.push((file.get("path"), file.get("coverage")));
        }
        let bytes = file.get("size").parse::<u128>()?;
        total += bytes;
        if !index.package.contains(id) {
            external += bytes;
        }
    }
    edits.sort_unstable();
    let incomplete: Vec<_> = edits
        .iter()
        .map(|(path, c)| json!({"path":path,"coverage":c}))
        .collect();
    Ok(json!({
        "projectId":index.project,
        "revision":db[index.project].get("revision"),
        "totalBytes":total.to_string(),
        "externalBytes":external.to_string(),
        "selected":selected,
        "declaredCoverageComplete":unresolved.is_empty() && edits.is_empty(),
        "unresolved":unresolved,
        "incompleteEdits":incomplete
    }))
}

fn regular(path: &Path) -> Result<File> {
    check(
        path.symlink_metadata()?.is_file(),
        "expected a regular input file",
    )?;
    let file = File::open(path)?;
    check(file.metadata()?.is_file(), "input is not a regular file")?;
    Ok(file)
}

fn read_list(path: &Path) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    regular(path)?.take(LIMIT + 1).read_to_end(&mut buf)?;
    check(
        buf.len() as u64 <= LIMIT,
        "32 MiB list limit exceeded, validity undetermined",
    )?;
    Ok(buf)
}

fn save(records: &Records, out: &Path) -> Result<()> {
    let bytes = encode(records);
    let decoded = parse(bytes.as_bytes())?;
    validate(&decoded)?;
    check(&decoded == records, "serialization changed records")?;
    let mut dst = File::create_new(out)?;
    dst.write_all(bytes.as_bytes())?;
    dst.sync_all()?;
    check(read_list(out)? == bytes.as_bytes(), "list readback differs")
}

fn create(source: &Path, out: &Path) -> Result<()> {
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid basename")?;
    check(
        validate::portable(name),
        "choose a portable source basename",
    )?;
    let path = format!("data/{name}");
    let mut src = regular(source)?;
    let mut hash = Sha256::new();
    let count = io::copy(&mut src, &mut hash)?.to_string();
    let sha = format!("{:x}", hash.finalize());
    let ids: [String; 5] = std::array::from_fn(|_| Uuid::new_v4().urn().to_string());
    let [project, revision, asset, file, copy] = ids.each_ref().map(String::as_str);
    let now = OffsetDateTime::now_utc().format(format_description!(
        "[year]-[month]-[day]T[hour]:[minute]:[second]Z"
    ))?;
    let db = Records::from([
        (
            project,
            Record::new(
                "project",
                &[
                    ("name", name),
                    ("description", "Inventory of one external file."),
                    ("license", "No rights granted by this list."),
                    ("published", &now),
                    ("revision", revision),
                    (
                        "recovery",
                        "Obtain permission and map shelf to the source folder separately.",
                    ),
                ],
            ),
        ),
        (asset, Record::new("asset", &[("name", name)])),
        (
            file,
            Record::new(
                "file",
                &[
                    ("asset", asset),
                    ("name", name),
                    ("path", &path),
                    ("mime", "application/octet-stream"),
                    ("size", &count),
                    ("sha256", &sha),
                    ("role", "original"),
                ],
            ),
        ),
        (
            copy,
            Record::new("copy", &[("file", file), ("store", "shelf"), ("key", name)]),
        ),
    ]);
    save(&db, out)
}

fn run() -> Result<u8> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let usage = "usage: oml-rust plan INPUT.ml [data/path] | rewrite INPUT.ml NEW.ml | create SOURCE NEW.ml";
    check((2..=3).contains(&args.len()), usage)?;
    let input = Path::new(&args[1]);
    match args[0].to_str() {
        Some("plan") => {
            let raw = read_list(input)?;
            let db = parse(&raw)?;
            let index = validate(&db)?;
            let path = args
                .get(2)
                .map(|p| p.to_str().ok_or("non-UTF-8 selection"))
                .transpose()?;
            let report = plan(&db, &index, path)?;
            writeln!(io::stdout().lock(), "{report}")?;
            if report["declaredCoverageComplete"] == false {
                return Ok(2);
            }
        }
        Some("rewrite") if args.len() == 3 => {
            let raw = read_list(input)?;
            let db = parse(&raw)?;
            let index = validate(&db)?;
            let out = Path::new(&args[2]);
            if !index.package.is_empty() {
                let parent = |p: &Path| {
                    p.parent()
                        .unwrap_or(Path::new("."))
                        .join(".")
                        .canonicalize()
                };
                check(
                    parent(input)? == parent(out)?,
                    "package copies require the same list directory",
                )?;
            }
            save(&db, out)?;
        }
        Some("create") if args.len() == 3 => create(input, Path::new(&args[2]))?,
        _ => return Err(usage.into()),
    }
    Ok(0)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("oml-rust: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
