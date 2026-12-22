//! Flat inventory and verified repacking. Retain external records while
//! issuing fresh identities for every new storage claim and observation.
use super::{
    finish, read,
    transfer::{self, Stores},
};
use crate::{
    files, files_in,
    model::{self, Row, id, now},
    project, report, sha,
};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use oml_rust::{List, validate::portable};
use rustix::fs::{self as at, AtFlags, Dir, FileType};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Subcommand)]
pub enum Pack {
    /// Copy every regular file in a trusted folder as a generic document.
    Inventory {
        source: PathBuf,
        output: PathBuf,
        #[arg(
            long,
            default_value = "Rights unspecified. Obtain permission from the rights holder."
        )]
        terms: String,
    },
    /// Check all embedded bytes and write a child list pointing at the original data directory.
    Detach { list: PathBuf, output: PathBuf },
    /// Verify and copy the full inventory, including inactive alternatives.
    Embed {
        list: PathBuf,
        output: PathBuf,
        #[arg(long, value_name = "ALIAS=DIRECTORY")]
        store: Vec<String>,
    },
}

fn names(source: &Path) -> Result<Vec<String>> {
    let mut pending = vec![PathBuf::new()];
    let mut files = Vec::new();
    let mut count = 0;
    let mut total = 0;
    while let Some(folder) = pending.pop() {
        let dir = files::directory(source, &folder)?;
        for entry in Dir::read_from(&dir)? {
            let entry = entry?;
            let part = entry.file_name().to_str().context("Expected UTF-8 names")?;
            if matches!(part, "." | "..") {
                continue;
            }
            count += 1;
            ensure!(count <= 20_000, "Too many inventory entries");
            ensure!(
                !part.bytes().any(|b| b < 32 || b == 127 || b == b'\\'),
                "Unsafe source name"
            );
            let name = folder.join(part);
            total += name.as_os_str().len();
            ensure!(total <= 16 * 1024 * 1024, "Inventory names exceed 16 MiB");
            let meta = at::statat(&dir, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW)?;
            match FileType::from_raw_mode(meta.st_mode) {
                FileType::Directory => pending.push(name),
                FileType::RegularFile if meta.st_nlink == 1 => {
                    ensure!(files.len() < 10_000, "Too many inventory files");
                    files.push(
                        name.into_os_string()
                            .into_string()
                            .map_err(|_| anyhow::anyhow!("Expected UTF-8 names"))?,
                    );
                }
                _ => anyhow::bail!("Inventory requires regular, unlinked inputs"),
            }
        }
    }
    ensure!(!files.is_empty(), "EMPTY: no media");
    files.sort_unstable();
    Ok(files)
}

// Sorted original UTF-8 paths decide which spelling keeps a case-insensitive
// slot. Also detect file/directory conflicts in either arrival order.
fn mapped(name: &str, used: &mut BTreeSet<String>) -> Result<String> {
    let mut target = format!("data/{name}");
    let lower = target.to_ascii_lowercase();
    if !portable(&target)
        || lower == "data/_mapped"
        || lower.starts_with("data/_mapped/")
        || used.contains(&lower)
        || lower
            .match_indices('/')
            .any(|(i, _)| used.contains(&lower[..i]))
        || used
            .range(format!("{lower}/")..)
            .next()
            .is_some_and(|n| n.starts_with(&format!("{lower}/")))
    {
        target = format!("data/_mapped/{}", sha(name.as_bytes()));
        if let Some(ext) = Path::new(name)
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| (1..=12).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            target.push('.');
            target.push_str(ext);
        }
    }
    ensure!(
        used.insert(target.to_ascii_lowercase()),
        "Duplicate mapped path"
    );
    Ok(target)
}

fn verified(rows: &mut Vec<Row>, fid: &str, path: &str, detach: bool) -> Value {
    let (store, key) = if detach {
        ("media", &path[5..])
    } else {
        ("package", path)
    };
    let copy = id();
    let at = now();
    rows.push(Row::new(
        "copy",
        &copy,
        &[("file", fid), ("store", store), ("key", key)],
    ));
    rows.push(Row::new(
        "event",
        &id(),
        &[
            ("copy", &copy),
            ("at", &at),
            ("outcome", "verified"),
            ("agent", "Open Media List 0.5 pack"),
        ],
    ));
    json!({"copy":copy,"path":path,"store":store,"checkedAt":at})
}

fn inventory(root: &Path, stage: &Path, terms: &str, log: &mut Value) -> Result<()> {
    let mut rows = Vec::new();
    let mut used = BTreeSet::new();
    let mut mapped_count = 0;
    let mut checks = Vec::new();
    for name in names(root)? {
        let path = mapped(&name, &mut used)?;
        let source = files::open(root, Path::new(&name))?;
        let size = source.metadata()?.len();
        let hashes = files::copy_open(source, stage, Path::new(&path), size, false)?;
        let owner = id();
        let fid = id();
        rows.push(Row::new("asset", &owner, &[("name", &name)]));
        let mut file = Row::new(
            "file",
            &fid,
            &[
                ("asset", &owner),
                ("name", &name),
                ("path", &path),
                ("size", &size.to_string()),
                ("sha256", &hashes.sha256),
                ("role", "document"),
                ("mime", "application/octet-stream"),
            ],
        );
        if path[5..] != name {
            file.add("sourcePath", &name);
            mapped_count += 1;
        }
        rows.push(file);
        checks.push(verified(&mut rows, &fid, &path, false));
    }
    rows.insert(
        0,
        Row::new(
            "project",
            &id(),
            &[
                ("name", "Local inventory"),
                (
                    "description",
                    "Flat inventory. Edit dependencies have not been assessed.",
                ),
                ("license", terms),
                ("published", &now()),
                ("revision", &id()),
                ("recovery", "Verify package media under data/."),
            ],
        ),
    );
    files::write(stage, "Project.ml", &model::encode_rows(&rows)?)?;
    log["storedChecks"] = Value::Array(checks);
    log["mappedNames"] = json!(mapped_count);
    Ok(())
}

fn derive(raw: &[u8], before: &List, stage: &Path, detach: bool, log: &mut Value) -> Result<()> {
    let graph = before.records();
    let local = graph
        .iter()
        .filter_map(|(&cid, r)| (r.get("store") == "package").then_some(cid))
        .collect::<BTreeSet<_>>();
    let mut rows = model::ordered_rows(raw)?;
    let mut retired = Vec::new();
    let mut extensions = Vec::new();
    rows.retain(|row| {
        let r = &graph[row.key()];
        if local.contains(row.key()) || local.contains(r.get("copy")) {
            retired.push(row.key().to_owned());
            if r.fields().any(|(k, _)| k.starts_with("x-")) {
                extensions.push(row.key().to_owned());
            }
            return false;
        }
        true
    });
    let mut checks = Vec::new();
    let mut mapped_count = 0;
    for (path, (fid, r)) in files_in(before) {
        if !r.get("sourcePath").is_empty() {
            mapped_count += 1;
        }
        checks.push(verified(&mut rows, fid, path, detach));
    }
    let (key, p) = project(before);
    let record = rows
        .iter_mut()
        .find(|r| r.key() == key)
        .context("Missing project")?;
    record.revise(&now(), Some(p.get("revision")));
    record.replace(
        "recovery",
        if detach {
            "Map media to the original authorised data directory. Verify before use."
        } else {
            "All files are embedded under data/. Verify the copies before use."
        },
    );
    let bytes = model::encode_rows(&rows)?;
    let child = List::decode(&bytes)?;
    report::check_child(before, &child, true)?;
    log["retired"] = json!(retired);
    log["retiredWithExtensions"] = json!(extensions);
    log["sourceRevision"] = json!(p.get("revision"));
    log["revision"] = json!(project(&child).1.get("revision"));
    log["projectId"] = json!(key);
    files::write(stage, "Project.ml", &bytes)?;
    log["storedChecks"] = Value::Array(checks);
    log["mappedNames"] = json!(mapped_count);
    Ok(())
}
fn repack(
    path: &Path,
    output: &Path,
    bindings: &[String],
    detach: bool,
    log: &mut Value,
) -> Result<()> {
    let raw = read(path)?;
    let list = List::decode(&raw)?;
    let stores = Stores::new(path, bindings)?;
    let root = std::path::absolute(path)?;
    let root = root.parent().context("Missing list parent")?;
    stores.publish(output, |stage| {
        if detach {
            crate::embedded(&list)?;
            ensure!(
                !list.records().values().any(|r| r.get("store") == "media"),
                "STORE: media alias already in use"
            );
            files::transfer(root, None, &list)?;
        } else {
            transfer::process(&list, &raw, None, &stores, Some(stage), log)?;
        }
        derive(&raw, &list, stage, detach, log)?;
        ensure!(read(path)? == raw, "Source list changed during repack");
        Ok(())
    })
}
impl Pack {
    pub fn run(&self) -> Result<Value> {
        let mut log = json!({"editor":"untested"});
        let output = match self {
            Self::Inventory { output, .. }
            | Self::Detach { output, .. }
            | Self::Embed { output, .. } => std::path::absolute(output)?,
        };
        let result = match self {
            Self::Inventory { source, terms, .. } => {
                let root = std::path::absolute(source)?
                    .components()
                    .collect::<PathBuf>();
                files::publish(&root, &output, |stage| {
                    inventory(&root, stage, terms, &mut log)
                })
            }
            Self::Detach { list, .. } => repack(list, &output, &[], true, &mut log),
            Self::Embed { list, store, .. } => repack(list, &output, store, false, &mut log),
        };
        if result.is_ok() {
            log["output"] = json!(output.join("Project.ml"));
        }
        finish(log, result)
    }
}
