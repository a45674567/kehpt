//! Horizontal or vertical panoramas from rectified frames in capture order.
//! This model estimates translations only. It does not project a wide-angle
//! sweep or correct rotation, parallax, moving objects or focus changes.

mod registration;

use anyhow::{ensure, Context, Result};
use image::Rgb32FImage;
use rayon::prelude::*;
use registration::Pyramid;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn detect(dx: i32, dy: i32, (w, h): (u32, u32)) -> Result<Self> {
        // Compare the fraction traversed on each axis, independent of aspect
        // ratio. Near-diagonal steps cannot establish a reliable sweep.
        let x = i64::from(dx.abs()) * i64::from(h);
        let y = i64::from(dy.abs()) * i64::from(w);
        ensure!(
            x.max(y) * 4 > x.min(y) * 5,
            "Unclear sweep direction. Use a single horizontal or vertical sequence"
        );
        Ok(if x > y {
            Self::Horizontal
        } else {
            Self::Vertical
        })
    }

    // Convert between image (x,y) and sweep (along,across) coordinates.
    fn order<T>(self, x: T, y: T) -> (T, T) {
        match self {
            Self::Horizontal => (x, y),
            Self::Vertical => (y, x),
        }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    along: i32,
    across: i32,
    gain: f32,
}

/// Match exposure to the first frame and trim to the common rows (horizontal)
/// or columns (vertical). Work in linear light and retain HDR highlights.
pub fn stitch(images: &[Rgb32FImage], checks: &mut Vec<serde_json::Value>) -> Result<Rgb32FImage> {
    ensure!(
        (2..=32).contains(&images.len()),
        "Choose between 2 and 32 panorama frames in capture order"
    );
    let (w, h) = images[0].dimensions();
    ensure!(
        w >= 32 && h >= 24 && u64::from(w) * u64::from(h) <= 250_000_000,
        "Panorama frames must be at least 32 × 24 and at most 250 MP"
    );
    for (index, image) in images.iter().enumerate() {
        ensure!(
            image.dimensions() == (w, h),
            "Panorama frame {} must also be {w} × {h}",
            index + 1
        );
        ensure!(
            image.as_raw().iter().all(|v| (0.0..=65535.0).contains(v)),
            "Invalid colour in panorama frame {}",
            index + 1
        );
    }
    crate::studio::check_cancel()?;
    let first_check = checks.len();
    let (axis, frames) = register(images, checks)?;
    let (length, span) = axis.order(w, h);
    // Union along the sweep, intersection across it. Frame zero is at (0,0).
    let (mut start, mut end) = (0_i32, length as i32);
    let (mut near, mut far) = (0_i32, span as i32);
    for frame in &frames {
        start = start.min(frame.along);
        end = end.max(frame.along + length as i32);
        near = near.max(frame.across);
        far = far.min(frame.across + span as i32);
    }
    ensure!(
        (far - near) * 2 >= span as i32,
        "Too much drift across the sweep. Use a straighter sequence"
    );
    // Persist placement after the common crop, including reverse sweeps.
    // Pair offsets above describe sampling, not cumulative output positions.
    let origin = |f: &Frame| axis.order(f.along - start, f.across - near);
    for (index, (check, frame)) in checks[first_check..]
        .iter_mut()
        .zip(&frames[1..])
        .enumerate()
    {
        check["reference_frame"] = serde_json::json!(index + 1);
        check["output_origin"] = serde_json::json!(origin(frame));
        check["reference_origin"] = serde_json::json!(origin(&frames[index]));
        check["gain"] = serde_json::json!(frame.gain);
        check["axis"] = serde_json::json!(match axis {
            Axis::Horizontal => "horizontal",
            Axis::Vertical => "vertical",
        });
    }
    let extent = (end - start) as u32;
    let (width, height) = axis.order(extent, (far - near) as u32);
    ensure!(
        u64::from(width) * u64::from(height) <= 250_000_000,
        "Panorama exceeds 250 MP. Use smaller frames or a shorter sequence"
    );
    let mut data = Vec::new();
    let stride = width as usize * 3;
    let len = stride * height as usize;
    data.try_reserve_exact(len)
        .context("Not enough memory for the panorama")?;
    data.resize(len, 0.0);

    // A squared tent gives a soft cross-fade, also for triple overlaps.
    // Cropping across the sweep lets us keep only one line of weights.
    let tent: Vec<f32> = (0..length)
        .map(|x| ((x + 1).min(length - x) as f32).powi(2))
        .collect();
    let mut coverage = vec![0.0; extent as usize];
    for frame in &frames {
        let offset = (frame.along - start) as usize;
        for (sum, weight) in coverage[offset..].iter_mut().zip(&tent) {
            *sum += weight;
        }
    }
    crate::transfer::progress("Blending overlaps", 0, height as usize, 0);
    data.par_chunks_mut(stride)
        .enumerate()
        .try_for_each(|(y, row)| -> Result<()> {
            if y % 16 == 0 {
                crate::studio::check_cancel()?;
            }
            for (image, frame) in images.iter().zip(&frames) {
                let offset = (frame.along - start) as usize;
                let crop = (near - frame.across) as usize;
                match axis {
                    Axis::Horizontal => {
                        let source = &image.as_raw()[(y + crop) * w as usize * 3..];
                        for (x, &weight) in tent.iter().enumerate() {
                            let gain = frame.gain * (weight / coverage[offset + x]);
                            let dst = 3 * (offset + x);
                            for c in 0..3 {
                                row[dst + c] += source[3 * x + c] * gain;
                            }
                        }
                    }
                    Axis::Vertical => {
                        // One weight per row. Read the cropped span in place,
                        // avoiding a full-frame transpose in either direction.
                        if !(offset..offset + h as usize).contains(&y) {
                            continue;
                        }
                        let source_y = y - offset;
                        let first = (source_y * w as usize + crop) * 3;
                        let gain = frame.gain * (tent[source_y] / coverage[y]);
                        let source = &image.as_raw()[first..first + stride];
                        for (dst, &value) in row.iter_mut().zip(source) {
                            *dst += value * gain;
                        }
                    }
                }
            }
            Ok(())
        })?;
    crate::transfer::progress("Blending overlaps", height as usize, height as usize, 0);
    Rgb32FImage::from_raw(width, height, data).context("Invalid panorama dimensions")
}

fn register(
    images: &[Rgb32FImage],
    checks: &mut Vec<serde_json::Value>,
) -> Result<(Axis, Vec<Frame>)> {
    let mut previous = Pyramid::new(&images[0]);
    let mut frames = Vec::with_capacity(images.len());
    let mut frame = Frame {
        along: 0,
        across: 0,
        gain: 1.0,
    };
    frames.push(frame);
    let mut direction = None;
    for (i, image) in images.iter().enumerate().skip(1) {
        crate::studio::check_cancel()?;
        crate::transfer::progress("Matching frames", i, images.len(), 0);
        let current = Pyramid::new(image);
        let (dx, dy, gain) = previous.align(&current).with_context(|| {
            format!(
                "Frames {i} and {} need at least 20% overlap with distinct detail",
                i + 1
            )
        })?;
        let axis = Axis::detect(dx, dy, image.dimensions())?;
        checks.push(crate::registration_check::inspect(
            &images[i - 1],
            image,
            (-dx, -dy),
            i + 1,
            |x, y| Some((x as i32 - dx, y as i32 - dy)),
        )?);
        let (step, drift) = axis.order(dx, dy);
        // Search both axes even after locking. A reversed or off-axis frame
        // must not force a weaker match in the expected direction.
        let motion = (axis, step.signum());
        ensure!(
            direction.is_none_or(|locked| locked == motion),
            "The sweep changes direction at frame {}. Put frames in capture order",
            i + 1
        );
        direction = Some(motion);
        frame.along += step;
        frame.across += drift;
        frame.gain *= gain;
        ensure!(
            (0.0625..=16.0).contains(&frame.gain),
            "Exposure differs by more than four stops at frame {}",
            i + 1
        );
        frames.push(frame);
        previous = current;
    }
    Ok((direction.context("No sweep direction found")?.0, frames))
}

#[cfg(test)]
mod tests;
