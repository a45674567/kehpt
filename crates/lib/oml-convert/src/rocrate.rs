//! Flat attached RO-Crate inventory. The context is a fixed literal and is
//! never resolved. The typed decoder rejects duplicate and unknown fields.
use crate::{
    files, files_in,
    model::{self, Row, id},
    project,
};
use anyhow::{Context, Result, ensure};
use oml_rust::{List, wire::identity};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor, value::MapAccessDeserializer},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

const META: &str = "ro-crate-metadata.json";
const SPEC: &str = "https://w3id.org/ro/crate/1.3";
const CONTEXT: &str = "https://w3id.org/ro/crate/1.3/context";
pub const LOSSES: [&str; 5] = [
    "Independent inventory only. Keep the source and any governing agreements.",
    "No asset grouping or asset IDs, roles, edit coverage, dependencies, alternatives or lineage.",
    "No copy identity, external stores, history, revision chain, recovery policy or extensions.",
    "No source paths, SHA-512 declarations or machine-readable obligations.",
    "Import assigns one new asset per file and uses document for every role.",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(rename = "@context")]
    context: String,
    #[serde(rename = "@graph")]
    graph: Vec<Node>,
}

// Serde also accepts positional arrays for structs. Require JSON objects,
// including for single-field links, and reject explicit null strings.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    #[serde(rename = "@id")]
    id: String,
}
struct Reference(String);
impl<'de> Deserialize<'de> for Reference {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Object;
        impl<'de> Visitor<'de> for Object {
            type Value = Reference;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an @id object")
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                m: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                Link::deserialize(MapAccessDeserializer::new(m)).map(|link| Reference(link.id))
            }
        }
        d.deserialize_map(Object)
    }
}
fn optional<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Size {
    Text(String),
    Number(u64),
}

#[derive(Deserialize)]
#[serde(tag = "@type", deny_unknown_fields, rename_all_fields = "camelCase")]
enum Node {
    CreativeWork {
        #[serde(rename = "@id")]
        id: String,
        about: Reference,
        conforms_to: Reference,
    },
    Dataset {
        #[serde(rename = "@id")]
        id: String,
        #[serde(default, deserialize_with = "optional")]
        identifier: Option<String>,
        name: String,
        description: String,
        date_published: String,
        license: String,
        has_part: Vec<Reference>,
    },
    File {
        #[serde(rename = "@id")]
        id: String,
        #[serde(default, deserialize_with = "optional")]
        identifier: Option<String>,
        #[serde(default, deserialize_with = "optional")]
        name: Option<String>,
        #[serde(default, deserialize_with = "optional")]
        encoding_format: Option<String>,
        content_size: Size,
        sha256: String,
    },
}

fn identifier(value: Option<String>, path: &str, generated: &mut Vec<String>) -> Result<String> {
    if let Some(s) = value {
        ensure!(!s.trim().is_empty(), "Blank identifier");
        if identity(&s) {
            return Ok(s);
        }
    }
    generated.push(path.to_owned());
    Ok(id())
}

fn decode(raw: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    ensure!(
        raw.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
        "Expected a JSON object"
    );
    let doc: Document = serde_json::from_slice(raw)?;
    ensure!(doc.context == CONTEXT, "Expected RO-Crate 1.3 context");
    let mut nodes = BTreeMap::new();
    for node in doc.graph {
        let key = match &node {
            Node::CreativeWork { id, .. } | Node::Dataset { id, .. } | Node::File { id, .. } => {
                id.clone()
            }
        };
        ensure!(nodes.insert(key, node).is_none(), "Duplicate node");
    }
    let Some(Node::CreativeWork {
        about, conforms_to, ..
    }) = nodes.remove(META)
    else {
        anyhow::bail!("Missing descriptor")
    };
    ensure!(
        about.0 == "./" && conforms_to.0 == SPEC,
        "Invalid descriptor"
    );
    let Some(Node::Dataset {
        identifier: project_id,
        name,
        description,
        date_published,
        license,
        has_part,
        ..
    }) = nodes.remove("./")
    else {
        anyhow::bail!("Missing dataset")
    };
    ensure!(!has_part.is_empty(), "Empty dataset");
    let mut generated = Vec::new();
    let key = identifier(project_id, "./", &mut generated)?;
    let mut rows = vec![Row::new(
        "project",
        &key,
        &[
            ("revision", &id()),
            ("name", &name),
            ("description", &description),
            ("published", &date_published),
            ("license", &license),
            (
                "recovery",
                "Inventory only. Every role is a placeholder. Consult the source crate and agreements.",
            ),
        ],
    )];
    for Reference(path) in has_part {
        let Some(Node::File {
            identifier: file_id,
            name,
            encoding_format,
            content_size,
            sha256,
            ..
        }) = nodes.remove(&path)
        else {
            anyhow::bail!("Missing or repeated file")
        };
        let size = match content_size {
            Size::Number(n) => n.to_string(),
            Size::Text(s) => s,
        };
        let key = identifier(file_id, &path, &mut generated)?;
        let basename = path.rsplit('/').next().context("Missing file name")?;
        model::document(
            &mut rows,
            &key,
            &path,
            name.as_deref().unwrap_or(basename),
            encoding_format
                .as_deref()
                .unwrap_or("application/octet-stream"),
            &size,
            &sha256,
        );
    }
    ensure!(nodes.is_empty(), "Unreferenced entities");
    Ok((model::encode_rows(&rows)?, generated))
}

fn receipt(list: &List, generated: &[String]) -> Value {
    json!({"verifiedFiles":files_in(list).len(),"generatedIdentifiersFor":generated,
        "lossy":true,"losses":LOSSES,"editor":"untested"})
}

pub fn export(root: &Path, list: &List, stage: &Path) -> Result<Value> {
    ensure!(
        list.plan(None)?["declaredCoverageComplete"] == true,
        "INCOMPLETE: unresolved project dependencies"
    );
    let (key, p) = project(list);
    let inventory = files_in(list);
    let parts: Vec<_> = inventory.keys().map(|path| json!({"@id":path})).collect();
    let mut graph = vec![
        json!({"@id":META,"@type":"CreativeWork","about":{"@id":"./"},"conformsTo":{"@id":SPEC}}),
        json!({"@id":"./","@type":"Dataset","identifier":key,"name":p.get("name"),
            "description":p.get("description"),"datePublished":p.get("published"),
            "license":p.get("license"),"hasPart":parts}),
    ];
    for (path, (key, r)) in inventory {
        graph.push(
            json!({"@id":path,"@type":"File","identifier":key,"name":r.get("name"),
            "encodingFormat":r.get("mime"),"contentSize":r.get("size"),"sha256":r.get("sha256")}),
        );
    }
    let mut raw = serde_json::to_vec_pretty(&json!({"@context":CONTEXT,"@graph":graph}))?;
    raw.push(b'\n');
    files::write(stage, META, &raw)?;
    decode(&raw)?;
    files::transfer(root, Some(stage), list)?;
    Ok(receipt(list, &[]))
}
pub fn import(root: &Path, stage: &Path) -> Result<Value> {
    let (raw, generated) = decode(&files::read(root, Path::new(META))?)?;
    let list = List::decode(&raw)?;
    files::transfer(root, Some(stage), &list)?;
    files::write(stage, "Project.ml", &raw)?;
    Ok(receipt(&list, &generated))
}
