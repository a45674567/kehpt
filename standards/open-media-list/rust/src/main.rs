#[cfg(test)]
use serde_json::Value;
use sha2::{Digest, Sha256};

use oml_rust::{
    check, read_list, regular, save,
    validate::{self, validate},
    wire::{parse, Record, Records},
    List, Result,
};
#[cfg(test)]
use oml_rust::{wire, wire::encode};
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use time::{macros::format_description, OffsetDateTime};
use uuid::Uuid;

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
            let list = List::decode(&raw)?;
            let path = args
                .get(2)
                .map(|p| p.to_str().ok_or("non-UTF-8 selection"))
                .transpose()?;
            let report = list.plan(path)?;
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
