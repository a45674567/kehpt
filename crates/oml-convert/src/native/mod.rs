//! Offline native package lifecycle. The reader validates framing, identities
//! and dependency edges before any media location is opened.
mod pack;
mod photos;
mod transfer;
use crate::{
    files, files_in,
    model::{self, Row},
    project,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use oml_rust::{List, wire::Record};
pub(super) use pack::Pack;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct Input {
    /// Native 0.3, 0.4 or 0.5 manifest.
    list: PathBuf,
    /// Also check identity continuity against this previous snapshot.
    #[arg(long)]
    parent: Option<PathBuf>,
}
#[derive(Args)]
pub struct Selection {
    #[command(flatten)]
    input: Input,
    /// Portable path, e.g. data/cut.otio. Default includes every declared file.
    #[arg(long)]
    select: Option<String>,
}
#[derive(Args)]
pub struct Sources {
    #[command(flatten)]
    selection: Selection,
    /// Explicit local store mapping. Repeat for additional aliases.
    #[arg(long, value_name = "ALIAS=DIRECTORY")]
    store: Vec<String>,
}
#[derive(Args)]
pub struct Recover {
    #[command(flatten)]
    sources: Sources,
    /// New directory under a trusted parent, outside every media tree.
    #[arg(long)]
    out: PathBuf,
    /// Group one photo with its declared XMP and Greycard edits, including hidden copies.
    #[arg(long, requires = "select", conflicts_with = "audit")]
    photo_layout: bool,
    /// Audit required paths for a selected OTIO edit before publication.
    #[arg(long, requires = "select")]
    audit: bool,
    /// Include uppercase .XML companions in the audit.
    #[arg(long, requires = "audit")]
    paired_xml: bool,
}

#[derive(Debug)]
struct Failure(Value);
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for Failure {}

/// Return a diagnostic with any observations recorded before transfer failed.
#[must_use]
pub fn failure(error: &anyhow::Error) -> Value {
    if let Some(e) = error.downcast_ref::<Failure>() {
        return e.0.clone();
    }
    json!({"error":format!("{error:#}")})
}
fn finish(mut report: Value, result: Result<()>) -> Result<Value> {
    if let Err(e) = result {
        report["error"] = json!(format!("{e:#}"));
        return Err(Failure(report).into());
    }
    Ok(report)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let path = std::path::absolute(path)?;
    files::read(
        path.parent().context("Missing input folder")?,
        Path::new(path.file_name().context("Missing input name")?),
    )
}
fn version(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes)?
        .lines()
        .next()
        .and_then(|s| s.strip_prefix("Open Media List "))
        .context("Missing OML header")
}

// Continuity for arbitrary parent/child lists permits new and retired records,
// media renames and edits to mutable project fields, including recovery advice.
fn relink(before: &List, after: &List) -> Result<()> {
    let (key, p) = project(before);
    let (current, q) = project(after);
    ensure!(
        key == current && q.values("parent").any(|id| id == p.get("revision")),
        "PARENT: unrelated revision"
    );
    for (&id, r) in before.records() {
        let Some(other) = after.records().get(id) else {
            continue;
        };
        ensure!(r.kind == other.kind, "IDENTITY: changed record type {id}");
        let fields: &[&str] = match r.kind {
            "file" => &["size", "sha256", "role"],
            "copy" => &["file", "store", "key", "version"],
            "event" => &["copy", "at", "outcome", "agent"],
            _ => &[],
        };
        for field in fields {
            ensure!(
                r.get(field) == other.get(field),
                "REUSE: changed {field} on {id}"
            );
        }
        if !r.get("sha512").is_empty() && !other.get("sha512").is_empty() {
            ensure!(
                r.get("sha512") == other.get("sha512"),
                "REUSE: changed sha512 on {id}"
            );
        }
        for (name, v) in r.fields().filter(|(k, _)| k.starts_with("x-")) {
            ensure!(
                other.get(name) == v,
                "EXTENSION: changed or lost field on {id}"
            );
        }
    }
    Ok(())
}
impl Input {
    fn decode<'a>(&self, bytes: &'a [u8]) -> Result<List<'a>> {
        let list = List::decode(bytes)?;
        if let Some(path) = &self.parent {
            relink(&List::decode(&read(path)?)?, &list)?;
        }
        Ok(list)
    }
    pub fn validate(&self) -> Result<Value> {
        let bytes = read(&self.list)?;
        self.decode(&bytes)?;
        Ok(
            json!({"structure":"pass","seal":"pass","bytes":"unchecked","editor":"untested","formatVersion":version(&bytes)?}),
        )
    }
}

struct Selected<'a> {
    id: &'a str,
    record: &'a Record<'a>,
    copies: Vec<(&'a str, &'a Record<'a>)>,
    row: &'a Row,
}

fn selected<'a>(list: &'a List<'a>, ordered: &'a [Row], plan: &Value) -> Result<Vec<Selected<'a>>> {
    let ids = plan["selected"]
        .as_array()
        .context("Missing native selection")?
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let mut by_file: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    let mut rows = BTreeMap::new();
    for row in ordered {
        let r = &list.records()[row.key()];
        if r.kind == "copy" {
            by_file
                .entry(r.get("file"))
                .or_default()
                .push((row.key(), r));
        } else if r.kind == "file" {
            rows.insert(row.key(), row);
        }
    }
    Ok(files_in(list)
        .into_values()
        .filter(|(id, _)| ids.contains(id))
        .map(|(id, record)| Selected {
            id,
            record,
            copies: by_file.remove(id).unwrap_or_default(),
            row: rows[id],
        })
        .collect())
}
impl Selection {
    pub fn plan(&self) -> Result<Value> {
        let bytes = read(&self.input.list)?;
        let list = self.input.decode(&bytes)?;
        let mut plan = inventory(&list, &bytes, self.select.as_deref())?;
        plan["formatVersion"] = json!(version(&bytes)?);
        Ok(plan)
    }
}

pub(super) fn inventory(list: &List, bytes: &[u8], selection: Option<&str>) -> Result<Value> {
    let ordered = model::ordered_rows(bytes)?;
    let mut plan = list.plan(selection)?;
    let mut edits = Vec::new();
    let mut files = Vec::new();
    for item in selected(list, &ordered, &plan)? {
        let r = item.record;
        let mut stores = item
            .copies
            .iter()
            .map(|(_, c)| c.get("store"))
            .collect::<Vec<_>>();
        stores.sort_unstable();
        if r.get("role") == "edit" {
            edits.push(json!({"path":r.get("path"),"coverage":r.get("coverage"),"discovery":r.get("discovery"),
                    "method":r.values("method").next(),"alternatives":item.row.values("alternative").collect::<Vec<_>>()}));
        }
        files.push(json!({"localPath":r.get("path"),"identifier":item.id,"role":r.get("role"),"embedded":stores.contains(&"package"),"stores":stores}));
    }
    plan["files"] = Value::Array(files);
    plan["edits"] = Value::Array(edits);
    Ok(plan)
}
