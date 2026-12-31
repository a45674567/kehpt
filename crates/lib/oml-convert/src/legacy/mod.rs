//! OML 0.1 and 0.2 are local RO-Crate profiles. Translate their typed
//! references into native records before opening any declared media.
mod decode;
mod encode;
mod json;

use crate::{
    files, files_in,
    model::{self, Row, id, now},
    project, report,
};
use anyhow::{Context, Result, ensure};
use clap::{Subcommand, ValueEnum};
use oml_rust::List;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

const META: &str = "ro-crate-metadata.json";
const PROFILE: &str = "open-media-list.html";
const EDIT: &str = "x-org.example.oml03-edit";
const RESERVED: &str = "oml:x-org.example.oml03-edit";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Version {
    #[value(name = "0.1")]
    V1,
    #[value(name = "0.2")]
    V2,
}
impl Version {
    fn name(self) -> &'static str {
        match self {
            Self::V1 => "0.1",
            Self::V2 => "0.2",
        }
    }
    fn html(self) -> &'static [u8] {
        match self {
            Self::V1 => {
                include_bytes!("../../../../../standards/open-media-list/legacy/profiles/0.1.html")
            }
            Self::V2 => {
                include_bytes!("../../../../../standards/open-media-list/legacy/profiles/0.2.html")
            }
        }
    }
    fn context(self) -> Value {
        json!(["https://w3id.org/ro/crate/1.3/context",
            {"oml":format!("https://example.org/open-media-list/{}#",self.name())}])
    }
}

#[derive(Subcommand)]
pub enum Command {
    /// Convert a legacy package directory to a new 0.5 package.
    Import { package: PathBuf, output: PathBuf },
    /// Convert a native list and its local files to a new legacy package.
    Export {
        list: PathBuf,
        output: PathBuf,
        #[arg(long)]
        version: Version,
    },
}
impl Command {
    pub fn run(&self) -> Result<Value> {
        match self {
            Self::Import { package, output } => {
                let root: PathBuf = std::path::absolute(package)?.components().collect();
                files::publish(&root, output, |stage| {
                    let (version, raw) = decode::package(&root)?;
                    convert(&raw, version.name(), None, &root, stage)
                })
            }
            Self::Export {
                list,
                output,
                version,
            } => {
                let path = std::path::absolute(list)?;
                let root = path.parent().context("Missing list directory")?;
                let name = Path::new(path.file_name().context("Missing list name")?);
                files::publish(root, output, |stage| {
                    let raw = files::read(root, name)?;
                    let source = std::str::from_utf8(&raw)?
                        .lines()
                        .next()
                        .and_then(|s| s.strip_prefix("Open Media List "))
                        .context("Missing OML header")?;
                    convert(&raw, source, Some(*version), root, stage)
                })
            }
        }
    }
}

fn descriptor() -> Value {
    json!({"@id":META,"@type":"CreativeWork","about":{"@id":"./"},
           "conformsTo":{"@id":"https://w3id.org/ro/crate/1.3"}})
}
fn profile(v: Version) -> Value {
    json!({"@id":PROFILE,"@type":["CreativeWork","Profile","File"],"name":"Open Media List",
           "version":v.name(),"encodingFormat":"text/html"})
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    source_version: String,
    target_version: String,
    source_revision: String,
    source_parents: Vec<String>,
    project_id: String,
    revision: String,
    retired: Vec<String>,
    retired_with_extensions: Vec<String>,
    verified: Vec<String>,
    external_unchecked: Vec<String>,
    external_only_files: Vec<String>,
    unresolved: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extended_edits: Option<Vec<String>>,
    editor: &'static str,
}

// Copy only the embedded instances. Keep records for remote storage and
// observations exactly as supplied, even when they describe missing files.
fn copy_media(
    root: &Path,
    stage: &Path,
    list: &List,
    ordered: &[Row],
    receipt: &mut Receipt,
    agent: &str,
) -> Result<Vec<Row>> {
    let local: BTreeSet<_> = list
        .records()
        .values()
        .filter(|r| r.kind == "copy" && r.get("store") == "package")
        .map(|r| r.get("file"))
        .collect();
    let by_key: BTreeMap<_, _> = ordered.iter().map(|row| (row.key(), row)).collect();
    let mut rows = Vec::new();
    for (path, (key, r)) in files_in(list) {
        receipt
            .unresolved
            .extend(by_key[key].values("unresolved").map(str::to_owned));
        if matches!(r.get("coverage"), "partial" | "unknown") {
            receipt
                .unresolved
                .push(format!("{path} coverage {}", r.get("coverage")));
        }
        if !local.contains(key) {
            receipt.external_only_files.push(path.to_owned());
            continue;
        }
        let size = r.get("size").parse()?;
        files::copy(root, stage, path, size, !r.get("sha512").is_empty())
            .and_then(|hashes| hashes.check(r))
            .context("MISMATCH: cannot verify embedded payload")?;
        let cid = id();
        rows.push(Row::new(
            "copy",
            &cid,
            &[("file", key), ("store", "package"), ("key", path)],
        ));
        rows.push(Row::new(
            "event",
            &id(),
            &[
                ("copy", &cid),
                ("at", &now()),
                ("agent", agent),
                ("outcome", "verified"),
            ],
        ));
        receipt.verified.push(cid);
    }
    Ok(rows)
}

fn migrate(
    raw: &[u8],
    list: &List,
    root: &Path,
    stage: &Path,
    receipt: &mut Receipt,
    exporting: bool,
) -> Result<Vec<u8>> {
    let ordered = model::ordered_rows(raw)?;
    let graph = list.records();
    let mut retired = BTreeSet::new();
    for (&key, r) in graph {
        ensure!(r.get(EDIT).is_empty(), "RESERVED_EXTENSION: collision");
        if r.kind == "copy" {
            if r.get("store") == "package" {
                retired.insert(key);
            } else {
                receipt.external_unchecked.push(key.to_owned());
            }
        }
    }
    let agent = if exporting {
        "OML 0.5 legacy exporter"
    } else {
        "OML 0.5 converter"
    };
    let mut rows = copy_media(root, stage, list, &ordered, receipt, agent)?;
    let published = now();
    for mut row in ordered {
        let key = row.key();
        let r = &graph[key];
        if retired.contains(key) || retired.contains(r.get("copy")) {
            receipt.retired.push(key.to_owned());
            if r.fields().any(|(k, _)| k.starts_with("x-")) {
                receipt.retired_with_extensions.push(key.to_owned());
            }
            continue;
        }
        if r.kind == "project" {
            receipt.source_parents = row.values("parent").map(str::to_owned).collect();
            row.revise(&published, Some(r.get("revision")));
        }
        rows.push(row);
    }
    model::encode_rows(&rows)
}

fn convert(
    raw: &[u8],
    source: &str,
    target: Option<Version>,
    root: &Path,
    stage: &Path,
) -> Result<Value> {
    let before = List::decode(raw)?;
    let (key, p) = project(&before);
    let mut receipt = Receipt {
        source_version: source.to_owned(),
        target_version: target.map_or("0.5", Version::name).to_owned(),
        project_id: key.to_owned(),
        source_revision: p.get("revision").to_owned(),
        editor: "untested",
        ..Receipt::default()
    };
    let bytes = migrate(raw, &before, root, stage, &mut receipt, target.is_some())?;
    let after = List::decode(&bytes)?;
    report::continuity(&before, &after)?;
    project(&after)
        .1
        .get("revision")
        .clone_into(&mut receipt.revision);
    if let Some(version) = target {
        let mut extended = Vec::new();
        let metadata = encode::document(&after, &bytes, version, &mut extended)?;
        receipt.extended_edits = Some(extended);
        files::write(stage, PROFILE, version.html())?;
        files::write(stage, META, &metadata)?;
        let (v, roundtrip) = decode::package(stage)?;
        ensure!(
            v == version && List::decode(&roundtrip)?.records() == after.records(),
            "Legacy projection changed records"
        );
    } else {
        files::write(stage, "Project.ml", &bytes)?;
    }
    Ok(serde_json::to_value(receipt)?)
}
