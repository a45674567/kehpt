//! Registered image stacks. Samples are scene-linear in the same RGB primaries.
//! Registration preserves the reference framing and never wraps an image edge.

use crate::{studio::check_cancel, transfer::progress};
use anyhow::{ensure, Context, Result};
use image::Rgb32FImage;
use rayon::prelude::*;

mod align;
mod fusion;
#[cfg(test)]
mod tests;

type Pixel = [f32; 3];

fn luma([r, g, b]: Pixel) -> f32 {
    r * 0.2126 + g * 0.7152 + b * 0.0722
}

struct Frame<'a> {
    image: &'a Rgb32FImage,
    offset: (i32, i32),
    breathing: Option<align::Warp>,
    // Multipliers to take this frame and the reference into the brighter
    // exposure's units. Clipping is only comparable in those units.
    lift: f32,
    lift_ref: f32,
    to_radiance: f32,
}

impl Frame<'_> {
    fn position(&self, x: u32, y: u32) -> Option<(u32, u32)> {
        let tx = x.checked_add_signed(self.offset.0)?;
        let ty = y.checked_add_signed(self.offset.1)?;
        (tx < self.image.width() && ty < self.image.height()).then_some((tx, ty))
    }

    fn sample(&self, x: u32, y: u32) -> Option<Pixel> {
        let (tx, ty) = self.position(x, y)?;
        Some(self.image.get_pixel(tx, ty).0)
    }

    fn focus_patch(&self, x: u32, y: u32) -> Option<Patch> {
        let gain = self.lift / self.lift_ref;
        let Some(warp) = self.breathing else {
            let (tx, ty) = self.position(x, y)?;
            return Some(patch(self.image, tx, ty, gain));
        };
        let (u, v) = warp.map(self.image, x, y)?;
        // Score the native detail first. Resampling all the neighbours would
        // artificially suppress sharpness near a half-pixel displacement.
        let mut result = patch(self.image, u.round() as u32, v.round() as u32, gain);
        let (x0, y0) = (u as u32, v as u32);
        let x1 = (x0 + 1).min(self.image.width() - 1);
        let y1 = (y0 + 1).min(self.image.height() - 1);
        let (dx, dy) = (u - x0 as f32, v - y0 as f32);
        let row =
            |y, k| self.image.get_pixel(x0, y)[k] * (1. - dx) + self.image.get_pixel(x1, y)[k] * dx;
        result.colour = std::array::from_fn(|k| (row(y0, k) * (1. - dy) + row(y1, k) * dy) * gain);
        Some(result)
    }

    // An exposure pair can disagree because the bright frame clipped or
    // because something moved. Predict the clipping before testing colour.
    fn agrees(&self, reference: Pixel, value: Pixel) -> bool {
        let noise = 0.016 + 0.004 * self.lift.max(self.lift_ref).min(16.);
        reference.into_iter().zip(value).all(|(a, b)| {
            let ra = (a * self.lift_ref).min(1.);
            let rb = (b * self.lift).min(1.);
            (ra - rb).abs() <= noise + 0.12 * ra.max(rb)
        })
    }
}

fn samples(reference: &Rgb32FImage) -> impl Iterator<Item = (u32, u32)> {
    let (w, h) = reference.dimensions();
    let step = (w.max(h) / 128).max(1) as usize;
    (0..h)
        .step_by(step)
        .flat_map(move |y| (0..w).step_by(step).map(move |x| (x, y)))
}

// Fusion can work without shutter metadata. Estimate the exposure ratio on
// registered, unclipped midtones only. A moving minority cannot skew a median.
fn estimate_ratio(reference: &Rgb32FImage, frame: &Frame<'_>) -> f32 {
    let mut ratios = Vec::new();
    for (x, y) in samples(reference) {
        if let Some(other) = frame.sample(x, y) {
            // Test channels individually. A saturated red channel can bias
            // the luminance ratio even when green and blue are still useful.
            for (a, b) in reference.get_pixel(x, y).0.into_iter().zip(other) {
                if a.min(b) > 0.003 && a.max(b) < 0.98 {
                    ratios.push(b / a);
                }
            }
        }
    }
    if ratios.is_empty() {
        return 1.;
    }
    let middle = ratios.len() / 2;
    *ratios.select_nth_unstable_by(middle, f32::total_cmp).1
}

// A semi-transparent fringe next to a moving subject may agree within
// sensor noise even though its neighbour clearly moved. Only compare the
// overlapping pixels and continue to predict per-channel clipping.
fn moving_edge(reference: &Rgb32FImage, frame: &Frame<'_>, x: u32, y: u32) -> bool {
    [
        (x.saturating_sub(1), y),
        (x + 1, y),
        (x, y.saturating_sub(1)),
        (x, y + 1),
    ]
    .into_iter()
    .any(|(u, v)| {
        u < reference.width()
            && v < reference.height()
            && frame
                .sample(u, v)
                .is_some_and(|other| !frame.agrees(reference.get_pixel(u, v).0, other))
    })
}

fn hdr(frames: &[Frame<'_>], x: u32, y: u32) -> Pixel {
    let reference = frames[0].image.get_pixel(x, y).0;
    let mut sum = [0.; 3];
    let mut weights = [0.; 3];
    let mut floor = [0_f32; 3];
    for (index, frame) in frames.iter().enumerate() {
        let Some(rgb) = frame.sample(x, y) else {
            continue;
        };
        if index != 0
            && (!frame.agrees(reference, rgb) || moving_edge(frames[0].image, frame, x, y))
        {
            continue;
        }
        // Sensor clipping is channel-specific. Retain usable green and blue
        // measurements even if a bright red highlight has saturated.
        for (c, v) in rgb.into_iter().enumerate() {
            let value = v * frame.to_radiance;
            let weight = if v >= 0.998 { 0. } else { v * (1. - v) };
            floor[c] = floor[c].max(value);
            sum[c] += weight * value;
            weights[c] += weight;
        }
    }
    std::array::from_fn(|c| {
        if weights[c] > 0. {
            sum[c] / weights[c]
        } else {
            floor[c]
        }
    })
}

struct Patch {
    colour: Pixel,
    mean: Pixel,
    detail: f32,
}

// Use the summed modified Laplacian over a neighbourhood. An isolated maximum
// at one pixel produces unstable depth maps along fine repeating lines.
fn patch(image: &Rgb32FImage, x: u32, y: u32, scale: f32) -> Patch {
    let mut luminance = [0.; 25];
    let mut mean = [0.; 3];
    for (i, v) in luminance.iter_mut().enumerate() {
        let tx = x
            .saturating_add_signed((i % 5) as i32 - 2)
            .min(image.width() - 1);
        let ty = y
            .saturating_add_signed((i / 5) as i32 - 2)
            .min(image.height() - 1);
        let rgb = image.get_pixel(tx, ty).0.map(|c| (c * scale).min(1.));
        *v = luma(rgb);
        for (m, c) in mean.iter_mut().zip(rgb) {
            *m += c * 0.04;
        }
    }
    let mut detail = 0.;
    for i in [6, 7, 8, 11, 12, 13, 16, 17, 18] {
        let centre = 2. * luminance[i];
        detail += (centre - luminance[i - 1] - luminance[i + 1]).abs()
            + (centre - luminance[i - 5] - luminance[i + 5]).abs();
    }
    Patch {
        colour: image.get_pixel(x, y).0.map(|c| c * scale),
        mean,
        detail,
    }
}

fn compatible(a: &Patch, b: &Patch) -> bool {
    // A sharp edge and a defocused edge can disagree strongly at the centre.
    // Compare the low-frequency colours instead of discarding useful detail.
    a.mean
        .into_iter()
        .zip(b.mean)
        .all(|(x, y)| (x - y).abs() < 0.06 + 0.11 * x.max(y))
}

fn focus(frames: &[Frame<'_>], x: u32, y: u32) -> Pixel {
    let reference = patch(frames[0].image, x, y, 1.);
    let mut sum = [0.; 3];
    let mut weights = 0.;
    let mut changed = false;
    let mut add = |p: &Patch| {
        let weight = (0.01 + p.detail).powi(4);
        for (s, c) in sum.iter_mut().zip(p.colour) {
            *s += weight * c;
        }
        weights += weight;
    };
    add(&reference);
    for frame in &frames[1..] {
        let Some(other) = frame.focus_patch(x, y) else {
            continue;
        };
        if compatible(&reference, &other) {
            changed |= other.colour != reference.colour;
            add(&other);
        }
    }
    if changed {
        sum.map(|v| v / weights)
    } else {
        reference.colour
    }
}

fn check_scene(reference: &Rgb32FImage, frame: &Frame<'_>, focus_mode: bool) -> Result<()> {
    let (mut agree, mut count) = (0, 0);
    for (x, y) in samples(reference) {
        let stable = if focus_mode {
            let Some(other) = frame.focus_patch(x, y) else {
                continue;
            };
            compatible(&patch(reference, x, y, 1.), &other)
        } else {
            let Some(other) = frame.sample(x, y) else {
                continue;
            };
            frame.agrees(reference.get_pixel(x, y).0, other)
        };
        count += 1;
        agree += usize::from(stable);
    }
    ensure!(
        count > 0 && agree * 2 >= count,
        "Most of this image differs from the reference. Check movement, framing and exposures"
    );
    Ok(())
}

/// Merge into the reference geometry. Positive EV means more captured light.
/// HDR returns linear radiance at EV 0, including values above diffuse white.
/// Fusion produces a display-range linear image. Focus uses the first frame's
/// exposure. All inputs must already share orientation and colour space.
pub fn merge(
    images: &[Rgb32FImage],
    mode: &str,
    ev: &[f32],
    assume: bool,
    checks: &mut Vec<serde_json::Value>,
) -> Result<Rgb32FImage> {
    ensure!(
        matches!(mode, "hdr" | "fusion" | "focus"),
        "Choose hdr, fusion or focus"
    );
    ensure!(images.len() >= 2, "Choose at least two images to merge");
    ensure!(
        ev.len() == images.len() || (mode != "hdr" && ev.is_empty()),
        "Provide one exposure value in stops for each image"
    );
    ensure!(
        ev.iter().all(|v| v.is_finite() && v.abs() <= 24.),
        "Invalid exposure in stops"
    );
    if mode == "hdr" {
        ensure!(
            ev.iter().any(|v| v != &ev[0]),
            "HDR needs different exposures"
        );
    }
    let (w, h) = images[0].dimensions();
    ensure!(
        w > 0 && h > 0 && w.max(h) <= i32::MAX as u32,
        "Invalid stack dimensions"
    );
    for (i, image) in images.iter().enumerate() {
        ensure!(
            image.dimensions() == (w, h),
            "Frame {} has different dimensions",
            i + 1
        );
        ensure!(
            image.as_raw().par_iter().all(|v| v.is_finite() && *v >= 0.),
            "Frame {} has invalid linear RGB values",
            i + 1
        );
    }

    let anchor = if mode == "focus" {
        0
    } else {
        ev.iter()
            .enumerate()
            .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map_or(0, |(i, _)| i)
    };
    let reference = &images[anchor];
    progress("Aligning frames", 0, images.len(), 0);
    let pyramid = align::Pyramid::new(reference);
    let mut frames = Vec::with_capacity(images.len());
    for i in std::iter::once(anchor).chain((0..images.len()).filter(|i| *i != anchor)) {
        check_cancel()?;
        let (offset, breathing) = if i == anchor || assume {
            ((0, 0), None)
        } else {
            let other = align::Pyramid::new(&images[i]);
            let shift = pyramid.offset(&other).with_context(||format!("Frame {} could not be aligned. Check the sequence. Use --assume-aligned only for a fixed tripod.",i+1))?;
            let breathing = if mode == "focus" && (ev.is_empty() || ev[i] == ev[anchor]) {
                pyramid.breathing(&other, shift)?
            } else {
                None
            };
            (shift, breathing)
        };
        let mut frame = Frame {
            image: &images[i],
            offset,
            breathing,
            lift: 1.,
            lift_ref: 1.,
            to_radiance: (-ev.get(i).copied().unwrap_or_default()).exp2(),
        };
        if i != anchor {
            let mut check = crate::registration_check::inspect(
                reference,
                frame.image,
                offset,
                i + 1,
                |x, y| {
                    if let Some(warp) = frame.breathing {
                        warp.map(frame.image, x, y)
                            .map(|(u, v)| (u.round() as i32, v.round() as i32))
                    } else {
                        frame.position(x, y).map(|(u, v)| (u as i32, v as i32))
                    }
                },
            )?;
            let ratio = if !ev.is_empty() {
                (ev[i] - ev[anchor]).exp2()
            } else if mode == "fusion" {
                estimate_ratio(reference, &frame)
            } else {
                1.
            };
            check["reference_frame"] = serde_json::json!(anchor + 1);
            check["exposure_ratio"] = serde_json::json!(ratio);
            if let Some(warp) = frame.breathing {
                check["breathing"] = serde_json::json!(warp);
            }
            checks.push(check);
            frame.lift_ref = ratio.max(1.);
            frame.lift = ratio.recip().max(1.);
            check_scene(reference, &frame, mode == "focus")
                .with_context(|| format!("Could not merge frame {}", i + 1))?;
        }
        frames.push(frame);
        progress("Aligning frames", frames.len(), images.len(), 0);
    }
    drop(pyramid);

    check_cancel()?;
    let mut output = Rgb32FImage::new(w, h);
    let (rows, stage) = match mode {
        "fusion" => (fusion::TILE, "Blending exposure bands"),
        "focus" => (16, "Combining sharp detail"),
        _ => (16, "Merging radiance"),
    };
    let stride = w as usize * 3;
    let height = h as usize;
    let completed = std::sync::Mutex::new(0_usize);
    progress(stage, 0, height, 0);
    let buffer: &mut [f32] = output.as_mut();
    buffer
        .par_chunks_mut(rows * stride)
        .enumerate()
        .try_for_each(|(index, strip)| -> Result<()> {
            check_cancel()?;
            let top = index * rows;
            if mode == "fusion" {
                fusion::blend_strip(&frames, top, strip)?;
            } else {
                for (dy, row) in strip.chunks_exact_mut(stride).enumerate() {
                    for (x, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let (x, y) = (x as u32, (top + dy) as u32);
                        let colour = if mode == "hdr" {
                            hdr(&frames, x, y)
                        } else {
                            focus(&frames, x, y)
                        };
                        pixel.copy_from_slice(&colour);
                    }
                }
            }
            // Serialize only the counter and event so late workers cannot make
            // displayed progress move backwards. Limit events to one per percent.
            let mut done = completed.lock().unwrap_or_else(|err| err.into_inner());
            let before = *done * 100 / height;
            *done += strip.len() / stride;
            if *done * 100 / height > before {
                progress(stage, *done, height, 0);
            }
            Ok(())
        })?;
    ensure!(
        output.as_raw().par_iter().all(|v| v.is_finite()),
        "Merged RGB values exceeded the output range"
    );
    Ok(output)
}
