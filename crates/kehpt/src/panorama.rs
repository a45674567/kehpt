//! Horizontal panoramas from overlapping, rectified frames in capture order.
//! This model estimates translations only. It does not project a wide-angle
//! sweep or correct rotation, parallax, moving objects or focus changes.

mod registration;

use anyhow::{ensure, Context, Result};
use image::Rgb32FImage;
use rayon::prelude::*;
use registration::Pyramid;

#[derive(Clone, Copy)]
struct Frame {
    x: i32,
    y: i32,
    gain: f32,
}

/// Register either sweep direction, match exposure to the first frame, and
/// trim the top and bottom to the rows covered by every input. Work in
/// linear light throughout, retaining highlights for the output tone curve.
pub fn stitch(images: &[Rgb32FImage]) -> Result<Rgb32FImage> {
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
    let frames = register(images)?;
    // Frame zero is always at the origin.
    let (mut left, mut right, mut top, mut bottom) = (0_i32, 0_i32, 0_i32, h as i32);
    for frame in &frames {
        left = left.min(frame.x);
        right = right.max(frame.x);
        top = top.max(frame.y);
        bottom = bottom.min(frame.y + h as i32);
    }
    ensure!(
        bottom - top >= h as i32 / 2,
        "Too much vertical drift. Use a more level sequence"
    );
    let width = (right - left) as u32 + w;
    let height = (bottom - top) as u32;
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
    // All rows share the same weights because we crop to the common height.
    let tent: Vec<f32> = (0..w)
        .map(|x| ((x + 1).min(w - x) as f32).powi(2))
        .collect();
    let mut coverage = vec![0.0; width as usize];
    for frame in &frames {
        let offset = (frame.x - left) as usize;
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
                let offset = (frame.x - left) as usize;
                let source_y = y + (top - frame.y) as usize;
                let source = &image.as_raw()[source_y * w as usize * 3..];
                for (x, &weight) in tent.iter().enumerate() {
                    let gain = frame.gain * (weight / coverage[offset + x]);
                    let dst = 3 * (offset + x);
                    for c in 0..3 {
                        row[dst + c] += source[3 * x + c] * gain;
                    }
                }
            }
            Ok(())
        })?;
    crate::transfer::progress("Blending overlaps", height as usize, height as usize, 0);
    Rgb32FImage::from_raw(width, height, data).context("Invalid panorama dimensions")
}

fn register(images: &[Rgb32FImage]) -> Result<Vec<Frame>> {
    let mut previous = Pyramid::new(&images[0]);
    let mut frames = Vec::with_capacity(images.len());
    let mut frame = Frame {
        x: 0,
        y: 0,
        gain: 1.0,
    };
    frames.push(frame);
    let mut direction = 0;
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
        ensure!(
            direction == 0 || dx.signum() == direction,
            "The sweep changes direction at frame {}. Put frames in capture order",
            i + 1
        );
        direction = dx.signum();
        frame.x += dx;
        frame.y += dy;
        frame.gain *= gain;
        ensure!(
            (0.0625..=16.0).contains(&frame.gain),
            "Exposure differs by more than four stops at frame {}",
            i + 1
        );
        frames.push(frame);
        previous = current;
    }
    Ok(frames)
}

#[cfg(test)]
mod tests;
