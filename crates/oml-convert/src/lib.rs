//! Offline converters. The OML reader stays independent of this optional crate.
#![cfg(any(target_os = "linux", target_os = "macos"))]

mod bagit;
mod files;
mod model;
mod report;
mod rocrate;

use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand, ValueEnum};
use oml_rust::{List, wire::Record};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    /// SHA-256 `BagIt` 1.0 with an exact Source.ml tag on export.
    Bagit,
    /// Flat RO-Crate 1.3 inventory. Drops editing and recovery relationships.
    Rocrate,
}
impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Bagit => "bagit",
            Self::Rocrate => "rocrate",
        }
    }
}

#[derive(Args)]
pub struct Options {
    format: Format,
    #[command(subcommand)]
    action: Action,
    /// Accept loss of grouping, roles, dependencies and history in RO-Crate.
    #[arg(long, global = true)]
    allow_loss: bool,
}

#[derive(Subcommand)]
enum Action {
    /// Estimate round-trip payload bytes without reading any media.
    Plan { list: PathBuf },
    /// Convert an embedded list to a new archive directory.
    Export { list: PathBuf, output: PathBuf },
    /// Convert an archive directory to a new package with Project.ml.
    Import { archive: PathBuf, output: PathBuf },
    /// Export and import in private scratch space, verify the result and report losses.
    RoundTrip {
        list: PathBuf,
        /// Maximum temporary payload bytes for the two copies, excluding metadata.
        #[arg(long)]
        budget: u128,
        /// Existing private scratch parent outside the source tree.
        #[arg(long)]
        work: Option<PathBuf>,
    },
}

fn project<'a>(list: &'a List) -> (&'a str, &'a Record<'a>) {
    list.records()
        .iter()
        .find_map(|(&id, r)| (r.kind == "project").then_some((id, r)))
        .expect("validated list contains one project")
}
fn files_in<'a>(list: &'a List) -> BTreeMap<&'a str, (&'a str, &'a Record<'a>)> {
    list.records()
        .iter()
        .filter(|(_, r)| r.kind == "file")
        .map(|(&id, r)| (r.get("path"), (id, r)))
        .collect()
}
fn missing(list: &List) -> usize {
    let local: BTreeSet<_> = list
        .records()
        .values()
        .filter(|r| r.kind == "copy" && r.get("store") == "package")
        .map(|r| r.get("file"))
        .collect();
    files_in(list)
        .values()
        .filter(|(id, _)| !local.contains(id))
        .count()
}
fn embedded(list: &List) -> Result<()> {
    ensure!(
        missing(list) == 0,
        "EXTERNAL: every representation must be embedded"
    );
    Ok(())
}
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn export(kind: Format, root: &Path, raw: &[u8], stage: &Path) -> Result<Value> {
    let list = List::decode(raw)?;
    embedded(&list)?;
    match kind {
        Format::Bagit => bagit::export(root, &list, raw, stage),
        Format::Rocrate => rocrate::export(root, &list, stage),
    }
}
fn import(kind: Format, root: &Path, stage: &Path) -> Result<Value> {
    match kind {
        Format::Bagit => bagit::import(root, stage),
        Format::Rocrate => rocrate::import(root, stage),
    }
}

impl Options {
    /// Run a single offline operation and return its JSON receipt.
    ///
    /// # Errors
    /// Fails on invalid input, insufficient authorization, unsafe paths,
    /// I/O failure or a verification mismatch. Never replaces a destination.
    pub fn run(&self) -> Result<Value> {
        let kind = self.format;
        ensure!(
            kind != Format::Rocrate
                || self.allow_loss
                || matches!(self.action, Action::Plan { .. }),
            "Use --allow-loss to accept inventory-only conversion. {}",
            rocrate::LOSSES.join(" ")
        );
        let (list, output) = match &self.action {
            Action::Import { archive, output } => {
                let root = std::path::absolute(archive)?;
                let mut result = files::publish(&root, output, |stage| import(kind, &root, stage))?;
                result["output"] = json!(output.to_string_lossy());
                return Ok(result);
            }
            Action::Export { list, output } => (list, Some(output)),
            Action::RoundTrip { list, .. } | Action::Plan { list } => (list, None),
        };
        let path = std::path::absolute(list)?;
        let root = path.parent().context("Missing input parent")?;
        let name = Path::new(path.file_name().context("Missing input name")?);
        let raw = files::read(root, name)?;
        if let Some(dest) = output {
            let mut result = files::publish(root, dest, |stage| export(kind, root, &raw, stage))?;
            result["output"] = json!(dest.to_string_lossy());
            return Ok(result);
        }
        let before = List::decode(&raw)?;
        let plan = report::Estimate::new(&before)?;
        let Action::RoundTrip { budget, work, .. } = &self.action else {
            return Ok(plan.receipt(kind, &before));
        };
        ensure!(
            *budget >= plan.temporary(),
            "BUDGET: allow two payload copies"
        );
        ensure!(plan.complete, "INCOMPLETE: unresolved dependencies");
        embedded(&before)?;
        let parent = files::external(root, &work.clone().unwrap_or_else(std::env::temp_dir))?;
        let scratch = tempfile::tempdir_in(parent)?;
        let archive = scratch.path().join("archive");
        let back = scratch.path().join("returned");
        files::publish(root, &archive, |stage| export(kind, root, &raw, stage))?;
        if kind == Format::Bagit {
            ensure!(
                files::read(&archive, Path::new("Source.ml"))? == raw,
                "Changed source tag"
            );
        }
        files::publish(&archive, &back, |stage| import(kind, &archive, stage))?;
        let returned = files::read(&back, Path::new("Project.ml"))?;
        let after = List::decode(&returned)?;
        embedded(&after)?;
        files::transfer(&back, None, &after)?;
        ensure!(
            files::read(root, name)? == raw,
            "Source list changed during conversion"
        );
        let result = report::compare(kind, &before, &after, &sha(&raw))?;
        scratch.close()?;
        Ok(result)
    }
}
