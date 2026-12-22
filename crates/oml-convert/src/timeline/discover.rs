//! Build two linked snapshots in one private stage. Keep alternatives out
//! of the active dependency closure and never replace missing active media.
use super::{Edit, Input, MAX_TARGETS, files, mime, missing, sidecar};
use crate::{
    files_in,
    model::{self, Row, id, now},
    report, sha,
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use oml_rust::{List, validate::portable};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct Discover {
    #[command(flatten)]
    input: Input,
    /// New destination outside the trusted edit folder.
    output: PathBuf,
    /// Require a same-stem .XML for each active MP4 or MOV file.
    #[arg(long)]
    paired_xml: bool,
    #[arg(long)]
    name: Option<String>,
    #[arg(
        long,
        default_value = "Rights unspecified. Obtain permission from the rights holder."
    )]
    terms: String,
}
struct Media {
    asset: String,
    file: Row,
}
struct Stage<'a> {
    source: &'a Path,
    folder: PathBuf,
    media: BTreeMap<String, Media>,
    gaps: Vec<String>,
    skipped: Vec<usize>,
    required: Vec<String>,
    alternatives: Vec<String>,
}

fn file(name: &str, owner: &str, role: &str, kind: &str, size: u64, digest: &str) -> Row {
    Row::new(
        "file",
        &id(),
        &[
            ("asset", owner),
            ("name", name),
            ("path", &format!("data/{name}")),
            ("mime", kind),
            ("size", &size.to_string()),
            ("sha256", digest),
            ("role", role),
        ],
    )
}
impl Stage<'_> {
    fn stage(&mut self, name: &str, kind: &str, owner: &str, role: &str) -> Result<Option<Row>> {
        let path = Path::new(name);
        let source = match files::open(self.source, path) {
            Ok(f) => f,
            Err(e) if missing(&e) => return Ok(None),
            Err(e) => return Err(e.context("Cannot open a declared media file safely")),
        };
        let size = source.metadata()?.len();
        let hashes = files::copy_open(source, &self.folder, path, size, false)?;
        ensure!(size > 0, "Empty media file");
        Ok(Some(file(name, owner, role, kind, size, &hashes.sha256)))
    }
    fn companion(&mut self, name: &str, owner: &str, record: &mut Row, index: usize) -> Result<()> {
        let xml = sidecar(name);
        if let Some(existing) = self.media.get(&xml) {
            record.add("requires", existing.file.key());
        } else if let Some(row) = self.stage(&xml, "application/xml", owner, "sidecar")? {
            record.add("requires", row.key());
            self.media.insert(
                xml,
                Media {
                    asset: owner.into(),
                    file: row,
                },
            );
        } else {
            self.gaps
                .push(format!("Required XML for reference {index} is unavailable"));
            record.add("unresolved", "Required XML sidecar missing");
        }
        Ok(())
    }
    fn collect(&mut self, edit: &Edit, paired: bool) -> Result<()> {
        self.gaps.clone_from(&edit.evidence.issues);
        let mut seen = BTreeSet::new();
        for (active, targets) in [
            (true, &edit.evidence.refs),
            (false, &edit.evidence.alternatives),
        ] {
            for (offset, name) in targets
                .iter()
                .filter(|n| seen.insert(n.as_str()))
                .enumerate()
            {
                let i = offset + 1;
                let valid = portable(&format!("data/{name}"));
                let Some(kind) = mime(name).filter(|_| valid) else {
                    if active {
                        self.gaps.push(if valid {
                            format!("Reference {i} has unsupported media type")
                        } else {
                            format!("Reference {i} is not a supported relative path")
                        });
                    } else {
                        self.skipped.push(i);
                    }
                    continue;
                };
                let owner = id();
                let Some(mut row) = self.stage(name, kind, &owner, "original")? else {
                    if active {
                        self.gaps.push(format!("Reference {i} is unavailable"));
                    } else {
                        self.skipped.push(i);
                    }
                    continue;
                };
                if active {
                    if paired && kind.starts_with("video/") {
                        self.companion(name, &owner, &mut row, i)?;
                    }
                    self.required.push(row.key().into());
                } else {
                    self.alternatives.push(row.key().into());
                }
                self.media.insert(
                    name.clone(),
                    Media {
                        asset: owner,
                        file: row,
                    },
                );
            }
        }
        if self.required.is_empty() && self.gaps.is_empty() {
            self.gaps
                .push("No supported external media identified".into());
        }
        Ok(())
    }
    fn coverage(&self) -> &'static str {
        if self.gaps.is_empty() {
            "complete"
        } else if self.required.is_empty() {
            "unknown"
        } else {
            "partial"
        }
    }
    fn add_edit(&mut self, edit: &Edit) {
        let owner = id();
        let mut row = file(
            &edit.name,
            &owner,
            "edit",
            edit.mime,
            edit.raw.len() as u64,
            &sha(&edit.raw),
        );
        row.add("discovery", "scan");
        row.add("method", &edit.method);
        row.add("coverage", self.coverage());
        for (field, values) in [
            ("requires", &self.required),
            ("alternative", &self.alternatives),
            ("unresolved", &self.gaps),
        ] {
            for v in values {
                row.add(field, v);
            }
        }
        self.media.insert(
            edit.name.clone(),
            Media {
                asset: owner,
                file: row,
            },
        );
    }
    fn snapshot(&self, base: &Row, edit: &str, parent: Option<&str>) -> Result<Vec<u8>> {
        let mut rows = Vec::new();
        let checked = now();
        for (name, item) in &self.media {
            if !item.file.values("role").any(|role| role == "sidecar") {
                rows.push(Row::new("asset", &item.asset, &[("name", name)]));
            }
            rows.push(item.file.clone());
            let local = parent.is_none() || name == edit;
            let key = if local {
                format!("data/{name}")
            } else {
                name.clone()
            };
            let copy = id();
            rows.push(Row::new(
                "copy",
                &copy,
                &[
                    ("file", item.file.key()),
                    ("store", if local { "package" } else { "shelf" }),
                    ("key", &key),
                ],
            ));
            rows.push(Row::new(
                "event",
                &id(),
                &[
                    ("copy", &copy),
                    ("at", &checked),
                    ("outcome", "verified"),
                    ("agent", "Open Media List scanner 0.5"),
                ],
            ));
        }
        let mut project = base.clone();
        project.revise(&checked, parent);
        rows.insert(0, project);
        model::encode_rows(&rows)
    }
}

fn inventory(list: &List, name: &str, alternatives: &[String]) -> Result<Value> {
    let mut plan = list.plan(Some(&format!("data/{name}")))?;
    let selected = plan["selected"]
        .as_array()
        .context("Missing selection")?
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let mut files = Vec::new();
    let mut edits = Vec::new();
    for (path, (key, r)) in files_in(list) {
        if !selected.contains(key) {
            continue;
        }
        let local = r.get("role") == "edit";
        if local {
            edits.push(json!({"path":path,"coverage":r.get("coverage"),"discovery":"scan","method":r.get("method"),"alternatives":alternatives}));
        }
        files.push(json!({"localPath":path,"identifier":key,"role":r.get("role"),"embedded":local,"stores":[if local{"package"}else{"shelf"}]}));
    }
    plan["files"] = Value::Array(files);
    plan["edits"] = Value::Array(edits);
    Ok(plan)
}

impl Discover {
    pub fn run(&self) -> Result<Value> {
        let mut edit = self.input.load()?;
        ensure!(
            portable(&format!("data/{}", edit.name)),
            "Use a portable edit filename"
        );
        ensure!(
            edit.evidence
                .refs
                .iter()
                .chain(&edit.evidence.alternatives)
                .collect::<BTreeSet<_>>()
                .len()
                <= MAX_TARGETS,
            "Too many media targets"
        );
        if self.paired_xml {
            edit.method
                .push_str(" plus required same-stem uppercase XML for video");
        }
        let path = std::path::absolute(&self.input.edit)?;
        let source = path.parent().context("Missing edit directory")?;
        let output = std::path::absolute(&self.output)?;
        files::publish(source, &output, |dest| {
            let complete = dest.join("complete");
            let offline = dest.join("offline");
            let folder = complete.join("data");
            fs::create_dir_all(&folder)?;
            fs::create_dir_all(offline.join("data"))?;
            files::write(&folder, &edit.name, &edit.raw)?;
            files::write(&offline.join("data"), &edit.name, &edit.raw)?;
            let mut stage = Stage {
                source,
                folder,
                media: BTreeMap::new(),
                gaps: Vec::new(),
                skipped: Vec::new(),
                required: Vec::new(),
                alternatives: Vec::new(),
            };
            stage.collect(&edit, self.paired_xml)?;
            stage.add_edit(&edit);
            let base = Row::new(
                "project",
                &id(),
                &[
                    ("name", self.name.as_deref().unwrap_or(&edit.name)),
                    ("description", "Recovery list for a saved edit"),
                    ("license", &self.terms),
                    (
                        "recovery",
                        "Check all selected bytes. Map shelf to the authorised complete media directory.",
                    ),
                ],
            );
            let bytes = stage.snapshot(&base, &edit.name, None)?;
            let first = List::decode(&bytes)?;
            files::write(&complete, "Project.ml", &bytes)?;
            let child = stage.snapshot(
                &base,
                &edit.name,
                Some(crate::project(&first).1.get("revision")),
            )?;
            let second = List::decode(&child)?;
            report::continuity(&first, &second)?;
            files::write(&offline, "Project.ml", &child)?;
            ensure!(
                files::read(source, Path::new(&edit.name))? == edit.raw,
                "Edit changed during discovery"
            );
            Ok(
                json!({"output":output,"coverage":stage.coverage(),"method":edit.method,
                "unlistedAlternativeIndices":stage.skipped,"verifiedFiles":stage.media.len(),"editor":"untested",
                "offlinePlan":inventory(&second,&edit.name,&stage.alternatives)?}),
            )
        })
    }
}
