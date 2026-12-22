//! Build new records in owned storage, then validate with the independent
//! reader. No external string is interpreted as an OML field or record.
use anyhow::{Context, Result, ensure};
use oml_rust::List;
use std::fmt::Write;
use uuid::Uuid;

pub fn id() -> String {
    Uuid::new_v4().urn().to_string()
}
pub fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
#[derive(Clone)]
pub struct Row {
    kind: String,
    id: String,
    fields: Vec<(String, String)>,
}
impl Row {
    pub fn new(kind: &str, key: &str, fields: &[(&str, &str)]) -> Self {
        Self {
            kind: kind.to_owned(),
            id: key.to_owned(),
            fields: fields
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        }
    }
}

pub fn document(
    rows: &mut Vec<Row>,
    key: &str,
    path: &str,
    name: &str,
    mime: &str,
    size: &str,
    sha: &str,
) {
    let asset = id();
    rows.push(Row::new("asset", &asset, &[("name", name)]));
    rows.push(Row::new(
        "file",
        key,
        &[
            ("asset", &asset),
            ("path", path),
            ("name", name),
            ("mime", mime),
            ("role", "document"),
            ("size", size),
            ("sha256", sha),
        ],
    ));
    copy(rows, key, path, None);
}

pub fn copy(rows: &mut Vec<Row>, key: &str, path: &str, verified_at: Option<&str>) {
    let copy = id();
    rows.push(Row::new(
        "copy",
        &copy,
        &[("file", key), ("store", "package"), ("key", path)],
    ));
    if let Some(at) = verified_at {
        rows.push(Row::new(
            "event",
            &id(),
            &[
                ("copy", &copy),
                ("at", at),
                ("outcome", "verified"),
                ("agent", "OML BagIt importer"),
            ],
        ));
    }
}

/// Read the fields of an already validated snapshot in wire order. This
/// preserves the original presentation of repeated dependencies on repack.
pub fn ordered_rows(raw: &[u8]) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    let mut lines = std::str::from_utf8(raw)?.lines().skip(1);
    while let Some(header) = lines.next() {
        let (kind, key) = header.split_once('\t').context("Missing record ID")?;
        if kind == "seal" {
            break;
        }
        let mut row = Row::new(kind, key, &[]);
        for line in lines.by_ref() {
            if line == "end" {
                break;
            }
            let (k, v) = line.split_once('\t').context("Missing field value")?;
            row.fields.push((k.to_owned(), v.to_owned()));
        }
        rows.push(row);
    }
    Ok(rows)
}

impl Row {
    pub fn add(&mut self, field: &str, value: &str) {
        self.fields.push((field.to_owned(), value.to_owned()));
    }

    pub fn values<'a>(&'a self, field: &'a str) -> impl Iterator<Item = &'a str> {
        self.fields
            .iter()
            .filter(move |(k, _)| k == field)
            .map(|(_, v)| v.as_str())
    }

    pub fn key(&self) -> &str {
        &self.id
    }

    pub fn replace(&mut self, field: &str, value: &str) {
        self.fields.retain(|(k, _)| k != field);
        self.add(field, value);
    }

    pub fn revise(&mut self, at: &str, parent: Option<&str>) {
        self.fields
            .retain(|(k, _)| !matches!(k.as_str(), "revision" | "parent" | "published"));
        self.fields.push(("revision".into(), id()));
        self.fields.push(("published".into(), at.to_owned()));
        if let Some(key) = parent {
            self.fields.push(("parent".into(), key.to_owned()));
        }
    }
}

pub fn encode_rows(rows: &[Row]) -> Result<Vec<u8>> {
    let mut body = String::from("Open Media List 0.5\n");
    for row in rows {
        // An untrusted legacy identifier, field name or value must
        // never introduce another record or change the wire framing.
        ensure!(oml_rust::wire::identity(&row.id), "Invalid identifier");
        writeln!(body, "{}\t{}", row.kind, row.id)?;
        for (k, v) in &row.fields {
            ensure!(
                !k.bytes().chain(v.bytes()).any(|b| b < 32 || b == 127),
                "Control character in field"
            );
            writeln!(body, "{k}\t{v}")?;
        }
        body.push_str("end\n");
        ensure!(
            body.len() as u64 + 70 <= super::files::LIMIT,
            "List exceeds 16 MiB"
        );
    }
    let digest = super::sha(body.as_bytes());
    writeln!(body, "seal\t{digest}")?;
    List::decode(body.as_bytes())?;
    Ok(body.into_bytes())
}
