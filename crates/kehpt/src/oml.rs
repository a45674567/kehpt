//! Trusted local export jobs and untrusted, data-only OML input.
use crate::storage::*;
use anyhow::{anyhow, ensure, Context, Result};
use oml_rust::{
    validate::portable,
    wire::{Record, Records},
    List,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(clap::Args)]
pub struct Options {
    #[command(subcommand)]
    action: Action,
}
#[derive(clap::Subcommand)]
enum Action {
    /// Make a portable package from your local job brief or completed gather receipt.
    Export {
        job: PathBuf,
        output: PathBuf,
        #[arg(long)]
        parent: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Read a sealed list without opening any media.
    Plan(Input),
    /// Verify ordinary files and optionally search a separate folder by digest.
    Verify(Input),
    /// Copy the verified selection to a fresh directory.
    Restore {
        #[command(flatten)]
        input: Input,
        output: PathBuf,
        /// Recheck and reuse identical files in an interrupted restore.
        #[arg(long)]
        resume: bool,
    },
}
#[derive(clap::Args)]
struct Input {
    list: PathBuf,
    #[arg(long)]
    select: Option<String>,
    #[arg(long)]
    brief: Option<PathBuf>,
    #[arg(long, value_name = "ALIAS=FOLDER")]
    store: Vec<String>,
    #[arg(long)]
    relink: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    purpose: String,
    files: Vec<Item>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    path: String,
    role: String,
    sha256: Option<String>,
    previous: Option<String>,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    derived_from: Vec<String>,
}
fn id() -> String {
    Uuid::new_v4().urn().to_string()
}
fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
fn original<'a>(f: &Record<'a>) -> &'a str {
    f.values("sourcePath")
        .next()
        .unwrap_or_else(|| &f.get("path")[5..])
}
fn file(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file(), "Expected an ordinary file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(meta.nlink() == 1, "Linked files are unsupported");
    }
    Ok(())
}
fn checked(path: &Path) -> Result<Vec<u8>> {
    file(path)?;
    oml_rust::read_list(path).map_err(|e| anyhow!("{e}"))
}
fn job(path: &Path, base: &Path) -> Result<Job> {
    file(path)?;
    let v = read_json(path, 16 << 20)?;
    let job: Job = if v.get("entries").is_some() {
        ensure!(
            v["completed"] == true
                && v.get("error") == Some(&Value::Null)
                && v["manifest"] == json!(absolute(path)?)
                && path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("kehpt-gather-"),
            "Expected a completed gather in its original folder"
        );
        let mut files = Vec::new();
        let mut copied = 0usize;
        for e in v["entries"].as_array().context("Invalid gather entries")? {
            copied += usize::from(e["copied"].as_bool().context("Missing transfer result")?);
            let dest = Path::new(e["dest"].as_str().context("Missing destination")?);
            let name = within(base, dest)?
                .strip_prefix(base)?
                .to_str()
                .context("Invalid name")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            ensure!(
                name.split_once('/').is_some_and(|(d, _)| d
                    .strip_prefix("drive-")
                    .is_some_and(|n| n.parse::<u64>().is_ok())),
                "Unexpected gather path"
            );
            file(dest)?;
            ensure!(
                e["bytes"] == dest.metadata()?.len(),
                "Size changed for {name}"
            );
            files.push(Item {
                path: name,
                role: "document".into(),
                sha256: Some(e["sha256"].as_str().context("Missing digest")?.into()),
                previous: None,
                requires: vec![],
                derived_from: vec![],
            });
        }
        ensure!(
            v["copied"] == copied && v["already_present"] == files.len() - copied,
            "Gather counts disagree"
        );
        Job {
            purpose: "inventory".into(),
            files,
        }
    } else {
        serde_json::from_value(v)?
    };
    ensure!(
        matches!(
            job.purpose.as_str(),
            "retouch" | "conform" | "archive" | "review" | "inventory"
        ) && !job.files.is_empty(),
        "Choose a purpose and list the files"
    );
    let mut seen = BTreeSet::new();
    for f in &job.files {
        ensure!(
            f.path.split('/').all(|s| !s.is_empty()
                && !s.starts_with('.')
                && !s.contains(['\\', ':'])
                && !s.chars().any(char::is_control))
                && seen.insert(&f.path),
            "Unsafe or duplicate job path"
        );
        ensure!(
            !matches!(f.role.as_str(), "edit" | "proxy" | "preview" | "derivative")
                || !f.requires.is_empty()
                || !f.derived_from.is_empty(),
            "Missing relationships for {}",
            f.path
        );
    }
    Ok(job)
}
fn materialize<'a>(
    files: impl Iterator<Item = (&'a Path, &'a str, &'a str)>,
    out: &Path,
    manifest: Option<&str>,
    resume: bool,
) -> Result<()> {
    let target = destination(out)?;
    if !resume {
        ensure!(!target.try_exists()?, "Choose a new output directory");
    } else {
        ensure!(target.is_dir(), "Resume needs an existing folder");
    }
    let tmp = tempfile::tempdir_in(target.parent().context("Missing output parent")?)?;
    for (src, name, hash) in files {
        let dest = within(&target, &target.join(name))?;
        if dest.try_exists()? {
            file(&dest)?;
            ensure!(
                resume && digest(&dest)? == hash,
                "Destination conflict at {name}"
            );
            continue;
        }
        copy_verified(src, &tmp.path().join(name), hash)?;
    }
    if let Some(text) = manifest {
        atomic(&tmp.path().join("Project.ml"), text.as_bytes(), false)?;
    }
    if !resume {
        fs::create_dir(&target)?;
    }
    let mut staged = walk(tmp.path())?;
    staged.sort_by_key(|s| s == &tmp.path().join("Project.ml"));
    for src in staged {
        let dest = within(&target, &target.join(src.strip_prefix(tmp.path())?))?;
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::hard_link(&src, &dest).context("Output requires local no-clobber hard links")?;
    }
    Ok(())
}
struct Entry<'a> {
    item: &'a Item,
    src: PathBuf,
    path: String,
    hash: String,
    size: String,
    asset: String,
    fid: String,
    cid: String,
}
fn export(path: &Path, out: &Path, parent: Option<&Path>, dry: bool) -> Result<Value> {
    let base = root(absolute(path)?.parent().context("Missing parent")?)?;
    let job = job(path, &base)?;
    let raw = parent.map(checked).transpose()?;
    let old = raw.as_deref().map(List::decode).transpose()?;
    let prior = old.as_ref().map(List::records);
    let project = prior.and_then(|db| db.iter().find(|(_, r)| r.kind == "project"));
    let pid = project.map_or_else(id, |(&key, _)| key.to_string());
    let mut prior_files = BTreeMap::new();
    if let Some(db) = prior {
        for (&k, r) in db.iter().filter(|(_, r)| r.kind == "file") {
            ensure!(
                prior_files.insert(original(r), (k, r)).is_none(),
                "Ambiguous parent source names"
            );
        }
    }
    let mut entries = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut mapped = vec![];
    for item in &job.files {
        let name = &item.path;
        let src = within(&base, &base.join(name))?;
        file(&src).with_context(|| format!("Missing or unsafe required file {name}"))?;
        ensure!(
            absolute(&src)? != absolute(path)?,
            "Cannot export job itself"
        );
        let hash = digest(&src)?;
        ensure!(
            item.sha256.as_ref().is_none_or(|h| *h == hash),
            "Changed file {name}"
        );
        let mut target = format!("data/{name}");
        let lower = target.to_ascii_lowercase();
        if !portable(&target)
            || lower.starts_with("data/_mapped/")
            || lower == "data/_mapped"
            || names.contains(&lower)
            || lower
                .match_indices('/')
                .any(|(i, _)| names.contains(&lower[..i]))
            || names
                .range(format!("{lower}/")..)
                .next()
                .is_some_and(|s: &String| s.starts_with(&format!("{lower}/")))
        {
            let ext = src
                .extension()
                .and_then(|v| v.to_str())
                .filter(|v| v.len() <= 12 && v.bytes().all(|c| c.is_ascii_alphanumeric()))
                .map(|e| format!(".{e}"))
                .unwrap_or_default();
            target = format!("data/_mapped/{:x}{ext}", Sha256::digest(name.as_bytes()));
            mapped.push(name);
        }
        ensure!(
            names.insert(target.to_ascii_lowercase()),
            "Collision after mapping"
        );
        let previous = prior_files.remove(item.previous.as_ref().unwrap_or(name).as_str());
        ensure!(
            item.previous.is_none() || previous.is_some(),
            "Unknown prior path"
        );
        let asset = previous.map_or_else(id, |(_, r)| r.get("asset").to_string());
        let fid = previous
            .filter(|(_, r)| r.get("sha256") == hash && r.get("role") == item.role)
            .map_or_else(id, |(k, _)| k.to_string());
        let size = src.metadata()?.len().to_string();
        entries.insert(
            name.clone(),
            Entry {
                item,
                src,
                path: target,
                hash,
                size,
                asset,
                fid,
                cid: id(),
            },
        );
    }
    let mut rows = Records::new();
    let (revision, published) = (id(), now());
    let mut p = Record::new(
        "project",
        &[
            ("name", "Media handover"),
            ("revision", &revision),
            ("published", &published),
            ("description", &job.purpose),
            ("license", "No rights granted by this list."),
            ("recovery", "Verify the enclosed data directory before use."),
        ],
    );
    if let Some((_, prev)) = project {
        p.add("parent", prev.get("revision"));
    }
    rows.insert(&pid, p);
    for (name, e) in &entries {
        let item = e.item;
        let asset = if matches!(item.role.as_str(), "proxy" | "preview") {
            &entries
                .get(item.derived_from.first().context("Missing proxy source")?)
                .context("Unknown proxy source")?
                .asset
        } else {
            &e.asset
        };
        if !matches!(item.role.as_str(), "proxy" | "preview") {
            rows.entry(asset)
                .or_insert_with(|| Record::new("asset", &[("name", name)]));
        }
        let mut f = Record::new(
            "file",
            &[
                ("asset", asset),
                ("name", name),
                ("path", &e.path),
                ("mime", "application/octet-stream"),
                ("size", &e.size),
                ("sha256", &e.hash),
                ("role", &item.role),
            ],
        );
        if &e.path[5..] != name {
            f.add("sourcePath", name);
        }
        for (key, edges) in [
            ("requires", &item.requires),
            ("derivedFrom", &item.derived_from),
        ] {
            for dep in edges {
                let target = entries
                    .get(dep)
                    .with_context(|| format!("Missing {dep} required by {name}"))?;
                f.add(key, &target.fid);
            }
        }
        if item.role == "edit" {
            f.add("coverage", "complete");
            f.add("discovery", "manual");
        }
        ensure!(rows.insert(&e.fid, f).is_none(), "Parent identity conflict");
        rows.insert(
            &e.cid,
            Record::new(
                "copy",
                &[("file", &e.fid), ("store", "package"), ("key", &e.path)],
            ),
        );
    }
    if let Some(old) = prior {
        for (key, row) in &mut rows {
            if let Some(prev) = old.get(key) {
                for (k, v) in prev.fields().filter(|(k, _)| k.starts_with("x-")) {
                    row.add(k, v);
                }
            }
        }
    }
    let text = oml_rust::wire::encode(&rows);
    ensure!(text.len() <= 16 << 20, "List exceeds cross-reader limit");
    let list = List::decode(text.as_bytes())?;
    ensure!(
        list.records() == &rows,
        "Record changed during serialization"
    );
    let mut report = list.plan(None)?;
    if !dry {
        materialize(
            entries
                .values()
                .map(|e| (e.src.as_path(), e.path.as_str(), e.hash.as_str())),
            out,
            Some(&text),
            false,
        )?;
    }
    report["mapped"] = json!(mapped);
    report["purpose"] = json!(job.purpose);
    report["editor"] = json!("untested");
    report["oml"] = json!(if dry {
        "Export checked"
    } else {
        "Package saved"
    });
    report["files"] = json!(entries.len());
    Ok(report)
}
fn verify_file(path: &Path, f: &Record) -> Result<bool> {
    file(path)?;
    if path.metadata()?.len().to_string() != f.get("size") || digest(path)? != f.get("sha256") {
        return Ok(false);
    }
    if !f.get("sha512").is_empty() {
        let mut hash = Sha512::new();
        std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
        return Ok(format!("{:x}", hash.finalize()) == f.get("sha512"));
    }
    Ok(true)
}
fn inspect(args: Input, verify: bool, restore: Option<(PathBuf, bool)>) -> Result<Value> {
    let raw = checked(&args.list)?;
    let list = List::decode(&raw)?;
    let db = list.records();
    let mut report = list.plan(args.select.as_deref())?;
    let ids: Vec<_> = report["selected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    let mut issues = vec![];
    let by_name: BTreeMap<_, _> = ids
        .iter()
        .map(|k| {
            let f = &db[k.as_str()];
            (original(f), f)
        })
        .collect();
    if let Some(brief) = args.brief {
        let expected = job(&brief, absolute(&brief)?.parent().unwrap())?;
        ensure!(by_name.len() == ids.len(), "Ambiguous names in selection");
        let expected_names: BTreeSet<_> = expected
            .files
            .iter()
            .map(|item| item.path.as_str())
            .collect();
        for name in by_name.keys() {
            if !expected_names.contains(name) {
                issues.push(format!("Unexpected {name}"));
            }
        }
        for item in &expected.files {
            let Some(f) = by_name.get(item.path.as_str()) else {
                issues.push(format!("Missing {}", item.path));
                continue;
            };
            if f.get("role") != item.role
                || item.sha256.as_ref().is_some_and(|s| s != f.get("sha256"))
            {
                issues.push(format!("Role or digest differs for {}", item.path));
            }
            for (key, edges) in [
                ("requires", &item.requires),
                ("derivedFrom", &item.derived_from),
            ] {
                for need in edges {
                    if !f.values(key).any(|k| original(&db[k]) == need) {
                        issues.push(format!("{} lacks {key} {need}", item.path));
                    }
                }
            }
        }
        report["purpose"] = json!(expected.purpose);
        report["checklist"] = json!(if issues.is_empty() {
            "matched"
        } else {
            "incomplete"
        });
    } else {
        report["checklist"] = json!("unchecked");
    }
    report["issues"] = json!(issues);
    report["files"] = json!(ids.len());
    report["editor"] = json!("untested");
    report["oml"] = json!("List inspected");
    report["paths"] = json!(ids
        .iter()
        .map(|k| db[k.as_str()].get("path"))
        .collect::<Vec<_>>());
    if !verify {
        return Ok(report);
    }
    let mut stores = BTreeMap::from([(
        "package".to_owned(),
        root(absolute(&args.list)?.parent().unwrap())?,
    )]);
    for arg in args.store {
        let (alias, path) = arg.split_once('=').context("Expected alias=directory")?;
        ensure!(
            !path.is_empty()
                && stores
                    .insert(alias.into(), root(Path::new(path))?)
                    .is_none(),
            "Invalid or duplicate store"
        );
    }
    let mut alternatives = BTreeMap::<u64, Vec<PathBuf>>::new();
    if let Some(folder) = args.relink {
        for path in walk(&root(&folder)?)? {
            alternatives
                .entry(path.metadata()?.len())
                .or_default()
                .push(path);
        }
    }
    let mut copies = BTreeMap::<&str, Vec<_>>::new();
    for (&cid, c) in db.iter().filter(|(_, r)| r.kind == "copy") {
        copies.entry(c.get("file")).or_default().push((cid, c));
    }
    let mut attempts = vec![];
    let mut changed = vec![];
    let mut absent = vec![];
    let mut unknown = vec![];
    let mut selected = vec![];
    let mut missing = vec![];
    for key in &ids {
        let f = &db[key.as_str()];
        let mut source = None;
        let mut mismatch = false;
        let mut missing_copy = false;
        for &(cid, c) in &copies[key.as_str()] {
            let outcome = if source.is_some() {
                "unattempted"
            } else if !c.get("version").is_empty() {
                "unsupported_version"
            } else if let Some(base) = stores.get(c.get("store")) {
                let path = within(base, &base.join(c.get("key")))?;
                match verify_file(&path, f) {
                    Ok(true) => {
                        source = Some(path);
                        "verified"
                    }
                    Ok(false) => "mismatch",
                    Err(_) if matches!(path.try_exists(), Ok(false)) => "missing",
                    Err(_) => "unreachable",
                }
            } else {
                "unmapped"
            };
            mismatch |= outcome == "mismatch";
            missing_copy |= outcome == "missing";
            attempts.push(json!({"copy":cid,"file":key,"outcome":outcome,"at":now()}));
        }
        if source.is_none() {
            if let Some(paths) = alternatives.get(&f.get("size").parse::<u64>()?) {
                for p in paths {
                    if verify_file(p, f)? {
                        source = Some(p.clone());
                        attempts.push(json!({"file":key,"outcome":"relinked","at":now()}));
                        break;
                    }
                }
            }
        }
        if let Some(p) = source {
            selected.push((p, f));
        } else {
            missing.push(f.get("path"));
            if mismatch {
                changed.push(f.get("path"));
            } else if missing_copy {
                absent.push(f.get("path"));
            } else {
                unknown.push(f.get("path"));
            }
        }
    }
    report["missing"] = json!(absent);
    report["changed"] = json!(changed);
    report["unavailable"] = json!(unknown);
    report["missingOrChanged"] = json!(missing);
    report["attempts"] = json!(attempts);
    report["verified"] = json!(selected.len());
    report["oml"] = json!("Byte check");
    report["readyForCopy"] = json!(
        missing.is_empty() && issues.is_empty() && report["declaredCoverageComplete"] == true
    );
    if let Some((dest, resume)) = restore {
        ensure!(
            report["readyForCopy"] == true,
            "Restore blocked. Check missing files, requirements and uncertain edits. {report}"
        );
        let out = destination(&dest)?;
        ensure!(
            !selected.iter().any(|(src, _)| src.starts_with(&out)),
            "Output contains source files"
        );
        materialize(
            selected
                .iter()
                .map(|(p, f)| (p.as_path(), f.get("path"), f.get("sha256"))),
            &out,
            None,
            resume,
        )?;
        report["oml"] = json!("Selection restored");
    }
    Ok(report)
}
pub fn run(args: Options) -> Result<Value> {
    match args.action {
        Action::Export {
            job,
            output,
            parent,
            dry_run,
        } => export(&job, &output, parent.as_deref(), dry_run),
        Action::Plan(input) => inspect(input, false, None),
        Action::Verify(input) => inspect(input, true, None),
        Action::Restore {
            input,
            output,
            resume,
        } => inspect(input, true, Some((output, resume))),
    }
}
