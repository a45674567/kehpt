//! Local translation only. Require distinct texture and independent agreement
//! between sample and destination. Uncertain matches leave the frame alone.
use super::{read, Spot};
use crate::{edit, photo, storage::*};
use anyhow::{ensure, Context, Result};
use image::{imageops, GrayImage, RgbImage};
use rusqlite::Connection;
use std::path::Path;

pub struct Reference {
    pub group: i64,
    pub spots: Vec<Spot>,
    proxy: GrayImage,
}
fn proxy(im: &RgbImage) -> GrayImage {
    let (w, h) = im.dimensions();
    let scale = (768. / f64::from(w.max(h))).min(1.);
    if scale == 1. {
        return imageops::grayscale(im);
    }
    let size = |d| (f64::from(d) * scale).round().max(1.) as u32;
    imageops::grayscale(&imageops::resize(
        im,
        size(w),
        size(h),
        imageops::FilterType::Triangle,
    ))
}

impl Reference {
    pub fn load(db: &Connection, dir: &Path, id: i64) -> Result<Self> {
        let group = db
            .query_row("SELECT group_id FROM groups WHERE image_id=?", [id], |r| {
                r.get(0)
            })
            .context("Choose a reference frame from a burst")?;
        let record = meta(db, &edit::key(id))?;
        let spots = read(&record)?;
        ensure!(
            !spots.is_empty(),
            "Save spot repairs on the reference frame first"
        );
        let file = edit::original(dir, db, id)?;
        let hash = digest(&file)?;
        ensure!(
            hash == text(&record["sha256"]),
            "Repair reference has changed"
        );
        crate::recovery::check(db, id, &file, &hash)?;
        let proxy = proxy(&photo::decode(&file)?);
        ensure!(
            digest(&file)? == hash,
            "Repair reference changed while reading"
        );
        Ok(Self {
            group,
            spots,
            proxy,
        })
    }

    pub fn align(&self, image: &RgbImage) -> Vec<Spot> {
        let target = proxy(image);
        let (w, h) = target.dimensions();
        if self.proxy.dimensions() != (w, h) || w.min(h) < 96 {
            return vec![];
        }
        let limit = (w.min(h) / 25).min(24) as i32;
        self.spots
            .iter()
            .filter_map(|s| {
                let shift = |x: f64, y: f64| {
                    estimate(
                        &self.proxy,
                        &target,
                        (x * f64::from(w)).floor() as i32,
                        (y * f64::from(h)).floor() as i32,
                        limit,
                    )
                };
                let (dx, dy) = shift(s.x, s.y)?;
                let (sx, sy) = shift(s.source_x, s.source_y)?;
                if (dx - sx).abs() > 2 || (dy - sy).abs() > 2 {
                    return None;
                }
                let (x, y) = (
                    s.x + f64::from(dx) / f64::from(w),
                    s.y + f64::from(dy) / f64::from(h),
                );
                let (source_x, source_y) = (
                    s.source_x + f64::from(sx) / f64::from(w),
                    s.source_y + f64::from(sy) / f64::from(h),
                );
                let radius = s.radius * f64::from(w.min(h));
                for (coord, size) in [(x, w), (y, h), (source_x, w), (source_y, h)] {
                    if coord.min(1. - coord) * f64::from(size) < radius {
                        return None;
                    }
                }
                Some(Spot {
                    x,
                    y,
                    source_x,
                    source_y,
                    ..*s
                })
            })
            .collect()
    }
}

// Compare 15 × 15 patches by zero-mean normalised cross-correlation. Bound
// all loops independently of original image size and user-supplied radius.
fn estimate(a: &GrayImage, b: &GrayImage, x: i32, y: i32, limit: i32) -> Option<(i32, i32)> {
    const R: i32 = 7;
    const N: f64 = 225.;
    let (w, h) = (a.width() as i32, a.height() as i32);
    let margin = limit + R;
    if x < margin || x >= w - margin || y < margin || y >= h - margin {
        return None;
    }
    let row = |u: i32, v: i32| ((v * w + u) as usize)..((v * w + u + 2 * R + 1) as usize);
    let mut samples = [0i32; 225];
    let (mut sum, mut power) = (0., 0.);
    for (j, v) in (y - R..=y + R).enumerate() {
        for (i, &value) in a.as_raw()[row(x - R, v)].iter().enumerate() {
            samples[j * 15 + i] = i32::from(value);
            sum += f64::from(value);
            power += f64::from(value).powi(2);
        }
    }
    let energy = power - sum * sum / N;
    if energy < N * 100. {
        return None;
    }
    let mut scores = Vec::new();
    for dy in -limit..=limit {
        for dx in -limit..=limit {
            let (mut total, mut squares, mut dot) = (0i32, 0i32, 0i32);
            for (j, v) in (y - R + dy..=y + R + dy).enumerate() {
                for (i, &value) in b.as_raw()[row(x - R + dx, v)].iter().enumerate() {
                    let p = i32::from(value);
                    total += p;
                    squares += p * p;
                    dot += samples[j * 15 + i] * p;
                }
            }
            let total = f64::from(total);
            let var = f64::from(squares) - total * total / N;
            if var < N * 100. || (sum - total).abs() > N * 38. {
                continue;
            }
            let score = (f64::from(dot) - sum * total / N) / (energy * var).sqrt();
            scores.push((score, dx, dy));
        }
    }
    let &(best, dx, dy) = scores.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    if best < 0.92
        || dx.abs() == limit
        || dy.abs() == limit
        || scores
            .iter()
            .any(|&(v, i, j)| ((i - dx).abs() > 2 || (j - dy).abs() > 2) && v > best - 0.06)
    {
        return None;
    }
    Some((dx, dy))
}

#[test]
fn flat_and_repeating_patterns_are_ambiguous() {
    for im in [
        GrayImage::new(160, 120),
        GrayImage::from_fn(160, 120, |x, y| {
            image::Luma([if (x + y) % 4 < 2 { 80 } else { 180 }])
        }),
    ] {
        assert!(estimate(&im, &im, 80, 60, 6).is_none());
        assert!(estimate(&im, &im, 0, 0, 6).is_none());
    }
}
