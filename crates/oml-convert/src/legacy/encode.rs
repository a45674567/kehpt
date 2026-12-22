//! Project a verified child snapshot to one of the two historical envelopes.
//! Ignore no fields silently. The caller decodes and compares all records.
use super::{PROFILE, RESERVED, Version, descriptor, profile};
use crate::{
    files_in,
    model::{self, Row},
    project,
};
use anyhow::{Result, ensure};
use oml_rust::{List, wire::Record};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn link(id: &str) -> Value {
    json!({"@id":id})
}

fn properties(node: &mut Value, r: &Record, fields: &[&str]) {
    for &key in fields {
        if let Some(value) = r.values(key).next() {
            node[format!("oml:{key}")] = json!(value);
        }
    }
    for (key, value) in r.fields().filter(|(k, _)| k.starts_with("x-")) {
        node[format!("oml:{key}")] = json!(value);
    }
}

fn file(
    id: &str,
    f: &Record,
    row: &Row,
    addresses: &BTreeMap<&str, String>,
    copies: &[Value],
    version: Version,
    extended: &mut Vec<String>,
) -> Result<Value> {
    let mut node = json!({
        "@id":addresses[id],"@type":"File","identifier":id,"name":f.get("name"),
        "localPath":f.get("path"),"encodingFormat":f.get("mime"),"contentSize":f.get("size"),
        "sha256":f.get("sha256"),"oml:role":f.get("role"),"oml:copies":copies
    });
    properties(&mut node, f, &["coverage", "sourcePath", "sha512"]);
    for key in ["requires", "derivedFrom"] {
        let refs: Vec<_> = row
            .values(key)
            .map(|target| link(&addresses[target]))
            .collect();
        if !refs.is_empty() {
            node[format!("oml:{key}")] = Value::Array(refs);
        }
    }
    let unresolved: Vec<_> = row.values("unresolved").collect();
    if !unresolved.is_empty() {
        node["oml:unresolved"] = json!(unresolved);
    }
    let mut extra = json!({});
    for key in ["discovery", "method"] {
        if let Some(value) = f.values(key).next() {
            if version == Version::V2 {
                node[format!("oml:{key}")] = json!(value);
            } else {
                extra[key] = json!(value);
            }
        }
    }
    let alternatives: Vec<_> = row.values("alternative").collect();
    if !alternatives.is_empty() {
        extra["alternative"] = json!(alternatives);
    }
    if extra != json!({}) {
        node[RESERVED] = Value::String(serde_json::to_string(&extra)?);
        extended.push(id.to_owned());
    }
    Ok(node)
}

type Links<'a> = BTreeMap<&'a str, Vec<Value>>;

fn instances<'a>(list: &'a List, nodes: &mut Vec<Value>) -> Links<'a> {
    let mut events = Links::new();
    let mut copies = Links::new();
    for (&id, r) in list.records().iter().filter(|(_, r)| r.kind == "event") {
        let mut event = json!({"@id":id,"@type":"oml:Observation"});
        properties(&mut event, r, &["agent", "outcome", "at"]);
        nodes.push(event);
        events.entry(r.get("copy")).or_default().push(link(id));
    }
    for (&id, r) in list.records().iter().filter(|(_, r)| r.kind == "copy") {
        let mut copy = json!({"@id":id,"@type":"oml:Copy"});
        properties(&mut copy, r, &["store", "key", "domain"]);
        if let Some(version) = r.values("version").next() {
            copy["oml:objectVersion"] = json!(version);
        }
        if let Some(items) = events.remove(id) {
            copy["oml:events"] = Value::Array(items);
        }
        nodes.push(copy);
        copies.entry(r.get("file")).or_default().push(link(id));
    }
    copies
}

pub(super) fn document(
    list: &List,
    raw: &[u8],
    version: Version,
    extended: &mut Vec<String>,
) -> Result<Vec<u8>> {
    let mut nodes = vec![descriptor(), profile(version)];
    let ordered = model::ordered_rows(raw)?;
    let rows: BTreeMap<_, _> = ordered.iter().map(|row| (row.key(), row)).collect();
    let local: BTreeSet<_> = list
        .records()
        .values()
        .filter(|r| r.kind == "copy" && r.get("store") == "package")
        .map(|r| r.get("file"))
        .collect();
    let inventory = files_in(list);
    let mut addresses = BTreeMap::new();
    let mut parts = vec![link(PROFILE)];
    let mut reps = Links::new();
    for (&path, &(id, f)) in &inventory {
        let address = if local.contains(id) {
            path.to_owned()
        } else {
            format!("#file-{}", &id[9..])
        };
        parts.push(link(&address));
        reps.entry(f.get("asset")).or_default().push(link(&address));
        addresses.insert(id, address);
    }
    // A short UUID may expand to a long path on every dependency edge.
    // Bound repeated addresses before allocating expanded JSON links.
    let mut remaining = crate::files::LIMIT;
    for row in ordered
        .iter()
        .filter(|row| addresses.contains_key(row.key()))
    {
        for target in row.values("requires").chain(row.values("derivedFrom")) {
            remaining = remaining
                .checked_sub(addresses[target].len() as u64)
                .ok_or_else(|| anyhow::anyhow!("Legacy metadata exceeds 16 MiB"))?;
        }
    }
    let mut assets = Vec::new();
    for (id, files) in reps {
        let record = &list.records()[id];
        let mut asset = json!({"@id":id,"@type":"oml:Asset","name":record.get("name"),
                             "oml:representations":files});
        properties(&mut asset, record, &[]);
        assets.push(link(id));
        nodes.push(asset);
    }
    let (id, p) = project(list);
    let mut root = json!({
        "@id":"./","@type":"Dataset","identifier":id,"name":p.get("name"),
        "description":p.get("description"),"license":p.get("license"),
        "datePublished":p.get("published"),"conformsTo":link(PROFILE),
        "oml:previous":p.values("parent").collect::<Vec<_>>(),
        "oml:assets":assets,"hasPart":parts
    });
    properties(&mut root, p, &["revision", "recovery"]);
    nodes.push(root);
    let mut copies = instances(list, &mut nodes);
    for (id, f) in inventory.into_values() {
        let copy_links = copies.remove(id).unwrap_or_default();
        nodes.push(file(
            id,
            f,
            rows[id],
            &addresses,
            &copy_links,
            version,
            extended,
        )?);
    }
    let mut doc = json!({"@context":version.context()});
    doc["@graph"] = Value::Array(nodes);
    let mut bytes = serde_json::to_vec(&doc)?;
    bytes.push(b'\n');
    ensure!(
        bytes.len() as u64 <= crate::files::LIMIT,
        "Legacy metadata exceeds 16 MiB"
    );
    Ok(bytes)
}
