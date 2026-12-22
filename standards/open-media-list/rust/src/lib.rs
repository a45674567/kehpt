//! Independent, offline Open Media List reader, planner and writer.
pub mod validate;
pub mod wire;

use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{Read, Write},
    path::Path,
};
use validate::{validate, Index};
use wire::{encode, parse, Records};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: u64 = 32 * 1024 * 1024;

pub fn check(ok: bool, why: &'static str) -> Result<()> {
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

pub fn regular(path: &Path) -> Result<File> {
    check(
        path.symlink_metadata()?.is_file(),
        "expected a regular input file",
    )?;
    let file = File::open(path)?;
    check(file.metadata()?.is_file(), "input is not a regular file")?;
    Ok(file)
}

pub fn read_list(path: &Path) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    regular(path)?.take(LIMIT + 1).read_to_end(&mut buf)?;
    check(
        buf.len() as u64 <= LIMIT,
        "32 MiB list limit exceeded, validity undetermined",
    )?;
    Ok(buf)
}

pub fn save(records: &Records, out: &Path) -> Result<()> {
    let bytes = encode(records);
    let decoded = parse(bytes.as_bytes())?;
    validate(&decoded)?;
    check(&decoded == records, "serialization changed records")?;
    let mut dst = File::create_new(out)?;
    dst.write_all(bytes.as_bytes())?;
    dst.sync_all()?;
    check(read_list(out)? == bytes.as_bytes(), "list readback differs")
}

/// Validation and planning are deliberately independent of media access.
#[derive(Debug)]
pub enum ListError {
    Framing(String),
    Structure(String),
    Selection(String),
}
impl std::fmt::Display for ListError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Framing(m) => write!(out, "Invalid frame: {m}"),
            Self::Structure(m) => write!(out, "Invalid record graph: {m}"),
            Self::Selection(m) => write!(out, "Invalid selection: {m}"),
        }
    }
}
impl std::error::Error for ListError {}

pub struct List<'a> {
    records: Records<'a>,
    index: Index<'a>,
}
impl<'a> List<'a> {
    pub fn decode(bytes: &'a [u8]) -> std::result::Result<Self, ListError> {
        if bytes.len() as u64 > LIMIT {
            return Err(ListError::Framing("32 MiB implementation limit".into()));
        }
        let records = parse(bytes).map_err(|e| ListError::Framing(e.to_string()))?;
        let index = validate(&records).map_err(|e| ListError::Structure(e.to_string()))?;
        Ok(Self { records, index })
    }
    pub fn records(&self) -> &Records<'a> {
        &self.records
    }
    pub fn plan(&self, path: Option<&str>) -> std::result::Result<Value, ListError> {
        plan(&self.records, &self.index, path).map_err(|e| ListError::Selection(e.to_string()))
    }
    pub fn encode(&self) -> String {
        encode(&self.records)
    }
}
