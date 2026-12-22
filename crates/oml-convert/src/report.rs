//! Compare actual returned declarations, without printing private names,
//! paths, individual hashes or opaque extension values.
use crate::{Format, files_in, missing, project};
use anyhow::{Result, ensure};
use oml_rust::List;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub struct Estimate {
    pub bytes: u128,
    pub complete: bool,
}
impl Estimate {
    pub fn new(list: &List) -> Result<Self> {
        let selection = list.plan(None)?;
        let bytes = selection["totalBytes"]
            .as_str()
            .unwrap_or_default()
            .parse()?;
        Ok(Self {
            bytes,
            complete: selection["declaredCoverageComplete"] == true,
        })
    }

    pub fn temporary(&self) -> u128 {
        // At most 16 MiB of records, each with a u64 payload size.
        2 * self.bytes
    }

    pub fn receipt(&self, kind: Format, list: &List) -> Value {
        json!({
            "format": kind.name(),
            "files": files_in(list).len(),
            "payloadBytes": self.bytes.to_string(),
            "temporaryPayloadBytes": self.temporary().to_string(),
            "unembeddedFiles": missing(list),
            "requiresLossAcceptance": kind != Format::Bagit,
            "sourceTag": kind == Format::Bagit,
            "declaredCoverageComplete": self.complete,
            "mediaChecked": false
        })
    }
}

pub fn continuity(before: &List, after: &List) -> Result<()> {
    check_child(before, after, false)
}
pub fn check_child(before: &List, after: &List, update_recovery: bool) -> Result<()> {
    let stable = |(k, _): &(&str, &str)| {
        !(matches!(*k, "published" | "revision" | "parent")
            || (update_recovery && *k == "recovery"))
    };
    let (a, p) = project(before);
    let (b, q) = project(after);
    ensure!(
        a == b && q.values("parent").eq([p.get("revision")]),
        "Parent mismatch"
    );
    let gone: BTreeSet<_> = before
        .records()
        .iter()
        .filter(|(_, r)| r.kind == "copy" && r.get("store") == "package")
        .map(|(&key, _)| key)
        .collect();
    for (&key, r) in before.records() {
        let restored = after.records().get(key);
        if gone.contains(key) || gone.contains(r.get("copy")) {
            ensure!(restored.is_none(), "Reused a local copy or event");
        } else if key != a {
            ensure!(restored == Some(r), "Changed retained record");
        } else {
            ensure!(
                r.fields().filter(stable).eq(q.fields().filter(stable)),
                "Project changed"
            );
        }
    }
    Ok(())
}

fn payload<'a>(list: &'a List) -> BTreeMap<&'a str, (&'a str, &'a str)> {
    files_in(list)
        .into_iter()
        .map(|(path, (_, f))| (path, (f.get("size"), f.get("sha256"))))
        .collect()
}

// Values in one OML field are unique, so each fact occurs at most once.
type Fact<'a> = (&'a str, &'a str, &'a str, &'a str);
fn facts<'a>(list: &'a List) -> BTreeSet<Fact<'a>> {
    let mut out = BTreeSet::new();
    for (&key, r) in list.records() {
        let category = match r.kind {
            "file" => "fileIds",
            "asset" => "assetIds",
            "event" => "eventIds",
            "copy" => "copyIds",
            "project" => "projectIds",
            _ => unreachable!("validated kind"),
        };
        out.insert((category, key, "", ""));
        if r.kind == "copy" {
            let copies = if r.get("store") == "package" {
                "packageCopies"
            } else {
                "externalCopies"
            };
            out.insert((copies, key, "", ""));
        }
        for (k, v) in r.fields() {
            let item = match (r.kind, k) {
                (_, k) if k.starts_with("x-") => ("extensions", key, k, v),
                ("file", "name") => ("fileNames", key, "", v),
                ("asset", "name") => ("assetNames", key, "", v),
                (
                    "file",
                    "asset" | "role" | "mime" | "sha512" | "coverage" | "discovery" | "method"
                    | "sourcePath" | "requires" | "alternative" | "derivedFrom" | "unresolved",
                ) => (k, key, "", v),
                _ => continue,
            };
            out.insert(item);
        }
    }
    out
}

fn counts<'a, 'b: 'a>(facts: impl Iterator<Item = &'a Fact<'b>>) -> BTreeMap<&'b str, usize> {
    let mut totals = BTreeMap::new();
    for &(category, ..) in facts {
        *totals.entry(category).or_default() += 1;
    }
    totals
}

pub fn compare(kind: Format, before: &List, after: &List, digest: &str) -> Result<Value> {
    ensure!(payload(before) == payload(after), "Payload mismatch");
    let (prior, p) = project(before);
    let (current, q) = project(after);
    let linked = q.values("parent").any(|v| v == p.get("revision"));
    if linked {
        continuity(before, after)?;
    }
    ensure!(
        linked == (kind == Format::Bagit),
        "Unexpected revision continuity"
    );
    let mut changed: BTreeSet<_> = p
        .fields()
        .chain(q.fields())
        .map(|(k, _)| k)
        .filter(|k| !k.starts_with("x-") && !p.values(k).eq(q.values(k)))
        .collect();
    // Project IDs are record keys, so fields() does not include them.
    if prior != current {
        changed.insert("id");
    }
    let roles = files_in(before)
        .values()
        .filter(|(id, r)| {
            after
                .records()
                .get(id)
                .is_some_and(|s| s.get("role") != r.get("role"))
        })
        .count();
    let x = facts(before);
    let y = facts(after);
    Ok(
        json!({"format":kind.name(),"sourceManifestSha256":digest,"exactSourceTag":kind==Format::Bagit,
        "verifiedFiles":files_in(after).len(),"editor":"untested","senderAuthenticated":false,
        "samePayload":true,"retainedFileIdsWithChangedRole":roles,
        "revisionContinuity":if linked {"validated"}else{"independent inventory"},
        "newRevision":p.get("revision")!=q.get("revision"),"recordsParent":linked,
        "projectFieldsChanged":changed,"retained":counts(x.intersection(&y)),
        "removed":counts(x.difference(&y)),"added":counts(y.difference(&x))}),
    )
}
