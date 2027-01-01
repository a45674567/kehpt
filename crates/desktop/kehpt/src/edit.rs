mod detail;
mod endpoints;
mod grading;
mod panels;
mod recipe;
pub mod scopes;
pub mod snapshots;
use crate::{
    faces,
    photo::*,
    retouch::{backdrop, gradient},
    storage::*,
};
use anyhow::{ensure, Context, Result};
use image::{imageops, RgbImage};
use kehpt_render::lightcraft::Finish;
use rayon::prelude::*;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
pub const CONTROLS: [(&str, &str, i32, i32); 12] = [
    ("shadows", "Shadows", -100, 0),
    ("darks", "Darks", -100, 0),
    ("lights", "Lights", -100, 0),
    ("highlights", "Highlights", -100, 0),
    ("vignette", "Vignette amount", -100, 0),
    ("midpoint", "Midpoint", 0, 50),
    ("feather", "Feather", 0, 50),
    ("roundness", "Roundness", -100, 0),
    ("protect", "Protect highlights", 0, 0),
    ("grain", "Grain amount", 0, 0),
    ("grain_size", "Size", 0, 25),
    ("roughness", "Roughness", 0, 50),
];
pub const BANDS: [&str; 8] = [
    "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
];
pub const MIX: [&str; 3] = ["Hue", "Saturation", "Luminance"];
pub fn colour_key(component: &str, band: &str) -> String {
    format!("{component}_{band}").to_ascii_lowercase()
}

pub const SPLITS: [&str; 3] = ["shadow_split", "midtone_split", "highlight_split"];

fn optional_keys() -> impl Iterator<Item = String> {
    [
        "blacks",
        "whites",
        "vibrance",
        "texture",
        "clarity",
        "dehaze",
        "curve_shadows",
        "curve_highlights",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain(kehpt_render::calibration::CONTROLS.map(|(key, _, _)| key.to_owned()))
    .chain(BANDS.map(|band| colour_key("bw", band)))
    .chain(
        BANDS
            .into_iter()
            .flat_map(|band| MIX.map(|component| colour_key(component, band))),
    )
}

// Preserve proof hashes issued before Presence and the B&W mix.
// The stored edit keeps its mix when switching to colour.
pub(crate) fn omit_inactive(settings: &mut Value) {
    panels::effective(settings);
    endpoints::omit_neutral(settings);
    let mono = settings["look"] == "mono";
    if let Some(values) = settings.as_object_mut() {
        grading::proof(values);
        // At minimum saturation the primary contributes no chroma. Its
        // hue remains editable but cannot change what the client saw.
        for pair in kehpt_render::calibration::CONTROLS[1..].as_chunks::<2>().0 {
            if values.get(pair[1].0).and_then(Value::as_f64) == Some(-100.) {
                values.remove(pair[0].0);
            }
        }
        detail::omit(values, true);
        for key in ["texture", "clarity", "dehaze"]
            .into_iter()
            .chain(kehpt_render::calibration::CONTROLS.map(|(key, _, _)| key))
        {
            if values.get(key).and_then(Value::as_f64) == Some(0.) {
                values.remove(key);
            }
        }
        for key in BANDS.map(|band| colour_key("bw", band)) {
            if !mono || values.get(&key).and_then(Value::as_f64) == Some(0.) {
                values.remove(&key);
            }
        }
    }
}

// Keep neutral edits readable by versions that predate the colour mixer and endpoints.
pub fn stored(mut settings: Value) -> Value {
    if let Some(object) = settings.as_object_mut() {
        for panel in kehpt_render::panels::ALL {
            if object.get(panel.key) == Some(&Value::Bool(true)) {
                object.remove(panel.key);
            }
        }
        grading::omit_defaults(object);
        detail::omit(object, false);
        for (key, default) in SPLITS
            .into_iter()
            .zip(kehpt_render::lightcraft::DEFAULT_SPLITS)
        {
            if object.get(key).and_then(Value::as_f64) == Some(f64::from(default)) {
                object.remove(key);
            }
        }
        for key in optional_keys() {
            if object.get(&key).and_then(Value::as_f64) == Some(0.) {
                object.remove(&key);
            }
        }
    }
    settings
}

pub fn defaults() -> Value {
    let mut v =
        json!({"look":"neutral","exposure":0.0,"contrast":1.0,"saturation":1.0,"soften":0.0});
    for (k, _, _, n) in CONTROLS {
        v[k] = json!(n)
    }
    for panel in kehpt_render::panels::ALL {
        v[panel.key] = Value::Bool(true);
    }
    detail::defaults(&mut v);
    for control in kehpt_render::grading::controls() {
        v[control.key] = json!(control.default);
    }
    for key in optional_keys() {
        v[key] = json!(0)
    }
    for (key, default) in SPLITS
        .into_iter()
        .zip(kehpt_render::lightcraft::DEFAULT_SPLITS)
    {
        v[key] = json!(default);
    }
    v
}
pub fn validate(settings: &Value) -> Result<Value> {
    let mut v = settings.clone();
    ensure!(
        matches!(text(&v["look"]), "neutral" | "warm" | "mono"),
        "Unknown look"
    );
    for (key, min, max) in [
        ("exposure", -4., 4.),
        ("contrast", 0., 2.),
        ("saturation", 0., 2.),
        ("soften", 0., 1.),
    ] {
        ensure!(
            v[key].as_f64().is_some_and(|x| (min..=max).contains(&x)),
            "Invalid {key}"
        );
    }
    let curves = v
        .as_object_mut()
        .context("Invalid adjustments")?
        .remove("point_curves");
    let mut optional = serde_json::Map::new();
    panels::validate(&mut v, &mut optional)?;
    grading::validate(&mut v, &mut optional)?;
    detail::validate(&mut v, &mut optional)?;
    for key in optional_keys() {
        let value = v.as_object_mut().unwrap().remove(&key).unwrap_or(json!(0));
        ensure!(
            value
                .as_f64()
                .is_some_and(|n| (-100.0..=100.0).contains(&n) && n.fract() == 0.),
            "Invalid {key}"
        );
        optional.insert(key, value);
    }
    let mut splits = kehpt_render::lightcraft::DEFAULT_SPLITS;
    for (key, split) in SPLITS.into_iter().zip(&mut splits) {
        if let Some(value) = v.as_object_mut().unwrap().remove(key) {
            let n = value.as_f64().with_context(|| format!("Invalid {key}"))?;
            ensure!(
                n.fract() == 0. && (1.0..=99.0).contains(&n),
                "Invalid {key}"
            );
            *split = n as u8;
        }
        optional.insert(key.into(), json!(*split));
    }
    ensure!(
        kehpt_render::lightcraft::valid_splits(splits),
        "Curve boundaries must increase from shadows to highlights"
    );
    let legacy = v.as_object().unwrap().len() == 5;
    for (k, _, min, default) in CONTROLS {
        if legacy {
            v[k] = json!(default)
        }
        ensure!(
            v[k].as_f64()
                .is_some_and(|n| (min as f64..=100.).contains(&n)),
            "Invalid {k}"
        );
    }
    ensure!(v.as_object().unwrap().len() == 17, "Unexpected adjustment");
    v.as_object_mut().unwrap().extend(optional);
    if let Some(points) = curves {
        crate::curves::tables(&points)?;
        v["point_curves"] = points;
    }
    Ok(v)
}
fn gray(p: [u8; 3]) -> u8 {
    ((p[0] as u32 * 19595 + p[1] as u32 * 38470 + p[2] as u32 * 7471 + 32768) >> 16) as u8
}
fn blend(a: u8, b: u8, k: f64) -> u8 {
    (a as f32 + k as f32 * (b as f32 - a as f32)).clamp(0., 255.) as u8
}
fn soften_faces(im: &mut RgbImage, strength: f64) -> usize {
    let small = im.width().max(im.height()).min(768);
    let ratio = small as f64 / im.width().max(im.height()) as f64;
    let proxy = imageops::resize(
        im,
        ((im.width() as f64 * ratio) as u32).max(1),
        ((im.height() as f64 * ratio) as u32).max(1),
        imageops::FilterType::Triangle,
    );
    let (boxes, _, _) = faces::detect(&proxy);
    for &(x, y, w, h) in &boxes {
        let [x, y, w, h] = [x, y, w, h].map(|v| (v as f64 / ratio) as u32);
        let w = w.min(im.width().saturating_sub(x));
        let h = h.min(im.height().saturating_sub(y));
        if w == 0 || h == 0 {
            continue;
        }
        let patch = imageops::crop_imm(im, x, y, w, h).to_image();
        let blur = imageops::blur(&patch, 2.);
        for (u, v, p) in patch.enumerate_pixels() {
            let radius = ((u as f64 / w as f64 - 0.5) / 0.41).powi(2)
                + ((v as f64 / h as f64 - 0.5) / 0.46).powi(2);
            let b = blur.get_pixel(u, v);
            let edge = (gray(p.0).abs_diff(gray(b.0)) as f64 / 32.).powi(2);
            let amount = strength * ((1. - radius) * 6.).clamp(0., 1.) * (-edge).exp();
            im.put_pixel(
                x + u,
                y + v,
                image::Rgb(std::array::from_fn(|i| blend(p[i], b[i], amount))),
            );
        }
    }
    boxes.len()
}
pub(crate) fn linear(x: u8) -> f64 {
    let x = f64::from(x) / 255.;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) fn srgb(l: f64) -> u8 {
    let s = if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1. / 2.4) - 0.055
    };
    (s * 255.).round_ties_even() as u8
}

/// Meter the unedited source, independent of the preview or delivery size.
/// Move median brightness toward middle grey, limiting lifts at the 99th
/// percentile of the brightest RGB channel. Ignore isolated specular peaks.
pub fn auto_exposure(im: &RgbImage) -> f64 {
    let mut midtones = [0u32; 256];
    let mut peaks = [0u32; 256];
    let mut count = 0;
    let dx = im.width().div_ceil(256).max(1);
    let dy = im.height().div_ceil(256).max(1);
    for y in (dy / 2..im.height()).step_by(dy as usize) {
        for x in (dx / 2..im.width()).step_by(dx as usize) {
            let rgb = im[(x, y)].0;
            midtones[gray(rgb) as usize] += 1;
            peaks[*rgb.iter().max().unwrap() as usize] += 1;
            count += 1u32;
        }
    }
    let percentile = |bins: [u32; 256], percent: u32| {
        let mut total = 0;
        bins.iter()
            .position(|n| {
                total += n;
                total * 100 >= count * percent
            })
            .unwrap_or_default() as u8
    };
    let mid = percentile(midtones, 50);
    if mid == 0 {
        return 0.;
    }
    let ev = (0.18 / linear(mid)).log2();
    let headroom = (0.98 / linear(percentile(peaks, 99))).log2().max(0.);
    (ev.min(headroom).clamp(-2., 2.) * 20.).round() / 20.
}

#[test]
fn exposure_meter_bounds_and_highlights() {
    let measure = |v| auto_exposure(&RgbImage::from_pixel(12, 12, image::Rgb([v; 3])));
    assert_eq!(measure(0), 0.);
    assert_eq!(measure(4), 2.);
    assert_eq!(measure(118), 0.);
    assert_eq!(measure(255), -2.);
    let mut im = RgbImage::from_pixel(100, 2, image::Rgb([75; 3]));
    im[(0, 0)] = image::Rgb([255; 3]);
    assert!(auto_exposure(&im) > 1.);
    for x in 1..4 {
        im[(x, 0)] = image::Rgb([255, 0, 0]);
    }
    assert_eq!(auto_exposure(&im), 0.);
}

pub fn render(
    im: &mut RgbImage,
    v: &Value,
    style: Option<&[Vec<u8>]>,
) -> Result<(usize, [u8; 256])> {
    let mut v = validate(v)?;
    panels::effective(&mut v);
    let k = 2f64.powf(number(&v["exposure"]));
    let look = text(&v["look"]);
    let points = v
        .get("point_curves")
        .map(crate::curves::tables)
        .transpose()?;
    let calibration = kehpt_render::calibration::Calibration::new(
        kehpt_render::calibration::CONTROLS.map(|(key, _, _)| number(&v[key]) as i32),
    );
    let linear_table: [f64; 256] = std::array::from_fn(|j| linear(j as u8));
    let mut lut = [[0u8; 256]; 3];
    for (i, table) in lut.iter_mut().enumerate() {
        for (j, entry) in table.iter_mut().enumerate() {
            // With calibration, encode only once after the linear primary
            // adjustment and exposure. Keep the fast lookup for other edits.
            let mut b = if calibration.is_some() {
                j as u8
            } else {
                srgb(k * linear_table[j])
            };
            if let Some(curves) = style {
                b = curves[i][b as usize]
            }
            if let Some(maps) = &points {
                b = maps[i][b as usize];
            }
            if look == "warm" {
                b = (b as f64 * [1.05, 1., 0.93][i]).round_ties_even() as u8;
            }
            *entry = b;
        }
    }
    let mono = look == "mono";
    let bw = if mono {
        kehpt_render::colour::Monochrome::new(
            BANDS.map(|band| number(&v[colour_key("bw", band)]) as f32),
        )
    } else {
        None
    };
    // Keep the original contrast pivot. Adjusting a blue sky should not
    // change a neutral foreground, even with contrast above 100%.
    let convert = |chunk: &mut [u8]| {
        let mut sum = 0u64;
        for p in chunk.as_chunks_mut::<3>().0 {
            if let Some(calibration) = &calibration {
                *p = calibration
                    .apply(p.map(|x| linear_table[x as usize]))
                    .map(|x| srgb(k * x));
            }
            *p = std::array::from_fn(|i| lut[i][p[i] as usize]);
            let lum = gray(*p);
            sum += u64::from(lum);
            if mono {
                *p = [bw.as_ref().map_or(lum, |mix| mix.apply(*p, lum)); 3];
            }
        }
        sum
    };
    let sum: u64 = if bw.is_some() || calibration.is_some() {
        im.as_mut().par_chunks_mut(3 * 4096).map(convert).sum()
    } else {
        convert(im.as_mut())
    };
    let mean = (sum as f64 / im.width() as f64 / im.height() as f64).round() as u8;
    let contrast = number(&v["contrast"]);
    let saturation = number(&v["saturation"]);
    if contrast != 1. || saturation != 1. {
        for p in im.pixels_mut() {
            p.0 = p.0.map(|c| blend(mean, c, contrast));
            let lum = gray(p.0);
            p.0 = p.0.map(|c| blend(lum, c, saturation));
        }
    }
    if !mono {
        let bands =
            BANDS.map(|band| MIX.map(|component| number(&v[colour_key(component, band)]) as f32));
        if let Some(mixer) = kehpt_render::colour::Mixer::new(number(&v["vibrance"]) as f32, bands)
        {
            im.as_mut().par_chunks_mut(3 * 4096).for_each(|chunk| {
                for p in chunk.as_chunks_mut::<3>().0 {
                    *p = mixer.apply(*p)
                }
            });
        }
    }
    let width = im.width() as usize;
    detail::reduce_noise(im.as_mut(), width, &v);
    kehpt_render::dehaze::apply(im.as_mut(), number(&v["dehaze"]) as i32);
    kehpt_render::presence::apply(
        im.as_mut(),
        width,
        number(&v["texture"]) as f32,
        number(&v["clarity"]) as f32,
    );
    kehpt_render::sharpen::apply(
        im.as_mut(),
        width,
        number(&v["sharpen"]) as f32,
        number(&v["sharpen_radius"]),
        number(&v["sharpen_detail"]) as f32,
        number(&v["sharpen_masking"]) as f32,
    );
    let count = if number(&v["soften"]) > 0. {
        soften_faces(im, number(&v["soften"]))
    } else {
        0
    };
    let controls = CONTROLS.map(|(k, _, _, _)| number(&v[k]) as f32);
    let outer = ["curve_shadows", "curve_highlights"].map(|key| number(&v[key]) as f32);
    let splits = SPLITS.map(|key| number(&v[key]) as u8);
    let mut finish = Finish::with_regions(width, im.height() as usize, controls, outer, splits);
    let endpoints = endpoints::apply(&mut finish.lut, number(&v["blacks"]), number(&v["whites"]));
    let grade = grading::grade(&v);
    if grade.is_some()
        || endpoints
        || outer != [0.; 2]
        || [0, 1, 2, 3, 4, 9].iter().any(|&i| controls[i] != 0.)
    {
        for (i, line) in im.as_mut().chunks_exact_mut(width * 3).enumerate() {
            finish.graded_row(i, line, grade.as_ref());
        }
    }
    Ok((count, finish.lut))
}

#[derive(clap::Args)]
pub struct Batch {
    pub project: PathBuf,
    pub dest: PathBuf,
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u8).range(..=5))]
    pub min_stars: u8,
    #[arg(long)]
    pub style: Option<PathBuf>,
    /// Input-device ICC for linear white-balanced RGB from one RAW camera model
    #[arg(long, conflicts_with_all=["saved_edits","match_edit"])]
    pub camera_icc: Option<PathBuf>,
    /// Apply supported global XMP adjustments (see inspect-preset)
    #[arg(long,conflicts_with_all=["match_edit","auto_exposure","saved_edits","style"])]
    pub preset: Option<PathBuf>,
    #[arg(long)]
    pub saved_edits: bool,
    /// Match saved repairs only onto unedited keepers in the same burst
    #[arg(long,requires="saved_edits",value_parser=clap::value_parser!(i64).range(1..))]
    pub track_repairs: Option<i64>,
    #[arg(long)]
    pub match_edit: Option<i64>,
    #[arg(long)]
    pub max_edge: Option<u32>,
    #[arg(long)]
    pub favourites: Option<PathBuf>,
    /// Deliver the reviewed current edits for this exact set of favourites.
    #[arg(long, requires = "favourites")]
    pub accept_changes: Option<String>,
    #[command(flatten)]
    pub settings: Controls,
    #[command(flatten)]
    pub grade: crate::lut::LutArgs,
    /// Meter each photo independently, keeping any applied saved edits
    #[arg(long, conflicts_with_all=["exposure","match_edit"])]
    pub auto_exposure: bool,
}
#[derive(clap::Args, serde::Serialize)]
pub struct MonoControls {
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_red: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_orange: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_yellow: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_green: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_aqua: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_blue: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_purple: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub bw_magenta: i32,
}
#[derive(clap::Args, serde::Serialize)]
pub struct Controls {
    #[arg(long, default_value = "neutral")]
    pub look: String,
    #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
    pub exposure: f64,
    #[arg(long, default_value_t = 1.)]
    pub contrast: f64,
    #[arg(long, default_value_t = 1.)]
    pub saturation: f64,
    /// LightCraft vibrance for muted colours (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub vibrance: i32,
    /// Enhance or soften fine detail (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub texture: i32,
    /// Adjust broader local contrast (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub clarity: i32,
    /// Remove haze or add mist (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub dehaze: i32,
    /// Shadow tint from green to magenta (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_tint: i32,
    /// Red primary hue (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_red_hue: i32,
    /// Red primary saturation (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_red_sat: i32,
    /// Green primary hue (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_green_hue: i32,
    /// Green primary saturation (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_green_sat: i32,
    /// Blue primary hue (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_blue_hue: i32,
    /// Blue primary saturation (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub calibration_blue_sat: i32,
    /// Reduce luminance noise (0 to 100)
    #[arg(long, default_value_t = 0)]
    pub noise_luma: i32,
    /// Preserve fine luminance detail (0 to 100)
    #[arg(long, default_value_t = 50)]
    pub noise_luma_detail: i32,
    /// Preserve local contrast during smoothing (0 to 100)
    #[arg(long, default_value_t = 0)]
    pub noise_luma_contrast: i32,
    /// Reduce colour noise (0 to 100)
    #[arg(long, default_value_t = 0)]
    pub noise_color: i32,
    /// Preserve fine colour edges (0 to 100)
    #[arg(long, default_value_t = 50)]
    pub noise_color_detail: i32,
    /// Reduce wider colour blotches (0 to 100)
    #[arg(long, default_value_t = 50)]
    pub noise_color_smoothness: i32,
    /// Sharpen fine edges (0 to 150)
    #[arg(long, default_value_t = 0)]
    pub sharpen: i32,
    /// Sharpening radius in pixels (0.5 to 3.0)
    #[arg(long, default_value_t = 1.)]
    pub sharpen_radius: f64,
    /// High-frequency detail (0 to 100)
    #[arg(long, default_value_t = 25)]
    pub sharpen_detail: i32,
    /// Protect smooth areas from sharpening (0 to 100)
    #[arg(long, default_value_t = 0)]
    pub sharpen_masking: i32,
    #[command(flatten, next_help_heading = "B&W mix with --look mono (−100 to 100)")]
    #[serde(flatten)]
    pub monochrome: MonoControls,
    #[arg(long, default_value_t = 0.)]
    pub soften: f64,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub shadows: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub darks: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub lights: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub highlights: i32,
    /// Shadow region of the parametric curve, independent of --shadows
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub curve_shadows: i32,
    /// Highlight region of the parametric curve, independent of --highlights
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub curve_highlights: i32,
    /// Boundary between shadows and darks, in percent
    #[arg(long, default_value_t = 25)]
    pub shadow_split: u8,
    /// Boundary between darks and lights, in percent
    #[arg(long, default_value_t = 50)]
    pub midtone_split: u8,
    /// Boundary between lights and highlights, in percent
    #[arg(long, default_value_t = 75)]
    pub highlight_split: u8,
    /// Brighten or lower the lightest tones (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub whites: i32,
    /// Lift or deepen the darkest tones (−100 to 100)
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub blacks: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub vignette: i32,
    #[arg(long, default_value_t = 50, allow_negative_numbers = true)]
    pub midpoint: i32,
    #[arg(long, default_value_t = 50, allow_negative_numbers = true)]
    pub feather: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub roundness: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub protect: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub grain: i32,
    #[arg(long, default_value_t = 25, allow_negative_numbers = true)]
    pub grain_size: i32,
    #[arg(long, default_value_t = 50, allow_negative_numbers = true)]
    pub roughness: i32,
    #[command(
        flatten,
        next_help_heading = "Colour grading (hue 0–360, sat and blending 0–100, lum and balance −100 to 100)"
    )]
    #[serde(flatten)]
    pub grading: grading::Grading,
}
pub fn original(dir: &Path, db: &Connection, id: i64) -> Result<PathBuf> {
    let path: String = db.query_row(
        "SELECT path FROM images WHERE id=? AND id NOT IN (SELECT jpeg_id FROM raw_jpeg_pairs)",
        [id],
        |r| r.get(0),
    )?;
    let p = within(dir, Path::new(&path))?;
    ensure!(
        photo(&p) && p.is_file(),
        "Original is missing or unsupported"
    );
    Ok(p)
}
pub fn key(id: i64) -> String {
    format!("develop:v1:{id}")
}
fn picks(db: &Connection, p: &Path) -> Result<HashMap<i64, Value>> {
    let v = read_json(p, 4 * 1024 * 1024)?;
    let group = text(&v["gallery_id"]);
    ensure!(
        group.len() == 32 && group.chars().all(|c| c.is_ascii_hexdigit()),
        "Invalid gallery ID"
    );
    let issued = meta(db, &format!("proof:v1:{group}"))?;
    let mut picks = HashMap::new();
    for s in v["favourites"].as_array().context("Invalid list")? {
        let item = &issued[s.as_str().context("Invalid filename")?];
        let id = item["id"]
            .as_i64()
            .context("Photo not issued in this gallery")?;
        ensure!(
            picks
                .insert(
                    id,
                    json!({"gallery":group,"recipe":item["recipe"],"digest":item["digest"]})
                )
                .is_none(),
            "Duplicate favourite"
        );
    }
    ensure!(!picks.is_empty(), "Empty favourites list");
    Ok(picks)
}
pub fn html(name: &str, src: &str, data: Value) -> Result<String> {
    let mut env = minijinja::Environment::new();
    env.add_template(name, src)?;
    Ok(env.get_template(name)?.render(data)?)
}
pub fn proof_page(
    title: &str,
    photos: &Value,
    gallery_id: &str,
    prices: Option<&crate::orders::Prices>,
) -> Result<String> {
    let page = html(
        "proof.html",
        include_str!("../../../../kehpt/ui/templates/proof.html"),
        json!({"title":title,"photos":photos,"gallery_id":gallery_id,"prices":prices}),
    )?;
    Ok(crate::ui_theme::embed(&page))
}

pub fn keyword_key(id: i64) -> String {
    format!("proof-keywords:v1:{id}")
}

pub fn batch(
    args: &Batch,
    title: Option<&str>,
    share_keywords: bool,
    face_search: bool,
    price_list: Option<&Path>,
) -> Result<Value> {
    let prices = price_list.map(crate::orders::Prices::load).transpose()?;
    let dir = root(&args.project)?;
    let to = destination(&args.dest)?;
    ensure!(
        !to.starts_with(&dir) && !to.try_exists()?,
        "Use a new destination outside the shoot"
    );
    let db = db(&dir, false, false)?;
    let lut = args.grade.load()?;
    let mut base = validate(&json!(args.settings))?;
    ensure!(
        base["look"] == "mono"
            || BANDS
                .iter()
                .all(|band| number(&base[colour_key("bw", band)]) == 0.),
        "Use --look mono with B&W mix controls"
    );
    let preset = args
        .preset
        .as_deref()
        .map(crate::preset::load)
        .transpose()?;
    if let Some(p) = &preset {
        ensure!(
            base == defaults(),
            "Use --preset without manual adjustments"
        );
        for (k, v) in p["changes"].as_object().unwrap() {
            base[k] = v.clone();
        }
    }
    let edge = args.max_edge.or(title.map(|_| 1600));
    if let Some(n) = edge {
        ensure!(
            n >= 64 && n <= if title.is_some() { 4096 } else { 30000 },
            "Invalid output size"
        )
    }
    if let Some(id) = args.match_edit {
        ensure!(
            args.style.is_none() && !args.saved_edits && base == defaults(),
            "Use --match-edit without other settings"
        );
        let m = meta(&db, &key(id))?;
        ensure!(
            digest(&original(&dir, &db, id)?)? == text(&m["sha256"]),
            "Reference missing or changed"
        );
        base = validate(&m["settings"])?;
    }
    ensure!(
        args.style.is_none() || !args.saved_edits,
        "Choose a style or saved settings"
    );
    let camera_profile = args
        .camera_icc
        .as_deref()
        .map(CameraProfile::load)
        .transpose()?;
    let mut camera_model = None::<String>;
    let style = args
        .style
        .as_deref()
        .map(crate::style::Profile::load)
        .transpose()?;
    let chosen = args
        .favourites
        .as_deref()
        .map(|p| picks(&db, p))
        .transpose()?
        .unwrap_or_default();
    let mut groups = face_search
        .then(crate::people::ProofGroups::open)
        .transpose()?;
    let reference = args
        .track_repairs
        .map(|id| crate::retouch::tracking::Reference::load(&db, &dir, id))
        .transpose()?;
    let mut tracked = 0usize;
    let mut skipped = 0usize;
    let mut faces_by_id = HashMap::new();
    let mut files = Vec::new();
    for r in selections(&db)? {
        let id = int(&r["id"]);
        if int(&r["selected"]) == 0
            || int(&r["star"]) < args.min_stars.into()
            || (!chosen.is_empty() && !chosen.contains_key(&id))
        {
            continue;
        }
        let p = original(&dir, &db, id)?;
        if camera_profile.is_some() {
            ensure!(
                raw_photo(&p),
                "Camera ICC requires RAW files only. Check the selected photos."
            );
            let model = text(&r["camera"]).trim();
            ensure!(
                !model.is_empty(),
                "Camera model missing. Re-cull or remove the camera ICC."
            );
            ensure!(
                camera_model.get_or_insert_with(|| model.to_owned()) == model,
                "Use a separate camera ICC batch for each camera model."
            );
        }
        let hash = digest(&p)?;
        crate::recovery::check(&db, id, &p, &hash)?;
        if let Some(h) = chosen.get(&id) {
            ensure!(h["digest"] == hash, "Original changed since proofing");
        }
        let edit = meta(&db, &key(id))?;
        let saved = args.saved_edits && !edit.is_null();
        let settings = if saved {
            ensure!(
                hash == text(&edit["sha256"]),
                "Original changed since editing"
            );
            validate(&edit["settings"])?
        } else {
            base.clone()
        };
        if let Some(groups) = &mut groups {
            let faces = groups.for_photo(&hash)?;
            if !faces.is_empty() {
                faces_by_id.insert(id, faces);
            }
        }
        let words = if share_keywords {
            let tags = meta(&db, &keyword_key(id))?;
            ensure!(
                tags.is_null() || tags["sha256"] == hash,
                "Original changed since tagging"
            );
            tags["words"].clone()
        } else {
            Value::Null
        };
        let spots = if saved {
            crate::retouch::read(&edit)?
        } else {
            vec![]
        };
        files.push((
            id,
            p,
            hash,
            settings,
            args.auto_exposure && !saved,
            words,
            spots,
            if saved { backdrop::read(&edit)? } else { None },
            if saved {
                gradient::read(&edit)?
            } else {
                vec![]
            },
            !saved && reference.as_ref().is_some_and(|a| r["group_id"] == a.group),
        ));
    }
    ensure!(
        !files.is_empty() && (chosen.is_empty() || chosen.len() == files.len()),
        "Missing or ineligible keepers"
    );
    drop(groups);
    ensure!(!face_search||!faces_by_id.is_empty(),"No confirmed face groups for these keepers. Deep scan the shoot and name faces in People first.");
    let mut manifest = base;
    if let Some(p) = &preset {
        manifest["preset_sha256"] = p["sha256"].clone();
    }
    if let Some(profile) = &camera_profile {
        manifest["camera_icc_sha256"] = json!(profile.sha256);
    }
    manifest["completed"] = json!(false);
    manifest["entries"] = json!([]);
    manifest["max_edge"] = json!(edge);
    manifest["saved_edits"] = json!(args.saved_edits);
    manifest["style_sha256"] = json!(style.as_ref().map(|s| &s.sha256));
    if args.auto_exposure {
        manifest["auto_exposure"] = json!(true);
    }
    if let Some(lut) = &lut {
        manifest["lut_sha256"] = json!(lut.sha256);
        manifest["lut_strength"] = json!(lut.strength);
    }
    let file = to.join("manifest.json");
    let mut issued = json!({});
    let mut review = recipe::Review::default();
    let lut_id = lut.as_ref().and_then(crate::lut::Cube::fingerprint);
    // Resolve image-dependent edits twice for returns. Peak memory stays at
    // one decoded photo, and no output directory exists before approval.
    let mut started = false;
    let process = (|| -> Result<()> {
        for checking in [true, false] {
            if checking && chosen.is_empty() {
                continue;
            }
            if !checking {
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?
                }
                fs::create_dir(&to)?;
                write_json(&file, &manifest, false)?;
                started = true;
            }
            for (id, path, hash, settings, meter, words, spots, background, gradients, align) in
                &files
            {
                let mut image = decode_with_profile(path, camera_profile.as_ref())?;
                ensure!(
                    digest(path)? == *hash,
                    "Original changed during development"
                );
                let mut settings = settings.clone();
                if *meter {
                    settings["exposure"] = json!(auto_exposure(&image));
                }
                let matched;
                let spots = if let Some(reference) = reference.as_ref().filter(|_| *align) {
                    matched = reference.align(&image);
                    if !checking {
                        tracked += matched.len();
                        skipped += reference.spots.len() - matched.len();
                    }
                    &matched
                } else {
                    spots
                };
                let curves = style.as_ref().map(|s| s.resolve(&image));
                let recipe = if title.is_some() || !chosen.is_empty() {
                    recipe::fingerprint(
                        &settings,
                        json!([spots, background, gradients]),
                        json!(curves),
                        &lut_id,
                        camera_profile.as_ref().map(|p| p.sha256.as_str()),
                    )?
                } else {
                    Value::Null
                };
                if checking {
                    review.add(*id, &chosen[id], recipe);
                    continue;
                }
                if !chosen.is_empty() {
                    ensure!(
                        review.current[id]["after"] == recipe,
                        "Edit changed during rendering. Review favourites again."
                    );
                }
                if let Some(size) = edge {
                    image = resize(image, size)
                }
                crate::retouch::apply(&mut image, spots);
                backdrop::apply(&mut image, *background, false)?;
                gradient::apply(&mut image, gradients, None)?;
                let (count, _) = render(&mut image, &settings, curves.as_deref())?;
                if let Some(lut) = &lut {
                    lut.apply(&mut image);
                }
                let name = format!("photo-{id:06}.jpg");
                let dest = to.join(&name);
                atomic(&dest, &delivery_jpeg(&image)?, false)?;
                let mut entry =
                    json!({"id":id,"file":name,"sha256":digest(&dest)?,"faces_softened":count});
                if title.is_none() {
                    entry["source"] = json!(path.strip_prefix(&dir)?);
                    entry["adjustments"] = stored(settings);
                    if *align {
                        entry["repair_reference"] = json!(args.track_repairs);
                        entry["matched_repairs"] = json!(spots.len());
                    }
                    if !gradients.is_empty() {
                        entry["gradients"] = json!(gradients);
                    }
                    if let Some(b) = background {
                        entry["backdrop"] = json!(b);
                    }
                    if !spots.is_empty() {
                        entry["spots"] = json!(spots);
                    }
                } else {
                    if words.as_array().is_some_and(|w| !w.is_empty()) {
                        entry["keywords"] = words.clone();
                    }
                    if let Some(faces) = faces_by_id.remove(id) {
                        entry["people"] = json!(faces);
                    }
                    issued[&name] = json!({"id":id,"digest":hash,"recipe":recipe});
                }
                manifest["entries"].as_array_mut().unwrap().push(entry);
            }
            if checking {
                review.confirm(args.accept_changes.as_deref())?;
            }
        }
        if let Some(title) = title {
            let id = uuid::Uuid::new_v4().simple().to_string();
            let html = proof_page(title, &manifest["entries"], &id, prices.as_ref())?;
            manifest["title"] = json!(title);
            atomic(&to.join("index.html"), html.as_bytes(), false)?;
            let tx = db.unchecked_transaction()?;
            set_meta(&tx, &format!("proof:v1:{id}"), &issued)?;
            if let Some(ref prices) = prices {
                manifest["prices"] = json!(prices);
                set_meta(&tx, &format!("proof-prices:v1:{id}"), &manifest["prices"])?;
            }
            tx.commit()?;
            manifest["gallery_id"] = json!(id);
        }
        manifest["completed"] = json!(true);
        Ok(())
    })();
    if started {
        write_json(&file, &manifest, true)?;
    }
    process?;
    if let Some(approval) = &args.accept_changes {
        set_meta(
            &db,
            &format!("proof-review:v1:{}", uuid::Uuid::new_v4().simple()),
            &json!({"review":approval,"photos":review.current,"time":chrono::Utc::now().to_rfc3339()}),
        )?;
    }
    let mut report = json!({"rendered":files.len(),"manifest":file});
    if review.legacy > 0 {
        eprintln!(
            "Older proof. Could not verify edits for {} favourites.",
            review.legacy
        );
        report["unverified_edits"] = json!(review.legacy);
    }
    if reference.is_some() {
        report["tracked_repairs"] = json!(tracked);
        report["unmatched_repairs"] = json!(skipped);
    }
    if let Some(p) = preset {
        report["skipped_preset_fields"] = p["skipped"].clone();
    }
    Ok(report)
}
