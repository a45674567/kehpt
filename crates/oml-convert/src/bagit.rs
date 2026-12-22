//! Directory-only `BagIt` 1.0 subset. Source.ml is authoritative when present.
//! Plain bags carry no editorial semantics.
use crate::{
    embedded, files, files_in,
    model::{self, Row, id, now},
    project, sha,
};
use anyhow::{Context, Result, ensure};
use oml_rust::{List, validate::portable};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
};

const DECL: &str = "bagit.txt";
const INFO: &str = "bag-info.txt";
const NATIVE: &str = "Source.ml";
const PAYLOAD: &str = "manifest-sha256.txt";
const TAGS: &str = "tagmanifest-sha256.txt";
const HEADER: &str = "BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n";
const MAX_FILES: usize = 10_000;

type Hashes = BTreeMap<String, String>;
type Sizes = BTreeMap<String, u64>;

fn manifest(entries: &Hashes) -> Vec<u8> {
    use std::io::Write;
    let mut output = Vec::new();
    for (path, digest) in entries {
        writeln!(output, "{digest}  {path}").expect("writing to Vec cannot fail");
    }
    output
}
fn parse(data: &[u8]) -> Result<Hashes> {
    let mut result = Hashes::new();
    ensure!(data.is_ascii(), "Non-ASCII manifest");
    let text = std::str::from_utf8(data)?.replace("\r\n", "\n");
    for line in text.split_terminator('\n') {
        let (digest, rest) = line.split_at_checked(64).context("Missing SHA-256")?;
        let path = rest.trim_start_matches([' ', '\t']);
        ensure!(
            digest.bytes().all(|c| c.is_ascii_hexdigit()) && rest != path && portable(path),
            "Invalid manifest entry"
        );
        ensure!(
            result
                .insert(path.to_owned(), digest.to_ascii_lowercase())
                .is_none(),
            "Duplicate manifest path"
        );
        ensure!(result.len() <= MAX_FILES, "Too many files");
    }
    ensure!(!result.is_empty(), "Empty manifest");
    Ok(result)
}
fn oxum(sizes: &Sizes) -> String {
    format!(
        "{}.{}",
        sizes.values().copied().map(u128::from).sum::<u128>(),
        sizes.len()
    )
}
fn check_info(data: &[u8], sizes: &Sizes) -> Result<()> {
    let expected = oxum(sizes);
    for line in std::str::from_utf8(data)?.lines() {
        let (k, v) = line.split_once(':').context("Invalid bag-info field")?;
        ensure!(
            k.starts_with(|c: char| c.is_ascii_alphabetic())
                && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && v.starts_with([' ', '\t'])
                && !v.trim_start_matches([' ', '\t']).is_empty()
                && v.trim_start_matches([' ', '\t']).bytes().all(|c| c >= 32),
            "Unsupported bag-info field"
        );
        if k.eq_ignore_ascii_case("Payload-Oxum") {
            ensure!(v.trim() == expected, "Payload-Oxum mismatch");
        }
    }
    Ok(())
}
fn inventory(root: &Path) -> Result<Sizes> {
    let mut stack = vec![String::from("data")];
    let mut entries = 0;
    let mut sizes = Sizes::new();
    while let Some(dir) = stack.pop() {
        let path = root.join(&dir);
        ensure!(
            path.symlink_metadata()?.is_dir(),
            "Expected real payload directory"
        );
        for item in fs::read_dir(path)? {
            entries += 1;
            ensure!(entries <= MAX_FILES * 2, "Too many payload entries");
            let item = item?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Non-UTF-8 path"))?;
            let key = format!("{dir}/{name}");
            ensure!(portable(&key), "Unsupported payload path");
            let meta = item.metadata()?;
            if meta.is_dir() {
                stack.push(key);
            } else {
                ensure!(meta.is_file() && meta.nlink() == 1, "Unsafe payload entry");
                sizes.insert(key, meta.len());
            }
        }
    }
    Ok(sizes)
}
fn tag_hashes(tags: &BTreeMap<String, Vec<u8>>) -> Hashes {
    tags.iter().map(|(k, v)| (k.clone(), sha(v))).collect()
}
fn claims(list: &List) -> Result<(Hashes, Sizes)> {
    embedded(list)?;
    let files = files_in(list);
    ensure!(files.len() <= MAX_FILES, "Too many files");
    let mut hashes = Hashes::new();
    let mut sizes = Sizes::new();
    for (p, (_, f)) in files {
        hashes.insert(p.to_owned(), f.get("sha256").to_owned());
        sizes.insert(p.to_owned(), f.get("size").parse()?);
    }
    Ok((hashes, sizes))
}

fn plain(hashes: &Hashes, sizes: &Sizes) -> Result<Vec<u8>> {
    let mut rows = vec![Row::new(
        "project",
        &id(),
        &[
            ("revision", &id()),
            ("name", "BagIt payload"),
            ("published", &now()),
            (
                "description",
                "File inventory only. Editorial dependencies unknown.",
            ),
            ("license", "No rights inferred. Consult the sender."),
            (
                "recovery",
                "Verify the included files. No project dependencies were supplied.",
            ),
        ],
    )];
    for (path, digest) in hashes {
        model::document(
            &mut rows,
            &id(),
            path,
            path.rsplit('/').next().context("Missing file name")?,
            "application/octet-stream",
            &sizes[path].to_string(),
            digest,
        );
    }
    model::encode_rows(&rows)
}

fn inspect(root: &Path) -> Result<(Vec<u8>, bool)> {
    let mut tags = BTreeMap::new();
    for item in fs::read_dir(root)? {
        let name = item?
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Invalid tag name"))?;
        if name == "data" {
            continue;
        }
        ensure!(
            matches!(name.as_str(), DECL | INFO | NATIVE | PAYLOAD | TAGS),
            "Unsupported bag entry"
        );
        let data = files::read(root, Path::new(&name))?;
        tags.insert(name, data);
    }
    let header = std::str::from_utf8(tags.get(DECL).context("Missing bagit.txt")?)?;
    ensure!(
        header.replace("\r\n", "\n") == HEADER,
        "Expected `BagIt` 1.0 and UTF-8"
    );
    if let Some(manifest) = tags.remove(TAGS) {
        ensure!(
            parse(&manifest)? == tag_hashes(&tags),
            "Tag inventory or digest mismatch"
        );
    } else {
        ensure!(
            !tags.contains_key(NATIVE),
            "Source.ml requires a covering tag manifest"
        );
    }
    let hashes = parse(tags.get(PAYLOAD).context("Missing payload manifest")?)?;
    let sizes = inventory(root)?;
    ensure!(hashes.keys().eq(sizes.keys()), "Payload inventory mismatch");
    if let Some(info) = tags.get(INFO) {
        check_info(info, &sizes)?;
    }
    if let Some(raw) = tags.remove(NATIVE) {
        ensure!(
            claims(&List::decode(&raw)?)? == (hashes, sizes),
            "Source.ml and payload disagree"
        );
        Ok((raw, true))
    } else {
        Ok((plain(&hashes, &sizes)?, false))
    }
}

fn receipt(list: &List, mode: &str) -> Value {
    let (key, p) = project(list);
    json!({"mode":mode,"project":key,"revision":p.get("revision"),"filesVerified":files_in(list).len(),
        "senderAuthenticated":false,"relationships":if mode=="flat-inventory" {"unknown"} else {"declared only"},
        "editor":"untested"})
}

pub fn export(root: &Path, list: &List, raw: &[u8], stage: &Path) -> Result<Value> {
    let (hashes, sizes) = claims(list)?;
    files::transfer(root, Some(stage), list)?;
    let mut tags = BTreeMap::from([
        (DECL.to_owned(), HEADER.as_bytes().to_vec()),
        (NATIVE.to_owned(), raw.to_vec()),
        (PAYLOAD.to_owned(), manifest(&hashes)),
        (
            INFO.to_owned(),
            format!("Payload-Oxum: {}\n", oxum(&sizes)).into_bytes(),
        ),
    ]);
    tags.insert(TAGS.to_owned(), manifest(&tag_hashes(&tags)));
    for (name, data) in tags {
        files::write(stage, &name, &data)?;
    }
    ensure!(inspect(stage)?.0 == raw, "Source tag changed");
    Ok(receipt(list, "preserved-source-tag"))
}

// Keep every external claim and its history. Package observations describe
// the old physical instances, so only these receive fresh IDs and events.
fn repack(old: &List, raw: &[u8], tagged: bool) -> Result<Vec<u8>> {
    let previous: BTreeSet<_> = old
        .records()
        .iter()
        .filter(|(_, r)| r.kind == "copy" && r.get("store") == "package")
        .map(|(&k, _)| k)
        .collect();
    let at = now();
    let mut rows = Vec::new();
    for mut row in model::ordered_rows(raw)? {
        let key = row.key();
        let r = &old.records()[key];
        if previous.contains(key) || previous.contains(r.get("copy")) {
            continue;
        }
        if r.kind == "file" {
            model::copy(&mut rows, key, r.get("path"), Some(&at));
        } else if r.kind == "project" {
            row.revise(&at, tagged.then(|| r.get("revision")));
        }
        rows.push(row);
    }
    model::encode_rows(&rows)
}
pub fn import(root: &Path, stage: &Path) -> Result<Value> {
    let (raw, tagged) = inspect(root)?;
    let old = List::decode(&raw)?;
    files::transfer(root, Some(stage), &old)?;
    let bytes = repack(&old, &raw, tagged)?;
    let list = List::decode(&bytes)?;
    if tagged {
        crate::report::continuity(&old, &list)?;
    }
    files::write(stage, "Project.ml", &bytes)?;
    Ok(receipt(
        &list,
        if tagged {
            "source-tag"
        } else {
            "flat-inventory"
        },
    ))
}
