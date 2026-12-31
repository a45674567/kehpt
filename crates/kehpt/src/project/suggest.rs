//! Rank originals without creating a catalog or writing decisions. A physical
//! exposure is scored once even when it has multiple Lightroom virtual copies.
use super::*;
use crate::cull;
use std::collections::HashMap;

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    #[arg(long,default_value="general",value_parser=cull::GENRES)]
    genre: String,
    /// Approximate percentage of original exposures, including existing picks.
    #[arg(long,default_value_t=25,value_parser=clap::value_parser!(u8).range(1..=100))]
    target: u8,
}

pub(super) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let data = open(&dir)?;
    let mut prior = HashMap::new();
    for row in data["photos"].as_array().context("Missing version list")? {
        let path = original(&dir, row)?;
        let entry = prior.entry(path).or_insert_with(|| cull::Prior {
            stamp: row["stamp"].clone(),
            source: row["source"].clone(),
            keep: None,
        });
        // An explicit pick or rated copy protects its exposure. A rejection
        // can never be promoted automatically, even by bracket protection.
        if int(&row["flag"]) > 0 || (int(&row["star"]) > 0 && int(&row["flag"]) >= 0) {
            entry.keep = Some(true);
        } else if int(&row["flag"]) < 0 || row["legacy"] == true {
            entry.keep.get_or_insert(false);
        }
    }
    let config = cull::Options {
        genre: opt.genre,
        target: Some(f64::from(opt.target)),
        phash_threshold: 12,
        timestamp_window: 3.,
        maybe_margin: 0.05,
        protect_variations: true,
        protect_brackets: true,
        workers: 2,
        score_workers: 2,
        no_export: true,
        no_taste: true,
        ..Default::default()
    };
    cull::suggest(&dir, &config, &prior)
}
