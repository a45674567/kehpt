//! Studio media commands use the same private SQLite records as browser review.
pub(crate) mod catalogue;
pub(crate) mod compat;
mod index;
mod people;
mod probe;
pub(crate) mod search;
mod tags;
mod timing;
mod tools;

use crate::vault::Vault;
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Media {
    /// Render verified previews, waveform and shot times.
    Index { rev: String },
    /// Rank shot colors against an operator-provided reference.
    Similar {
        rev: String,
        reference: PathBuf,
        #[arg(long, default_value_t = 0.0)]
        at: f64,
        #[arg(long,default_value_t=10,value_parser=clap::value_parser!(u32).range(1..=1000))]
        limit: u32,
    },
    /// Import operator metadata and timed transcript segments.
    Annotate {
        rev: String,
        file: String,
        json: PathBuf,
    },
    /// Inspect resolved values, conflicts and approvals.
    Metadata { rev: String, file: String },
    /// Preview, approve or clear fields on one file.
    ShareFields(catalogue::Share),
    /// Search local or explicitly shared fields.
    Search(search::SearchOptions),
    /// Review production tags from existing speech and captions.
    #[command(subcommand)]
    Tags(tags::Tags),
    /// Manage consent and manually marked appearances.
    #[command(subcommand)]
    People(people::People),
    /// Look up an original frame by proxy milliseconds.
    Locate {
        rev: String,
        file: String,
        ms: u64,
        #[arg(long)]
        png: Option<PathBuf>,
    },
}

pub fn run(v: &Vault, action: &Media) -> Result<Value> {
    match action {
        Media::Index { rev } => index::run(v, rev),
        Media::Similar {
            rev,
            reference,
            at,
            limit,
        } => index::similar(v, rev, reference, *at, *limit as usize),
        Media::Annotate { rev, file, json } => catalogue::annotate(v, rev, file, json),
        Media::Metadata { rev, file } => catalogue::metadata(v, rev, file),
        Media::ShareFields(options) => catalogue::share(v, options),
        Media::Search(options) => search::run(v, options),
        Media::People(cmd) => people::run(v, cmd),
        Media::Tags(cmd) => tags::run(v, cmd),
        Media::Locate { rev, file, ms, png } => timing::locate(v, rev, file, *ms, png.as_deref()),
    }
}

struct Asset {
    digest: String,
    info: Value,
}
impl Asset {
    fn read(db: &Connection, rev: &str, file: &str) -> Result<Self> {
        let (digest, text): (String, String) = db
            .query_row(
                "SELECT digest,info FROM assets WHERE rev=? AND fid=?",
                [rev, file],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .context("Unknown file")?;
        let info: Value = serde_json::from_str(&text)?;
        ensure!(info.is_object(), "Invalid asset info");
        Ok(Self { digest, info })
    }
    fn video(db: &Connection, rev: &str, file: &str) -> Result<Self> {
        let asset = Self::read(db, rev, file)?;
        ensure!(
            asset.info["render"].is_string() && asset.info["timeline"].is_object(),
            "Index the video first"
        );
        Ok(asset)
    }
}

fn text<'a>(row: &'a Value, key: &str) -> Result<&'a str> {
    row[key].as_str().with_context(|| format!("Missing {key}"))
}
