//! Local timeline discovery and independent direct-reference audit.
pub(crate) mod audit;
mod discover;
mod json;
mod mlt;
mod otio;
pub(super) use audit::Audit;
pub(super) use discover::Discover;

use crate::files;
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

const MAX_TARGETS: usize = 4000;
#[derive(Default, Serialize)]
struct Evidence {
    refs: Vec<String>,
    issues: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    alternatives: Vec<String>,
}
#[derive(Args)]
pub struct Scan {
    /// OTIO or MLT file, or a Blender file with a trusted report.
    #[command(flatten)]
    input: Input,
}
#[derive(Args)]
struct Input {
    edit: PathBuf,
    /// Local trusted Blender 4.3 VSE scan bound to this edit by SHA-256.
    #[arg(long)]
    blender_report: Option<PathBuf>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Blender {
    refs: Vec<String>,
    issues: Vec<String>,
    sha256: String,
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}
fn mime(name: &str) -> Option<&'static str> {
    match extension(name).as_str() {
        "mp4" => Some("video/mp4"),
        "mov" => Some("video/quicktime"),
        "wav" => Some("audio/wav"),
        "mp3" => Some("audio/mpeg"),
        "flac" => Some("audio/flac"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        _ => None,
    }
}
fn sidecar(name: &str) -> String {
    Path::new(name)
        .with_extension("XML")
        .to_string_lossy()
        .into_owned()
}
fn read_input(path: &Path) -> Result<Vec<u8>> {
    let path = std::path::absolute(path)?;
    files::read(
        path.parent().context("Missing parent")?,
        Path::new(path.file_name().context("Missing filename")?),
    )
}
fn missing(err: &anyhow::Error) -> bool {
    err.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT)
}
struct Edit {
    name: String,
    mime: &'static str,
    raw: Vec<u8>,
    evidence: Evidence,
    method: String,
}
impl Input {
    fn load(&self) -> Result<Edit> {
        let name = self
            .edit
            .file_name()
            .and_then(|s| s.to_str())
            .context("Invalid edit filename")?
            .to_owned();
        let raw = read_input(&self.edit)?;
        let ext = extension(&name);
        ensure!(
            self.blender_report.is_none() || ext == "blend",
            "Blender report only accepted for .blend"
        );
        let (evidence, method, mime) = match ext.as_str() {
            "otio" => (
                otio::scan(&raw, false)?,
                "OTIO JSON external references",
                "application/json",
            ),
            "mlt" => (
                mlt::scan(&raw)?,
                "MLT XML avformat producers",
                "application/xml",
            ),
            "blend" => {
                let path = self
                    .blender_report
                    .as_ref()
                    .context("Supply a trusted Blender scan")?;
                let report: Blender = serde_json::from_value(json::parse(&read_input(path)?)?)
                    .map_err(|_| anyhow::anyhow!("Invalid Blender report"))?;
                ensure!(
                    report.sha256 == crate::sha(&raw),
                    "REPORT: Blender report for another edit"
                );
                let issues = (1..=report.issues.len())
                    .map(|i| format!("Blender scanner reported gap {i}"))
                    .collect();
                (
                    Evidence {
                        refs: report.refs,
                        issues,
                        alternatives: Vec::new(),
                    },
                    "Blender 4.3 VSE movie and sound strips",
                    "application/x-blender",
                )
            }
            _ => anyhow::bail!("Expected .otio, .mlt or .blend"),
        };
        Ok(Edit {
            name,
            raw,
            evidence,
            mime,
            method: method.into(),
        })
    }
}
impl Scan {
    pub fn run(&self) -> Result<Value> {
        Ok(serde_json::to_value(self.input.load()?.evidence)?)
    }
}
