// Keep opaque values borrowed from the input. The model deliberately discards
// record and field order, which have no meaning in this format.
use crate::{check, Result};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use uuid::{Uuid, Variant};

pub type Records<'a> = BTreeMap<&'a str, Record<'a>>;
#[derive(Debug, PartialEq)]
pub struct Record<'a> {
    pub kind: &'a str,
    fields: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

impl<'a> Record<'a> {
    pub fn new(kind: &'a str, pairs: &[(&'a str, &'a str)]) -> Self {
        Self {
            kind,
            fields: pairs
                .iter()
                .map(|&(k, v)| (k, BTreeSet::from([v])))
                .collect(),
        }
    }

    pub fn add(&mut self, key: &'a str, value: &'a str) {
        self.fields.entry(key).or_default().insert(value);
    }

    pub fn fields(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        self.fields
            .iter()
            .flat_map(|(&k, items)| items.iter().map(move |&v| (k, v)))
    }

    pub fn values(&self, key: &str) -> impl Iterator<Item = &'a str> + '_ {
        self.fields.get(key).into_iter().flatten().copied()
    }

    // Missing optional fields are distinguishable from every legal value.
    pub fn get(&self, key: &str) -> &'a str {
        self.values(key).next().unwrap_or("")
    }

    fn validate_schema(&self) -> Result<()> {
        let schema = match self.kind {
            "project" => "name description license published revision parent* recovery",
            "asset" => "name",
            "file" => "asset name path mime size sha256 sha512? role sourcePath? requires* alternative* derivedFrom* coverage? discovery? method? unresolved*",
            "copy" => "file store key version? domain?",
            "event" => "copy at outcome agent",
            _ => return Err("unknown record kind".into()),
        };
        for token in schema.split_whitespace() {
            if !token.ends_with(['?', '*']) && !self.fields.contains_key(token) {
                return Err(format!("{} lacks {token}", self.kind).into());
            }
        }
        for (&key, values) in &self.fields {
            let token = schema
                .split_whitespace()
                .find(|t| t.trim_end_matches(['?', '*']) == key);
            check(token.is_some() || extension(key), "unknown field")?;
            check(
                values.len() == 1 || token.is_some_and(|t| t.ends_with('*')),
                "repeated single field",
            )?;
        }
        Ok(())
    }
}

fn extension(key: &str) -> bool {
    let Some(name) = key.strip_prefix("x-") else {
        return false;
    };
    name.split('.').count() >= 3
        && name.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

pub fn identity(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|u| {
        u.urn().to_string() == id
            && (1..=8).contains(&u.get_version_num())
            && u.get_variant() == Variant::RFC4122
    })
}

pub fn parse(raw: &[u8]) -> Result<Records<'_>> {
    let (body, seal) = raw.split_at(raw.len().checked_sub(70).ok_or("truncated list")?);
    check(
        body.ends_with(b"\n") && seal == format!("seal\t{:x}\n", Sha256::digest(body)).as_bytes(),
        "missing or incorrect seal",
    )?;
    let mut lines = std::str::from_utf8(body)?.split_terminator('\n');
    check(
        matches!(
            lines.next(),
            Some("Open Media List 0.3" | "Open Media List 0.4" | "Open Media List 0.5")
        ),
        "unsupported header",
    )?;
    let mut records = Records::new();
    while let Some(head) = lines.next() {
        let (kind, id) = head.split_once('\t').ok_or("bad record header")?;
        check(identity(id), "invalid record ID")?;
        let mut row = Record::new(kind, &[]);
        loop {
            let line = lines.next().ok_or("unfinished record")?;
            if line == "end" {
                break;
            }
            let (key, value) = line.split_once('\t').ok_or("bad field line")?;
            check(
                !value.bytes().any(|b| b < 32 || b == 127)
                    && value.chars().any(|c| !c.is_whitespace() && c != '\u{feff}'),
                "control or blank value",
            )?;
            check(
                row.fields.entry(key).or_default().insert(value),
                "duplicate field value",
            )?;
        }
        row.validate_schema()?;
        check(records.insert(id, row).is_none(), "duplicate ID")?;
    }
    Ok(records)
}

pub fn encode(records: &Records) -> String {
    let mut out = String::from("Open Media List 0.5\n");
    for (id, row) in records {
        writeln!(out, "{}\t{id}", row.kind).unwrap();
        for (key, values) in &row.fields {
            for value in values {
                writeln!(out, "{key}\t{value}").unwrap();
            }
        }
        out.push_str("end\n");
    }
    let digest = Sha256::digest(out.as_bytes());
    writeln!(out, "seal\t{digest:x}").unwrap();
    out
}
