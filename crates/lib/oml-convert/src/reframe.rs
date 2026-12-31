//! Reframe a sealed snapshot without serializing its records or accessing media.
use crate::{files, project, sha};
use anyhow::{Context, Result, ensure};
use oml_rust::List;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::{
    io::{Read, Seek, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Options {
    /// Sealed 0.3, 0.4 or 0.5 manifest.
    source: PathBuf,
    /// New filename. Keep lists with package copies beside their source.
    output: PathBuf,
    #[arg(long, default_value="0.5", value_parser=["0.3","0.4","0.5"])]
    version: String,
}
impl Options {
    pub fn run(&self) -> Result<Value> {
        let input = std::path::absolute(&self.source)?;
        let output = std::path::absolute(&self.output)?;
        let root = input.parent().context("Missing source directory")?;
        let parent = output.parent().context("Missing output directory")?;
        let dest = parent.symlink_metadata()?;
        ensure!(dest.is_dir(), "Use a real output directory");
        let raw = files::read(
            root,
            Path::new(input.file_name().context("Missing list name")?),
        )?;
        let list = List::decode(&raw)?;
        let copies = list
            .records()
            .values()
            .filter(|r| r.get("store") == "package")
            .count();
        if copies != 0 {
            let base = root.symlink_metadata()?;
            ensure!(
                base.dev() == dest.dev() && base.ino() == dest.ino(),
                "PACKAGE: keep a manifest with package copies beside the source"
            );
        }
        let (header, records) = std::str::from_utf8(&raw[..raw.len() - 70])?
            .split_once('\n')
            .context("Missing header")?;
        let previous = header
            .strip_prefix("Open Media List ")
            .context("Invalid header")?;
        let mut text = format!("Open Media List {}\n{records}", self.version);
        let seal = sha(text.as_bytes());
        writeln!(text, "seal\t{seal}")?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(text.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.rewind()?;
        let mut saved = Vec::new();
        Read::by_ref(&mut temp)
            .take(files::LIMIT + 1)
            .read_to_end(&mut saved)?;
        ensure!(
            saved == text.as_bytes() && List::decode(&saved)?.records() == list.records(),
            "Staged list changed"
        );
        temp.persist_noclobber(output).map_err(|e| e.error)?;
        let (key, p) = project(&list);
        Ok(json!({
            "sourceVersion":previous, "targetVersion":self.version, "projectId":key,
            "revision":p.get("revision"), "records":list.records().len(), "packageCopies":copies,
            "recordBytesUnchanged":true, "media":"unchecked"
        }))
    }
}
