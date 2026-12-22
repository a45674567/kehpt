//! Borrow the OML graph, keeping the exact original envelope for checkout.
use crate::files;
use anyhow::{Context, Result, ensure};
use oml_rust::{
    List,
    wire::{Record, Records},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub struct Package<'a> {
    pub raw: &'a [u8],
    list: List<'a>,
    pub project: &'a str,
    pub revision: &'a str,
    pub bytes: u64,
    pub seal: String,
}
impl<'a> Package<'a> {
    pub fn decode(raw: &'a [u8]) -> Result<Self> {
        let list = List::decode(raw)?;
        let graph = list.records();
        let (&project, root) = graph
            .iter()
            .find(|(_, r)| r.kind == "project")
            .context("Missing project")?;
        let revision = root.get("revision");
        let local: BTreeSet<_> = graph
            .values()
            .filter(|r| r.kind == "copy" && r.get("store") == "package")
            .map(|r| r.get("file"))
            .collect();
        let mut bytes = 0_u64;
        for (id, f) in graph.iter().filter(|(_, f)| f.kind == "file") {
            ensure!(
                local.contains(id),
                "First materialize a complete ordinary package"
            );
            ensure!(
                matches!(f.get("coverage"), "" | "complete") && f.get("unresolved").is_empty(),
                "Unresolved edit requirements"
            );
            bytes = bytes
                .checked_add(f.get("size").parse()?)
                .context("Project exceeds u64 byte range")?;
        }
        Ok(Self {
            raw,
            list,
            project,
            revision,
            bytes,
            seal: files::sha(raw),
        })
    }
    pub fn graph(&self) -> &Records<'a> {
        self.list.records()
    }
    pub fn files(&self) -> impl Iterator<Item = (&'a str, &Record<'a>)> {
        self.graph()
            .iter()
            .filter(|(_, r)| r.kind == "file")
            .map(|(&id, r)| (id, r))
    }
    pub fn parents(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.graph()[self.project].values("parent")
    }
    pub fn verify(&self, path: &Path) -> Result<()> {
        for (_, file) in self.files() {
            files::verify(path, file, std::io::sink())?;
        }
        Ok(())
    }
    pub fn check_parent(&self, old: &Self) -> Result<()> {
        ensure!(
            old.project == self.project && self.parents().any(|id| id == old.revision),
            "Wrong parent"
        );
        for (id, prev) in old.graph() {
            let Some(next) = self.graph().get(id) else {
                continue;
            };
            ensure!(next.kind == prev.kind, "Identity changed {id}");
            let fixed: &[&str] = match prev.kind {
                "file" => &["size", "sha256", "role"],
                "copy" => &["file", "store", "key", "version"],
                "event" => &["copy", "at", "outcome", "agent"],
                _ => &[],
            };
            ensure!(
                fixed.iter().all(|k| prev.get(k) == next.get(k)),
                "Immutable identity reused {id}"
            );
            if !prev.get("sha512").is_empty() && !next.get("sha512").is_empty() {
                ensure!(
                    prev.get("sha512") == next.get("sha512"),
                    "Changed SHA-512 {id}"
                );
            }
            for (key, value) in prev.fields().filter(|(k, _)| k.starts_with("x-")) {
                ensure!(next.get(key) == value, "Lost extension {key}");
            }
        }
        Ok(())
    }
    pub fn compare(&self, other: &Self) -> Result<Value> {
        ensure!(
            self.project == other.project,
            "Choose versions of one project"
        );
        let before: BTreeMap<_, _> = self.files().collect();
        let after: BTreeMap<_, _> = other.files().collect();
        let mut changes = Vec::new();
        let mut added: BTreeSet<_> = after
            .keys()
            .copied()
            .filter(|id| !before.contains_key(id))
            .collect();
        let removed: Vec<_> = before
            .keys()
            .copied()
            .filter(|id| !after.contains_key(id))
            .collect();
        let group = |f: &Record<'_>| (f.get("asset").to_owned(), f.get("role").to_owned());
        let mut candidates = BTreeMap::new();
        for &id in &added {
            candidates
                .entry(group(after[id]))
                .or_insert_with(Vec::new)
                .push(id);
        }
        let mut lost = BTreeMap::new();
        for &id in &removed {
            *lost.entry(group(before[id])).or_insert(0usize) += 1;
        }
        for id in removed {
            let key = group(before[id]);
            let old = record_json(id, before[id]);
            if let Some([new]) = candidates
                .get(&key)
                .map(Vec::as_slice)
                .filter(|_| lost[&key] == 1)
            {
                changes.push(json!({"change":"replacement","before":old,"after":record_json(new,after[new])}));
                added.remove(new);
            } else {
                changes.push(json!({"change":"removed","before":old}));
            }
        }
        for id in added {
            changes.push(json!({"change":"added","after":record_json(id,after[id])}));
        }
        for (&id, &f) in &before {
            if let Some(&g) = after.get(id).filter(|&&g| g != f) {
                changes.push(
                    json!({"change":"record","before":record_json(id,f),"after":record_json(id,g)}),
                );
            }
        }
        Ok(json!({"before":self.revision,"after":other.revision,"changes":changes}))
    }
}

pub fn record_json(id: &str, record: &Record<'_>) -> Value {
    let mut result = json!({"id":id,"kind":record.kind});
    for (k, v) in record.fields() {
        if result.get(k).is_some() {
            continue;
        }
        result[k] = if matches!(
            k,
            "requires" | "parent" | "alternative" | "derivedFrom" | "unresolved"
        ) {
            json!(record.values(k).collect::<Vec<_>>())
        } else {
            json!(v)
        };
    }
    result
}
