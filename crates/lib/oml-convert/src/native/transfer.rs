//! The selection is fixed before any payload is read. A mismatched preferred
//! copy fails the operation. Never silently switch to a different location.
use super::{Recover, Selected, Sources, finish, read, selected, version};
use crate::{
    audit_selection, files,
    model::{self, now},
};
use anyhow::{Context, Result, ensure};
use oml_rust::{List, wire::Record};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

type Stream = fn(&str, std::fs::File, u64, bool, &mut std::fs::File) -> Result<files::Hashes>;
pub(super) struct Stores {
    roots: BTreeMap<String, PathBuf>,
    stream: Stream,
}

impl Stores {
    pub fn new(list: &Path, bindings: &[String]) -> Result<Self> {
        let path = std::path::absolute(list)?;
        let mut map = BTreeMap::from([(
            "package".into(),
            path.parent().context("Missing parent")?.to_owned(),
        )]);
        for arg in bindings {
            let (alias, value) = arg
                .split_once('=')
                .context("STORE: expected alias=directory")?;
            ensure!(
                alias.len() <= 63
                    && alias.starts_with(|c: char| c.is_ascii_lowercase())
                    && alias
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    && !value.is_empty(),
                "STORE: invalid mapping"
            );
            let folder = std::path::absolute(value)?.components().collect();
            ensure!(
                map.insert(alias.to_owned(), folder).is_none(),
                "STORE: duplicate or reserved alias"
            );
        }
        Ok(Self {
            roots: map,
            stream: |_, source, size, extra, sink| files::digest(source, size, extra, sink),
        })
    }
    pub fn publish(&self, out: &Path, op: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let target = std::path::absolute(out)?;
        let parent = target
            .parent()
            .context("Missing output parent")?
            .canonicalize()?;
        let name = target.file_name().context("Missing output name")?;
        ensure!(parent.is_dir(), "Expected output parent directory");
        for (alias, root) in &self.roots {
            if alias == "package" {
                let tree = root.canonicalize()?.join("data");
                ensure!(
                    !parent.join(name).starts_with(&tree),
                    "OUTPUT: inside package media"
                );
                if let Ok(base) = tree.canonicalize() {
                    ensure!(!parent.starts_with(base), "OUTPUT: inside package media");
                }
            } else {
                files::external(root, &parent)?;
            }
        }
        files::publish_under(&parent, &target, op)
    }
}

struct Choice<'a> {
    record: &'a Record<'a>,
    copy: &'a Record<'a>,
    index: usize,
}

fn choose<'a>(items: &[Selected<'a>], stores: &Stores, log: &mut Value) -> Vec<Choice<'a>> {
    let mut observations = Vec::new();
    let mut missing = Vec::new();
    let mut pending = Vec::new();
    let mut choices = Vec::new();
    let mut paths = Vec::new();
    for item in items {
        let record = item.record;
        let path = record.get("path");
        paths.push(path);
        pending.extend(item.row.values("unresolved").map(str::to_owned));
        if matches!(record.get("coverage"), "partial" | "unknown") {
            pending.push(format!("{path} coverage {}", record.get("coverage")));
        }
        let mut best = None;
        for &(id, copy) in &item.copies {
            let alias = copy.get("store");
            let mut row = json!({"path":path,"copy":id,"store":alias,"outcome":"unchecked"});
            if !copy.get("version").is_empty() {
                row["reason"] = json!("unsupported-version");
            } else if !stores.roots.contains_key(alias) {
                row["reason"] = json!("unmapped");
            } else {
                let rank = (alias != "package", alias, copy.get("key"), id);
                if best.as_ref().is_none_or(|(old, _)| rank < *old) {
                    best = Some((
                        rank,
                        Choice {
                            record,
                            copy,
                            index: observations.len(),
                        },
                    ));
                }
            }
            observations.push(row);
        }
        if let Some((_, choice)) = best {
            choices.push(choice);
        } else {
            missing.push(path);
        }
    }
    log["selected"] = json!(paths);
    log["copies"] = Value::Array(observations);
    log["notChecked"] = json!(missing);
    log["unresolved"] = json!(pending);
    log["verified"] = json!([]);
    log["staged"] = json!([]);
    log["editor"] = json!("untested");
    choices
}

fn check_one(
    choice: &Choice,
    stores: &Stores,
    stage: Option<&Path>,
    layout: &BTreeMap<String, String>,
    log: &mut Value,
) -> Result<()> {
    let f = choice.record;
    let path = f.get("path");
    let target = Path::new(layout.get(path).map_or(path, String::as_str));
    let alias = choice.copy.get("store");
    let key = choice.copy.get("key");
    let source = files::open(&stores.roots[alias], Path::new(key));
    let row = &mut log["copies"][choice.index];
    let file = match source {
        Ok(file) => file,
        Err(err) => {
            let reason =
                if err.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) {
                    "missing"
                } else {
                    "unreachable"
                };
            row["outcome"] = json!(reason);
            row["checkedAt"] = json!(now());
            anyhow::bail!("{}: {path} (copy {})", reason.to_uppercase(), row["copy"]);
        }
    };
    let extra = !f.get("sha512").is_empty();
    let size = f.get("size").parse()?;
    let result = if let Some(root) = stage {
        files::stage_open(root, target, |sink| {
            (stores.stream)(path, file, size, extra, sink)
        })
    } else {
        files::digest(file, size, extra, std::io::sink())
    }
    .and_then(|hashes| hashes.check(f));
    if let Err(err) = result {
        if let Some(step) = err.downcast_ref::<files::OutputStep>() {
            log["outputFailure"] = json!({"path":path,"phase":step.0});
            return Err(err.context("OUTPUT"));
        }
        let reason = if err.is::<std::io::Error>() {
            "unreachable"
        } else {
            "mismatch"
        };
        row["outcome"] = json!(reason);
        row["checkedAt"] = json!(now());
        return Err(err.context(format!(
            "{}: {path} (copy {})",
            reason.to_uppercase(),
            row["copy"]
        )));
    }
    let at = now();
    row["outcome"] = json!("verified");
    row["checkedAt"] = json!(at);
    let checked = json!({"path":path,"copy":row["copy"],"store":alias,"checkedAt":at});
    log["verified"]
        .as_array_mut()
        .context("Missing observations")?
        .push(checked);
    if let Some(root) = stage {
        if let Err(error) = files::open(root, target)
            .and_then(|staged| files::digest(staged, size, extra, std::io::sink()))
            .and_then(|saved| saved.check(f))
        {
            log["outputFailure"] = json!({"path":path,"phase":"readback"});
            return Err(error.context("OUTPUT: staged payload changed"));
        }
        log["staged"]
            .as_array_mut()
            .context("Missing stage report")?
            .push(json!({"path":path,"checkedAt":at}));
    }
    Ok(())
}

pub(super) fn process(
    list: &List,
    raw: &[u8],
    selection: Option<&str>,
    stores: &Stores,
    stage: Option<&Path>,
    photo_layout: bool,
    log: &mut Value,
) -> Result<()> {
    let rows = model::ordered_rows(raw)?;
    let items = selected(list, &rows, &list.plan(selection)?)?;
    let layout = if photo_layout {
        super::photos::layout(&items, selection.context("Select a photo")?, log)?
    } else {
        BTreeMap::new()
    };
    let choices = choose(&items, stores, log);
    if stage.is_some() {
        ensure!(
            choices.len() == items.len() && log["unresolved"] == json!([]),
            "INCOMPLETE: unresolved dependencies or unmapped copies"
        );
    }
    for choice in choices {
        check_one(&choice, stores, stage, &layout, log)?;
    }
    Ok(())
}
impl Sources {
    fn execute(&self, request: Option<&Recover>) -> Result<Value> {
        let input = &self.selection.input;
        let raw = read(&input.list)?;
        let list = input.decode(&raw)?;
        let selection = self.selection.select.as_deref();
        let stores = Stores::new(&input.list, &self.store)?;
        let mut report = json!({"formatVersion":version(&raw)?});
        let result = if let Some(opts) = request {
            let audit_edit = if opts.audit {
                let edit = selection.context("AUDIT: select an OTIO edit")?;
                let (_, record) = crate::files_in(&list)
                    .get(edit)
                    .copied()
                    .context("AUDIT: missing edit")?;
                ensure!(
                    record.get("role") == "edit" && edit.to_ascii_lowercase().ends_with(".otio"),
                    "AUDIT: expected an OTIO edit"
                );
                Some((edit, record))
            } else {
                None
            };
            let out = std::path::absolute(&opts.out)?;
            stores
                .publish(&out, |stage| {
                    process(
                        &list,
                        &raw,
                        selection,
                        &stores,
                        Some(stage),
                        opts.photo_layout,
                        &mut report,
                    )?;
                    if let Some((edit, record)) = audit_edit {
                        let files = crate::files_in(&list);
                        let sizes = report["selected"]
                            .as_array()
                            .context("Missing selection")?
                            .iter()
                            .filter_map(Value::as_str)
                            .map(|name| Ok((name, files[name].1.get("size").parse()?)))
                            .collect::<Result<BTreeMap<_, _>>>()?;
                        let audit = audit_selection(
                            edit,
                            &stage.join(edit),
                            record.get("sha256"),
                            &sizes,
                            opts.paired_xml,
                        )?;
                        report["audit"] = audit;
                        ensure!(
                            report["audit"]["ok"] == true,
                            "AUDIT: selected handover failed independent check"
                        );
                    }
                    ensure!(read(&input.list)? == raw, "List changed during recovery");
                    Ok(())
                })
                .map(|()| {
                    report["output"] = json!(out);
                    report["scope"] = json!(if opts.audit {
                        "verified selected bytes and scoped reference audit"
                    } else {
                        "verified selected bytes"
                    });
                })
        } else {
            process(&list, &raw, selection, &stores, None, false, &mut report)
        };
        finish(report, result)
    }
    pub fn verify(&self) -> Result<Value> {
        self.execute(None)
    }
}
impl Recover {
    pub fn run(&self) -> Result<Value> {
        self.sources.execute(Some(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::File,
        io::{self, Seek, Write},
    };
    const SIDE: &str = "data/B/C001.xml";
    struct Broken<'a>(&'a mut File);
    impl Write for Broken<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.write_all(&bytes[..1])?;
            Err(io::Error::from_raw_os_error(
                rustix::io::Errno::NOSPC.raw_os_error(),
            ))
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }
    fn interrupted(
        path: &str,
        src: File,
        size: u64,
        extra: bool,
        sink: &mut File,
    ) -> Result<files::Hashes> {
        if path == SIDE {
            return files::digest(src, size, extra, Broken(sink));
        }
        files::digest(src, size, extra, sink)
    }
    fn damaged(
        path: &str,
        src: File,
        size: u64,
        extra: bool,
        sink: &mut File,
    ) -> Result<files::Hashes> {
        let hashes = files::digest(src, size, extra, &mut *sink)?;
        if path == SIDE {
            sink.rewind()?;
            sink.write_all(b"!")?;
        }
        Ok(hashes)
    }
    fn fault(name: &str, stream: Stream) -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../standards/open-media-list/conformance");
        let cases: Value = serde_json::from_slice(&std::fs::read(root.join("faults.json"))?)?;
        let case = cases["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == name)
            .unwrap();
        let path = root.join("valid/cut.ml");
        let bytes = read(&path)?;
        let list = List::decode(&bytes)?;
        let mut stores = Stores::new(&path, &[format!("shelf={}", root.join("shelf").display())])?;
        stores.stream = stream;
        let tmp = tempfile::tempdir()?;
        let dest = tmp.path().join("output");
        let mut report = json!({});
        let outcome = stores.publish(&dest, |stage| {
            process(
                &list,
                &bytes,
                cases["selection"].as_str(),
                &stores,
                Some(stage),
                false,
                &mut report,
            )
        });
        let error = finish(report, outcome).unwrap_err();
        let r = crate::failure(&error);
        assert_eq!(
            r["outputFailure"],
            json!({"path":SIDE,"phase":case["phase"]})
        );
        assert_eq!(r["selected"], cases["order"]);
        let outcomes = r["copies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| &v["outcome"])
            .collect::<Vec<_>>();
        assert_eq!(json!(outcomes), case["outcomes"]);
        assert_eq!(r["verified"][0]["path"], "data/B/C001.bin");
        assert_eq!(r["staged"].as_array().unwrap().len(), 1);
        assert_eq!(std::fs::read_dir(tmp.path())?.count(), 0);
        Ok(())
    }
    #[test]
    fn interrupted_write_preserves_prior_verification() -> Result<()> {
        fault("interrupt", interrupted)
    }
    #[test]
    fn damaged_stage_does_not_discredit_source() -> Result<()> {
        fault("damaged-stage", damaged)
    }
}
