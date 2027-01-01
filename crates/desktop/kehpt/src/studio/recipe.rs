//! Read only the embedded settings. Paths, model files and output names
//! always come from the caller, never from image metadata.
use crate::{photo, storage};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};
use tiff::{decoder::Decoder, tags::Tag};

#[derive(clap::Args)]
pub struct Options {
    /// Existing HDR, exposure fusion, focus stack or panorama TIFF.
    tiff: PathBuf,
    /// Optional original photos, in any order. Select the exact set.
    #[arg(num_args=0..=32)]
    originals: Vec<PathBuf>,
    /// Render another TIFF using the matched originals and saved settings.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Opt in to GPU finishing for the new export.
    #[arg(long, requires = "output")]
    gpu: bool,
}

#[derive(Deserialize, Serialize)]
struct Recipe {
    engine: String,
    version: String,
    mode: String,
    width: u32,
    height: u32,
    source_sha256: Vec<String>,
    exposure: f32,
    detail: f32,
    ev: Vec<f32>,
    float: bool,
    filmic: bool,
    #[serde(default)]
    gpu: bool,
    #[serde(default)]
    assume_aligned: bool,
    #[serde(default)]
    registration: Vec<Value>,
}

impl Recipe {
    fn read(path: &Path) -> Result<Self> {
        ensure!(
            path.is_file() && matches!(photo::ext(path).as_str(), "tif" | "tiff"),
            "Choose a saved Studio TIFF"
        );
        let mut decoder = Decoder::new(BufReader::new(File::open(path)?))?;
        let description = decoder
            .get_tag_ascii_string(Tag::ImageDescription)
            .context("This TIFF has no Studio recipe")?;
        ensure!(
            description.len() <= 64 * 1024,
            "The Studio recipe is too large"
        );
        let recipe: Self = serde_json::from_str(&description)
            .context("This TIFF has no readable Studio recipe")?;
        let n = recipe.source_sha256.len();
        let mode = recipe.mode.as_str();
        ensure!(
            recipe.engine == "Kehpt Studio"
                && matches!(mode, "fusion" | "hdr" | "focus" | "panorama")
                && (2..=32).contains(&n),
            "Choose an HDR, fusion, focus stack or panorama TIFF saved in Kehpt Studio"
        );
        ensure!(
            decoder.dimensions()? == (recipe.width, recipe.height)
                && decoder.colortype()? == tiff::ColorType::RGB(if recipe.float { 32 } else { 16 })
                && recipe.filmic == (mode == "hdr" && !recipe.float),
            "The TIFF does not match the saved merge settings"
        );
        ensure!(
            recipe.source_sha256.iter().all(|h| h.len() == 64
                && h.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())),
            "Missing or invalid source checksums"
        );
        ensure!(
            (-8.0..=8.0).contains(&recipe.exposure)
                && (0.0..=1.0).contains(&recipe.detail)
                && (!recipe.assume_aligned || mode != "panorama")
                && recipe.ev.iter().all(|e| e.abs() <= 24.)
                && match mode {
                    "hdr" => recipe.ev.len() == n && recipe.ev.iter().any(|e| *e != recipe.ev[0]),
                    "fusion" => recipe.ev.is_empty() || recipe.ev.len() == n,
                    _ => recipe.ev.is_empty(),
                },
            "Invalid saved merge adjustments"
        );
        ensure!(
            recipe.registration.is_empty()
                || (recipe.registration.len() == n - 1
                    && recipe.registration.iter().all(|row| row["frame"]
                        .as_u64()
                        .is_some_and(|v| (1..=n as u64).contains(&v)))),
            "Invalid alignment report"
        );
        Ok(recipe)
    }

    // Return one-based indices, not file paths. Consume each candidate once,
    // including when two input files have identical content.
    fn match_order(&self, files: &[PathBuf]) -> Result<Vec<usize>> {
        let count = self.source_sha256.len();
        ensure!(
            files.len() == count,
            "Select all {count} original photos for this merge"
        );
        let mut candidates = Vec::with_capacity(count);
        for (i, path) in files.iter().enumerate() {
            super::check_cancel()?;
            ensure!(
                path.is_file() && photo::photo(path),
                "Choose only original photos"
            );
            let stamp = storage::stamp(path)?;
            let hash = storage::digest(path)?;
            ensure!(
                storage::stamp(path)? == stamp,
                "An original changed during matching"
            );
            candidates.push((hash, i + 1));
        }
        self.source_sha256
            .iter()
            .enumerate()
            .map(|(i, hash)| {
                let j = candidates
                    .iter()
                    .position(|(h, _)| h == hash)
                    .with_context(|| {
                        format!(
                            "No match for frame {}. Choose the original unchanged files.",
                            i + 1
                        )
                    })?;
                Ok(candidates.swap_remove(j).1)
            })
            .collect()
    }
}

pub fn run(args: Options) -> Result<Value> {
    let recipe = Recipe::read(&args.tiff)?;
    if args.originals.is_empty() {
        ensure!(
            args.output.is_none(),
            "Select the originals to render another copy"
        );
        return Ok(serde_json::to_value(recipe)?);
    }
    let order = recipe.match_order(&args.originals)?;
    let Some(output) = args.output else {
        let mut report = serde_json::to_value(recipe)?;
        report["input_order"] = json!(order);
        return Ok(report);
    };
    super::run(super::Options {
        mode: recipe.mode,
        assume_aligned: recipe.assume_aligned,
        output,
        ev: recipe.ev,
        exposure: recipe.exposure,
        detail: recipe.detail,
        float: recipe.float,
        gpu: args.gpu,
        expect_sources: recipe.source_sha256,
        inputs: order
            .iter()
            .map(|i| args.originals[*i - 1].clone())
            .collect(),
        preview: false,
        patch: vec![],
        patch_size: None,
        neutral: vec![],
        model: None,
        strength: None,
    })
}
