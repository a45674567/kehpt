//! Local, non-destructive linear processing. Only publish a complete new file.
mod balance;
pub(crate) use balance::sample as neutral;
mod grade;
pub(crate) mod recipe;
use crate::{enhance, panorama, photo, stack, storage, transfer::progress};
use anyhow::{ensure, Context, Result};
use image::{imageops, DynamicImage, Rgb32FImage};
use serde_json::{json, Value};
use std::{io::Write, path::PathBuf};

#[derive(clap::Args)]
pub struct Options {
    #[arg(value_parser=["develop","denoise","enhance","upscale","hdr","fusion","focus","panorama"])]
    mode: String,
    /// Skip alignment for fixed-tripod stacks only. Scene checks still apply.
    #[arg(long)]
    assume_aligned: bool,
    /// New TIFF file, or a new PNG for a preview.
    #[arg(long, short)]
    output: PathBuf,
    /// Signed exposure stops, one per HDR or fusion input (e.g. --ev=-2,0,2).
    #[arg(long, value_delimiter = ',', allow_negative_numbers = true)]
    ev: Vec<f32>,
    /// Exposure adjustment in stops, after merging.
    #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
    exposure: f32,
    /// Neighbour contrast, from 0 to 1.
    #[arg(long, default_value_t = 0.)]
    detail: f32,
    /// Set white balance from a grey point in the original, in percent (e.g. --neutral=35,60).
    #[arg(long, value_delimiter = ',')]
    neutral: Vec<f32>,
    /// AI blend from 0 (original or plain enlargement) to 1 (full model effect).
    #[arg(long)]
    strength: Option<f32>,
    /// Use the system compute adapter for colour, detail, exposure and highlight rolloff.
    #[arg(long)]
    gpu: bool,
    /// Export linear 32-bit floating-point TIFF with HDR headroom.
    #[arg(long)]
    float: bool,
    /// Render a display proof up to 1200 pixels on its long side.
    #[arg(long)]
    preview: bool,
    /// Detail centre in percent (e.g. --patch=35,60). Merges use full resolution before cropping.
    #[arg(long, value_delimiter = ',', requires = "preview")]
    patch: Vec<f32>,
    /// Width and height of the detail area in source pixels (64–512, default 192).
    #[arg(long, requires = "patch", value_parser = clap::value_parser!(u32).range(64..=512))]
    patch_size: Option<u32>,
    /// Override the verified enhancement model with a trusted local ONNX file.
    #[arg(long)]
    model: Option<PathBuf>,
    /// Require the ordered SHA-256 values from a reopened merge before export.
    #[arg(long, value_delimiter = ',', hide = true, conflicts_with = "preview")]
    expect_sources: Vec<String>,
    /// Originals in capture order.
    #[arg(required=true,num_args=1..=32)]
    inputs: Vec<PathBuf>,
}

fn stops(args: &Options) -> Result<Vec<f32>> {
    if !args.ev.is_empty() {
        ensure!(
            matches!(args.mode.as_str(), "hdr" | "fusion")
                && args.ev.len() == args.inputs.len()
                && args.ev.iter().all(|x| x.is_finite() && x.abs() <= 24.),
            "Enter one exposure per HDR or fusion frame"
        );
        return Ok(args.ev.clone());
    }
    if args.mode != "hdr" {
        return Ok(vec![]);
    }
    let mut ev = Vec::new();
    for path in &args.inputs {
        let e = photo::exif(path);
        let value = storage::number(&e["shutter"]) * storage::number(&e["iso"])
            / storage::number(&e["aperture"]).powi(2);
        ensure!(
            value.is_finite() && value > 0.,
            "Missing exposure metadata. Enter exposure stops in file order."
        );
        ev.push(value.log2() as f32);
    }
    let mut sorted = ev.clone();
    sorted.sort_by(f32::total_cmp);
    ev.iter_mut().for_each(|v| *v -= sorted[sorted.len() / 2]);
    Ok(ev)
}

fn encode(v: f32) -> u16 {
    let x = v.clamp(0., 1.);
    let srgb = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (65535. * srgb).round() as u16
}

pub(crate) fn save_tiff(
    file: &mut std::fs::File,
    image: Rgb32FImage,
    float: bool,
    compression: tiff::encoder::Compression,
    recipe: &Value,
) -> Result<()> {
    use tiff::{
        encoder::{
            colortype::{RGB32Float, RGB16},
            TiffEncoder,
        },
        tags::Tag,
    };
    let (w, h) = image.dimensions();
    let mut tiff = TiffEncoder::new(file)?.with_compression(compression);
    let description = serde_json::to_string(recipe)?;
    if float {
        let mut frame = tiff.new_image::<RGB32Float>(w, h)?;
        frame.encoder().write_tag(
            Tag::IccProfile,
            photo::linear_profile().encode()?.as_slice(),
        )?;
        frame
            .encoder()
            .write_tag(Tag::ImageDescription, description.as_str())?;
        frame.write_data(image.as_raw())?;
    } else {
        let mut frame = tiff.new_image::<RGB16>(w, h)?;
        frame.encoder().write_tag(
            Tag::IccProfile,
            moxcms::ColorProfile::new_srgb().encode()?.as_slice(),
        )?;
        frame
            .encoder()
            .write_tag(Tag::ImageDescription, description.as_str())?;
        // The tiff crate enables compression only inside write_data.
        // Keep the strip-sized buffer for uncompressed Studio exports.
        if compression != tiff::encoder::Compression::Uncompressed {
            let mut samples = Vec::new();
            samples
                .try_reserve_exact(image.as_raw().len())
                .context("Not enough memory to encode the working TIFF")?;
            samples.extend(image.into_raw().into_iter().map(encode));
            frame.write_data(&samples)?;
            return Ok(());
        }
        let mut samples = image.as_raw().iter().copied();
        while frame.next_strip_sample_count() > 0 {
            let count = frame.next_strip_sample_count() as usize;
            let strip: Vec<_> = samples.by_ref().take(count).map(encode).collect();
            frame.write_strip(&strip)?;
        }
        frame.finish()?;
    }
    Ok(())
}

/// Retain neighbouring source pixels for the detail kernel and neural context.
/// Remove the margin after grading, accounting for output scaling.
fn patch(im: &Rgb32FImage, x: f32, y: f32, size: u32) -> ([u32; 4], [u32; 4]) {
    let region = |n: u32, c: f32| {
        let span = n.min(size);
        let start = ((n as f32 * c / 100.).round() as u32)
            .saturating_sub(span / 2)
            .min(n - span);
        let padded = start.saturating_sub(32);
        (
            padded,
            (start + span + 32).min(n) - padded,
            start - padded,
            span,
        )
    };
    let (left, width, dx, w) = region(im.width(), x);
    let (top, height, dy, h) = region(im.height(), y);
    ([left, top, width, height], [dx, dy, w, h])
}
fn proof(im: Rgb32FImage) -> Rgb32FImage {
    if im.width().max(im.height()) <= 1200 {
        return im;
    }
    DynamicImage::ImageRgb32F(im)
        .resize(1200, 1200, imageops::FilterType::Triangle)
        .into_rgb32f()
}

pub(crate) fn check_cancel() -> Result<()> {
    if let Some(flag) = std::env::var_os("KEHPT_STUDIO_CANCEL") {
        ensure!(
            !PathBuf::from(flag).try_exists()?,
            "Studio render stopped. No image published."
        );
    }
    Ok(())
}

pub fn run(args: Options) -> Result<Value> {
    let mode = args.mode.as_str();
    let many = matches!(mode, "hdr" | "fusion" | "focus" | "panorama");
    ensure!(
        !args.assume_aligned || matches!(mode, "focus" | "fusion" | "hdr"),
        "Tripod override applies only to stacks"
    );
    let ai = matches!(mode, "enhance" | "denoise" | "upscale");
    ensure!(
        if many {
            args.inputs.len() >= 2
        } else {
            args.inputs.len() == 1
        },
        "Choose a single original for developing or enhancement, or at least two for a merge"
    );
    ensure!(
        args.model.is_none() || ai,
        "Models apply only to denoise, enhance or upscale"
    );
    ensure!(
        (-8.0..=8.0).contains(&args.exposure) && (0.0..=1.0).contains(&args.detail),
        "Check exposure and detail"
    );
    let strength = args.strength.unwrap_or(1.);
    ensure!(
        args.strength.is_none() || (ai && (0.0..=1.0).contains(&strength)),
        "Choose a strength from 0 to 1 for denoise, enhance or upscale"
    );
    ensure!(
        args.neutral.is_empty()
            || (!many
                && args.neutral.len() == 2
                && args.neutral.iter().all(|n| (0.0..=100.0).contains(n))),
        "Choose a grey point with two percentages on a single photo"
    );
    ensure!(
        args.patch.is_empty()
            || (args.patch.len() == 2 && args.patch.iter().all(|n| (0.0..=100.0).contains(n))),
        "Use two percentages for the detail preview"
    );
    ensure!(
        !args.preview || !ai || !args.patch.is_empty(),
        "Preview AI detail with --patch=50,50"
    );
    let ext = photo::ext(&args.output);
    ensure!(
        if args.preview {
            ext == "png"
        } else {
            matches!(ext.as_str(), "tif" | "tiff")
        },
        "Choose .tif or .tiff for export, .png for previews"
    );
    ensure!(
        !args.output.try_exists()? && !args.output.is_symlink(),
        "Choose a new output file. Existing files are protected."
    );
    let output = storage::destination(&args.output)?;
    let parent = output.parent().context("Choose an output directory")?;
    ensure!(parent.is_dir(), "Choose an existing output directory");
    let ev = stops(&args)?;
    let mut inner = None;
    let mut window = None;
    let mut balance = [1.; 3];
    let mut images = vec![];
    ensure!(
        args.expect_sources.is_empty() || (many && args.expect_sources.len() == args.inputs.len()),
        "Choose all original frames from the merge"
    );
    let mut remaining = 240_000_000;
    let mut sources = Vec::<String>::new();
    for (i, path) in args.inputs.iter().enumerate() {
        check_cancel()?;
        progress("Reading originals", i, args.inputs.len(), 0);
        let before = storage::stamp(path)?;
        let mut im = photo::linear(path, remaining)
            .with_context(|| format!("Reading {}", path.display()))?;
        remaining -= u64::from(im.width()) * u64::from(im.height());
        ensure!(
            im.as_raw()
                .iter()
                .all(|v| v.is_finite() && *v >= 0.0 && *v <= 65535.),
            "Invalid linear RGB values"
        );
        if let [x, y] = args.neutral[..] {
            balance = balance::sample(&im, x, y)?;
        }
        if !args.preview {
            let hash = storage::digest(path)?;
            if let Some(expected) = args.expect_sources.get(i) {
                ensure!(
                    *expected == hash,
                    "Frame {} has changed since matching. Select the originals again.",
                    i + 1
                );
            }
            sources.push(hash);
            ensure!(
                before == storage::stamp(path)?,
                "Original changed during processing"
            );
        } else if args.patch.is_empty() {
            im = proof(im);
        } else if !many {
            // Merges need the full frame for registration. Crop those below.
            let (padded, region) = patch(
                &im,
                args.patch[0],
                args.patch[1],
                args.patch_size.unwrap_or(192),
            );
            inner = Some(region);
            if ai {
                window = Some(padded);
            } else {
                let [left, top, width, height] = padded;
                im = imageops::crop_imm(&im, left, top, width, height).to_image();
            }
        }
        images.push(im);
    }
    check_cancel()?;
    progress("Processing frames", 0, 1, 0);
    let mut checks = vec![];
    let mut image = match mode {
        "panorama" => panorama::stitch(&images, &mut checks)?,
        "hdr" | "fusion" | "focus" => {
            stack::merge(&images, mode, &ev, args.assume_aligned, &mut checks)?
        }
        "develop" => images.pop().context("Choose an image")?,
        _ if window.is_some() => {
            enhance::restore(&images[0], mode, args.model.as_deref(), strength, window)?
        }
        _ => enhance::run_with_strength(&images[0], mode, args.model.as_deref(), strength)?,
    };
    drop(images);
    if many {
        crate::registration_check::project(
            &mut checks,
            image.dimensions(),
            args.preview && args.patch.is_empty(),
        );
        if let [x, y] = args.patch[..] {
            let ([left, top, width, height], region) =
                patch(&image, x, y, args.patch_size.unwrap_or(192));
            image = imageops::crop_imm(&image, left, top, width, height).to_image();
            inner = Some(region);
        }
    }
    let grade = grade::Grade {
        gain: balance.map(|g| g * args.exposure.exp2()),
        detail: args.detail,
        filmic: mode == "hdr" && (!args.float || args.preview),
    };
    let backend = if args.gpu {
        grade.gpu(&mut image)?
    } else {
        grade.cpu(&mut image)?;
        "CPU".into()
    };
    ensure!(
        image.as_raw().iter().all(|v| v.is_finite()),
        "Invalid processing result"
    );
    if let Some(region) = inner {
        let scale = if mode == "upscale" { 2 } else { 1 };
        let [x, y, w, h] = region.map(|n| n * scale);
        image = imageops::crop_imm(&image, x, y, w, h).to_image();
    } else if args.preview {
        image = proof(image);
    }
    let (w, h) = image.dimensions();
    let mut recipe = json!({"engine":"Kehpt Studio","version":env!("CARGO_PKG_VERSION"),"mode":mode,"width":w,"height":h,
        "source_sha256":sources,"exposure":args.exposure,"detail":args.detail,"ev":ev,"float":args.float && !args.preview,"filmic":grade.filmic});
    if many {
        recipe["registration"] = json!(checks);
        recipe["gpu"] = json!(args.gpu);
        recipe["assume_aligned"] = json!(args.assume_aligned);
    }
    if !args.neutral.is_empty() {
        recipe["neutral"] = json!(args.neutral);
        recipe["white_balance_rgb"] = json!(balance);
    }
    if ai {
        recipe["strength"] = json!(strength);
    }
    if ai && strength > 0. {
        let hash = if let Some(path) = args.model.as_deref() {
            storage::digest(path)?
        } else {
            crate::models::checksum(if mode == "denoise" {
                crate::models::DENOISE
            } else {
                crate::models::UPSCALE
            })
            .to_owned()
        };
        recipe["model_sha256"] = json!(hash);
    }
    check_cancel()?;
    progress("Writing image", 0, 1, 0);
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    if args.preview {
        let raw = image
            .as_raw()
            .iter()
            .map(|v| ((u32::from(encode(*v)) + 128) / 257) as u8)
            .collect();
        let png = image::RgbImage::from_raw(w, h, raw).context("Invalid preview dimensions")?;
        png.write_to(temp.as_file_mut(), image::ImageFormat::Png)?;
    } else {
        save_tiff(
            temp.as_file_mut(),
            image,
            args.float,
            tiff::encoder::Compression::Uncompressed,
            &recipe,
        )?;
    }
    temp.flush()?;
    temp.as_file().sync_all()?;
    check_cancel()?;
    storage::publish_new(temp.into_temp_path(), &output)?;
    progress("Finished", 1, 1, 0);
    recipe["output"] = json!(output.to_string_lossy());
    recipe["processor"] = json!(backend);
    Ok(recipe)
}
