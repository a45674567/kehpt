//! Resolve all ownership and reference links before opening payloads. A
//! consumed entity cannot be reused by another owner. The native validator
//! checks identities, paths, graph semantics, timestamps and digests.
use super::{META, PROFILE, RESERVED, Version, descriptor, json::parse, profile};
use crate::{
    files,
    model::{self, Row},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

struct Fields(Map<String, Value>);
impl Fields {
    fn new(value: Value) -> Result<Self> {
        let Value::Object(map) = value else {
            anyhow::bail!("Expected legacy object")
        };
        Ok(Self(map))
    }
    fn take(&mut self, key: &str) -> Result<Value> {
        self.0.remove(key).with_context(|| format!("Missing {key}"))
    }
    fn text(&mut self, key: &str) -> Result<String> {
        let Value::String(value) = self.take(key)? else {
            anyhow::bail!("Expected text for {key}")
        };
        Ok(value)
    }
    fn array(&mut self, key: &str) -> Result<Vec<Value>> {
        let Value::Array(values) = self.take(key)? else {
            anyhow::bail!("Expected list for {key}")
        };
        Ok(values)
    }
    fn links(&mut self, key: &str) -> Result<Vec<String>> {
        self.array(key)?
            .into_iter()
            .map(|v| {
                let mut link = Fields::new(v)?;
                let target = link.text("@id")?;
                ensure!(link.0.is_empty(), "Extra reference fields");
                Ok(target)
            })
            .collect()
    }
    fn texts(&mut self, key: &str, row: &mut Row, field: &str) -> Result<()> {
        if self.0.contains_key(key) {
            for v in self.array(key)? {
                row.add(field, v.as_str().context("Expected string list")?);
            }
        }
        Ok(())
    }
    fn optional(&mut self, key: &str, row: &mut Row, field: &str) -> Result<()> {
        if self.0.contains_key(key) {
            row.add(field, &self.text(key)?);
        }
        Ok(())
    }
    fn finish(self, rows: &mut Vec<Row>, mut row: Row) -> Result<()> {
        for (key, value) in self.0 {
            ensure!(
                key.starts_with("oml:x-") && key != RESERVED,
                "Unexpected or reserved legacy field"
            );
            row.add(&key[4..], value.as_str().context("Extension must be text")?);
        }
        rows.push(row);
        Ok(())
    }
}

struct Graph {
    nodes: BTreeMap<String, Fields>,
    files: BTreeMap<String, String>,
    version: Version,
}
impl Graph {
    fn read(raw: &[u8]) -> Result<Self> {
        let mut doc = Fields::new(parse(raw)?)?;
        let context = doc.take("@context")?;
        let version = [Version::V1, Version::V2]
            .into_iter()
            .find(|v| context == v.context())
            .context("Unknown legacy context")?;
        let entries = doc.array("@graph")?;
        ensure!(doc.0.is_empty(), "Unexpected document fields");
        let mut nodes = BTreeMap::new();
        let mut files = BTreeMap::new();
        for entry in entries {
            let mut fields = Fields::new(entry)?;
            let key = fields.text("@id")?;
            if fields.0.get("@type").is_some_and(|t| t == "File") {
                let id = fields
                    .0
                    .get("identifier")
                    .and_then(Value::as_str)
                    .context("Missing file identity")?;
                // These identities may be expanded into many linked records.
                ensure!(oml_rust::wire::identity(id), "Invalid file identifier");
                files.insert(key.clone(), id.to_owned());
            } else if !matches!(key.as_str(), "./" | META | PROFILE) {
                ensure!(oml_rust::wire::identity(&key), "Invalid entity identifier");
            }
            ensure!(nodes.insert(key, fields).is_none(), "Duplicate entity");
        }
        for (name, expected) in [(META, descriptor()), (PROFILE, profile(version))] {
            let mut fixed = nodes
                .remove(name)
                .context("Missing descriptor or profile")?;
            fixed.0.insert("@id".into(), json!(name));
            ensure!(
                Value::Object(fixed.0) == expected,
                "Unexpected descriptor or profile"
            );
        }
        Ok(Self {
            nodes,
            files,
            version,
        })
    }
    fn entity(&mut self, key: &str, kind: &str) -> Result<Fields> {
        let mut fields = self
            .nodes
            .remove(key)
            .context("Missing or multiply owned entity")?;
        ensure!(fields.text("@type")? == kind, "Wrong reference type");
        Ok(fields)
    }
    fn records(mut self) -> Result<Vec<u8>> {
        let mut rows = Vec::new();
        let mut root = self.entity("./", "Dataset")?;
        ensure!(
            root.take("conformsTo")? == json!({"@id":PROFILE}),
            "Missing profile binding"
        );
        let parts = root.links("hasPart")?;
        let mut required: BTreeSet<_> = self.files.keys().map(String::as_str).collect();
        required.insert(PROFILE);
        for part in &parts {
            ensure!(
                required.remove(part.as_str()),
                "Unexpected or repeated part"
            );
        }
        ensure!(required.is_empty(), "Incomplete part membership");
        let mut project = Row::new(
            "project",
            &root.text("identifier")?,
            &[
                ("name", &root.text("name")?),
                ("description", &root.text("description")?),
                ("license", &root.text("license")?),
                ("published", &root.text("datePublished")?),
                ("revision", &root.text("oml:revision")?),
                ("recovery", &root.text("oml:recovery")?),
            ],
        );
        root.texts("oml:previous", &mut project, "parent")?;
        let assets = root.links("oml:assets")?;
        root.finish(&mut rows, project)?;
        for key in assets {
            let mut asset = self.entity(&key, "oml:Asset")?;
            let row = Row::new("asset", &key, &[("name", &asset.text("name")?)]);
            let children = asset.links("oml:representations")?;
            asset.finish(&mut rows, row)?;
            for file in children {
                self.file(&mut rows, &key, &file)?;
            }
        }
        ensure!(self.nodes.is_empty(), "Unowned legacy entities");
        model::encode_rows(&rows)
    }

    fn file(&mut self, rows: &mut Vec<Row>, asset: &str, key: &str) -> Result<()> {
        let mut f = self.entity(key, "File")?;
        let fid = f.text("identifier")?;
        let path = f.text("localPath")?;
        let role = f.text("oml:role")?;
        let mut row = Row::new(
            "file",
            &fid,
            &[
                ("asset", asset),
                ("path", &path),
                ("role", &role),
                ("name", &f.text("name")?),
                ("mime", &f.text("encodingFormat")?),
                ("size", &f.text("contentSize")?),
                ("sha256", &f.text("sha256")?),
            ],
        );
        for field in ["sha512", "sourcePath", "coverage"] {
            f.optional(&format!("oml:{field}"), &mut row, field)?;
        }
        f.texts("oml:unresolved", &mut row, "unresolved")?;
        if role == "edit" {
            edit(&mut f, &mut row, self.version)?;
        }
        for field in ["requires", "derivedFrom"] {
            let property = format!("oml:{field}");
            if f.0.contains_key(&property) {
                for reference in f.links(&property)? {
                    row.add(
                        field,
                        self.files
                            .get(&reference)
                            .context("Unresolved legacy file reference")?,
                    );
                }
            }
        }
        let copies = f.links("oml:copies")?;
        f.finish(rows, row)?;
        let mut local = false;
        for copy in copies {
            local |= self.copy(rows, &fid, &copy)?;
        }
        if local {
            ensure!(key == path, "Embedded file address mismatch");
        } else {
            let uuid = fid
                .strip_prefix("urn:uuid:")
                .context("Invalid file identifier")?;
            ensure!(
                key == format!("#file-{uuid}"),
                "External file address mismatch"
            );
        }
        Ok(())
    }

    fn copy(&mut self, rows: &mut Vec<Row>, file: &str, key: &str) -> Result<bool> {
        let mut c = self.entity(key, "oml:Copy")?;
        let store = c.text("oml:store")?;
        let mut row = Row::new(
            "copy",
            key,
            &[
                ("file", file),
                ("store", &store),
                ("key", &c.text("oml:key")?),
            ],
        );
        c.optional("oml:objectVersion", &mut row, "version")?;
        c.optional("oml:domain", &mut row, "domain")?;
        if c.0.contains_key("oml:events") {
            for eid in c.links("oml:events")? {
                let mut e = self.entity(&eid, "oml:Observation")?;
                let event = Row::new(
                    "event",
                    &eid,
                    &[
                        ("copy", key),
                        ("at", &e.text("oml:at")?),
                        ("agent", &e.text("oml:agent")?),
                        ("outcome", &e.text("oml:outcome")?),
                    ],
                );
                e.finish(rows, event)?;
            }
        }
        c.finish(rows, row)?;
        Ok(store == "package")
    }
}

fn edit(fields: &mut Fields, row: &mut Row, version: Version) -> Result<()> {
    if version == Version::V2 {
        row.add("discovery", &fields.text("oml:discovery")?);
        fields.optional("oml:method", row, "method")?;
    }
    if fields.0.contains_key(RESERVED) {
        let mut extra = Fields::new(parse(fields.text(RESERVED)?.as_bytes())?)?;
        if version == Version::V1 {
            row.add("discovery", &extra.text("discovery")?);
            extra.optional("method", row, "method")?;
        } else {
            ensure!(
                extra.0.contains_key("alternative"),
                "Missing reserved alternatives"
            );
        }
        extra.texts("alternative", row, "alternative")?;
        ensure!(extra.0.is_empty(), "Unknown edit extension member");
    } else if version == Version::V1 {
        row.add("discovery", "unspecified");
    }
    Ok(())
}

pub(super) fn package(root: &Path) -> Result<(Version, Vec<u8>)> {
    let graph = Graph::read(&files::read(root, Path::new(META))?)?;
    // The profile is required offline documentation. Never execute it.
    ensure!(
        !files::read(root, Path::new(PROFILE))?.is_empty(),
        "Missing legacy profile"
    );
    Ok((graph.version, graph.records()?))
}
