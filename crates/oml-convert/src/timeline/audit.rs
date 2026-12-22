use super::{MAX_TARGETS, files, mime, missing, otio, read_input, sidecar};
use anyhow::Result;
use clap::Args;
use oml_rust::{List, validate::portable};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct Audit {
    /// Trusted local folder containing data/.
    folder: PathBuf,
    /// Portable edit path beginning with data/.
    #[arg(long)]
    select: String,
    /// Also require uppercase XML sidecars for active MP4 and MOV files.
    #[arg(long)]
    paired_xml: bool,
    /// Check that the selected list dependencies cover the edit's active paths.
    #[arg(long)]
    list: Option<PathBuf>,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    ok: bool,
    paired_xml: bool,
    declared_checked: bool,
    required: BTreeSet<String>,
    alternatives: BTreeSet<String>,
    missing: Vec<String>,
    invalid: Vec<String>,
    undeclared: Vec<String>,
    issues: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unlisted_alternatives: Option<usize>,
}
impl Report {
    fn check(&mut self, folder: &Path, name: &str, edit: bool) -> Option<Vec<u8>> {
        let result = files::open(folder, Path::new(name));
        let mut bytes = Vec::new();
        match result {
            Err(e) if missing(&e) => self.missing.push(name.into()),
            Ok(file)
                if (&file)
                    .take(if edit { 8 * 1024 * 1024 + 1 } else { 1 })
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && (edit || !bytes.is_empty()) =>
            {
                return Some(bytes);
            }
            _ => self.invalid.push(name.into()),
        }
        None
    }
    fn targets(&mut self, raw: &[u8], parent: &str) -> bool {
        let Ok(scan) = otio::scan(raw, true) else {
            self.issues
                .push("Unreadable, malformed or unsupported OTIO edit".into());
            return false;
        };
        self.issues = scan.issues;
        if scan.refs.len() + scan.alternatives.len() > MAX_TARGETS {
            self.issues.push("Too many media targets".into());
            return false;
        }
        for (active, targets) in [(true, scan.refs), (false, scan.alternatives)] {
            for (i, t) in targets.iter().enumerate() {
                let path = format!("{parent}/{t}");
                let kind = mime(&path);
                if !portable(&path) || kind.is_none() {
                    if active {
                        self.issues.push(format!(
                            "Unsupported active media path or format at target {}",
                            i + 1
                        ));
                    } else {
                        *self.unlisted_alternatives.get_or_insert(0) += 1;
                    }
                } else if active {
                    if self.paired_xml && kind.is_some_and(|s| s.starts_with("video/")) {
                        self.required.insert(sidecar(&path));
                    }
                    self.required.insert(path);
                } else {
                    self.alternatives.insert(path);
                }
            }
        }
        self.alternatives.retain(|p| !self.required.contains(p));
        if self
            .required
            .iter()
            .map(|p| p.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            != self.required.len()
        {
            self.issues
                .push("Active paths collide under case folding".into());
        }
        true
    }
}
impl Audit {
    pub fn run(&self) -> Result<Value> {
        let mut r = Report {
            paired_xml: self.paired_xml,
            declared_checked: self.list.is_some(),
            ..Report::default()
        };
        let edit = &self.select;
        if !edit.starts_with("data/") || !portable(edit) || super::extension(edit) != "otio" {
            r.issues
                .push("Select a portable data/ path to an OTIO edit".into());
            return Ok(serde_json::to_value(r)?);
        }
        r.required.insert(edit.clone());
        if let Some(raw) = r.check(&self.folder, edit, true)
            && r.targets(&raw, edit.rsplit_once('/').map_or("", |(parent, _)| parent))
        {
            if let Some(path) = &self.list {
                let bytes = read_input(path)?;
                let list = List::decode(&bytes)?;
                let plan = list.plan(Some(edit))?;
                let record = crate::files_in(&list)[edit.as_str()].1;
                if record.get("role") != "edit" || record.get("sha256") != crate::sha(&raw) {
                    r.issues.push("Selected edit differs from the list".into());
                }
                let declared = plan["selected"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|id| list.records()[id].get("path"))
                    .collect::<BTreeSet<_>>();
                r.undeclared = r
                    .required
                    .iter()
                    .filter(|p| !declared.contains(p.as_str()))
                    .cloned()
                    .collect();
            }
            for path in r.required.clone() {
                if &path != edit {
                    r.check(&self.folder, &path, false);
                }
            }
            r.ok = r.missing.is_empty()
                && r.invalid.is_empty()
                && r.issues.is_empty()
                && r.undeclared.is_empty();
        }
        Ok(serde_json::to_value(r)?)
    }
}

/// Check one verified OTIO edit against the exact selection that a restore
/// will publish. Paths are logical destinations, sizes are verified bytes.
/// This also handles a resume where some files remain in the destination.
///
/// # Errors
/// Returns an error for changed or unreadable edit bytes or a failed report encoding.
pub fn audit_selection(
    edit: &str,
    source: &Path,
    expected_sha256: &str,
    sizes: &std::collections::BTreeMap<&str, u64>,
    paired_xml: bool,
) -> Result<Value> {
    let mut r = Report {
        paired_xml,
        declared_checked: true,
        ..Report::default()
    };
    if !edit.starts_with("data/") || !portable(edit) || super::extension(edit) != "otio" {
        r.issues
            .push("Select a portable data/ path to an OTIO edit".into());
    } else {
        r.required.insert(edit.to_owned());
        let bytes = read_input(source)?;
        anyhow::ensure!(
            crate::sha(&bytes) == expected_sha256,
            "Edit changed before audit"
        );
        if r.targets(&bytes, edit.rsplit_once('/').map_or("", |(p, _)| p)) {
            for path in &r.required {
                match sizes.get(path.as_str()) {
                    Some(0) => r.invalid.push(path.clone()),
                    None => {
                        r.undeclared.push(path.clone());
                        r.missing.push(path.clone());
                    }
                    Some(_) => (),
                }
            }
            r.ok = r.issues.is_empty() && r.invalid.is_empty() && r.undeclared.is_empty();
        }
    }
    Ok(serde_json::to_value(r)?)
}
