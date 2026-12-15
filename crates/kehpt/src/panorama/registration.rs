//! Coarse-to-fine translation search. Correlate both luminance and spatial
//! detail so a shared sky gradient alone cannot determine a match.
use anyhow::{ensure, Context, Result};
use image::Rgb32FImage;

pub(super) struct Pyramid<'a>(Vec<Level<'a>>);

struct Level<'a> {
    w: i32,
    h: i32,
    plane: Plane<'a>,
}

enum Plane<'a> {
    Original(&'a [f32]),
    Reduced(Vec<f32>),
}

#[derive(Clone, Copy)]
struct Peak {
    dx: i32,
    dy: i32,
    score: f64,
}

impl<'a> Pyramid<'a> {
    pub(super) fn new(image: &'a Rgb32FImage) -> Self {
        // Borrow the full-resolution image. Only reduced levels allocate.
        let mut levels = vec![Level {
            w: image.width() as i32,
            h: image.height() as i32,
            plane: Plane::Original(image.as_raw()),
        }];
        while let Some(level) = levels.last() {
            if level.w.max(level.h) <= 128 {
                break;
            }
            levels.push(level.reduce());
        }
        Self(levels)
    }

    pub(super) fn align(&self, next: &Self) -> Result<(i32, i32, f32)> {
        let mut peaks: Vec<Peak> = Vec::new();
        for (i, (a, b)) in self.0.iter().zip(&next.0).enumerate().rev() {
            let mut candidates = Vec::new();
            // One cross-shaped search. Keep at least 20% overlap along
            // the sweep and limit drift to 15% of the other dimension.
            let (max_x, max_y) = (a.w * 4 / 5, a.h * 4 / 5);
            let (drift_x, drift_y) = (a.w * 3 / 20, a.h * 3 / 20);
            let mut evaluate = |dx: i32, dy: i32| {
                if dx.abs() <= max_x
                    && dy.abs() <= max_y
                    && (dx.abs() <= drift_x || dy.abs() <= drift_y)
                {
                    if let Some(score) = a.score(b, dx, dy, i == 0) {
                        candidates.push(Peak { dx, dy, score });
                    }
                }
            };
            if let Some(coarser) = self.0.get(i + 1) {
                for peak in &peaks {
                    let x = peak.dx * (a.w / coarser.w);
                    let y = peak.dy * (a.h / coarser.h);
                    for dy in y - 2..=y + 2 {
                        for dx in x - 2..=x + 2 {
                            evaluate(dx, dy);
                        }
                    }
                }
            } else {
                for dy in -max_y..=max_y {
                    let reach = if dy.abs() <= drift_y { max_x } else { drift_x };
                    for dx in -reach..=reach {
                        evaluate(dx, dy);
                    }
                }
            }
            candidates.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
            peaks.clear();
            // Carry distinct local peaks to finer levels. Retaining just one
            // winner would make repeated motifs look falsely unambiguous.
            for candidate in candidates {
                if peaks
                    .iter()
                    .all(|p| (p.dx - candidate.dx).abs() > 2 || (p.dy - candidate.dy).abs() > 2)
                {
                    peaks.push(candidate);
                    if peaks.len() == 8 {
                        break;
                    }
                }
            }
            ensure!(!peaks.is_empty(), "No matching texture in the overlap");
        }
        let best = peaks.first().context("No alignment found")?;
        ensure!(best.dx != 0 || best.dy != 0, "No movement between frames");
        ensure!(best.score >= 0.60, "Weak match between frames");
        if let Some(alternate) = peaks.get(1) {
            ensure!(
                1.0 - best.score + 1e-7 < 0.90 * (1.0 - alternate.score),
                "Repeated or ambiguous detail in the overlap"
            );
        }
        let gain = self.0[0].exposure(&next.0[0], best.dx, best.dy)?;
        Ok((best.dx, best.dy, gain))
    }
}

impl Level<'_> {
    fn at(&self, x: i32, y: i32) -> f32 {
        let p = y as usize * self.w as usize + x as usize;
        match &self.plane {
            Plane::Original(rgb) => {
                0.2126 * rgb[p * 3] + 0.7152 * rgb[p * 3 + 1] + 0.0722 * rgb[p * 3 + 2]
            }
            Plane::Reduced(samples) => samples[p],
        }
    }

    fn reduce(&self) -> Self {
        // Preserve enough samples on the short axis of a narrow frame.
        let sx = if self.w >= 64 { 2 } else { 1 };
        let sy = if self.h >= 48 { 2 } else { 1 };
        let (w, h) = (self.w / sx, self.h / sy);
        let mut samples = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0;
                for j in 0..sy {
                    for i in 0..sx {
                        sum += self.at(x * sx + i, y * sy + j);
                    }
                }
                samples.push(sum / (sx * sy) as f32);
            }
        }
        Self {
            w,
            h,
            plane: Plane::Reduced(samples),
        }
    }

    // Coordinates in the first frame corresponding to the overlap with
    // the next frame, whose top left corner is (dx, dy).
    fn overlap(&self, dx: i32, dy: i32) -> (i32, i32, i32, i32) {
        (dx.max(0), dy.max(0), self.w - dx.abs(), self.h - dy.abs())
    }

    fn sample(&self, x: i32, y: i32) -> [f64; 3] {
        [
            self.at(x, y) as f64,
            (self.at(x + 1, y) - self.at(x - 1, y)) as f64,
            (self.at(x, y + 1) - self.at(x, y - 1)) as f64,
        ]
    }

    fn score(&self, next: &Self, dx: i32, dy: i32, fine: bool) -> Option<f64> {
        let (x0, y0, w, h) = self.overlap(dx, dy);
        let step_x = (w / if fine { 64 } else { 28 }).max(1) as usize;
        let step_y = (h / if fine { 48 } else { 20 }).max(1) as usize;
        let mut stats = [Moments::default(); 3];
        let mut n = 0.0;
        for y in (y0 + 1..y0 + h - 1).step_by(step_y) {
            for x in (x0 + 1..x0 + w - 1).step_by(step_x) {
                let a = self.sample(x, y);
                let b = next.sample(x - dx, y - dy);
                for i in 0..3 {
                    stats[i].add(a[i], b[i]);
                }
                n += 1.0;
            }
        }
        let [luma, gx, gy] = stats.map(|s| s.centred(n));
        let detail = Covariance {
            aa: gx.aa + gy.aa,
            bb: gx.bb + gy.bb,
            ab: gx.ab + gy.ab,
        };
        Some(0.45 * luma.correlation()? + 0.55 * detail.correlation()?)
    }

    fn exposure(&self, next: &Self, dx: i32, dy: i32) -> Result<f32> {
        let (x0, y0, w, h) = self.overlap(dx, dy);
        // The median resists outliers from moving subjects and flare.
        let mut ratios = Vec::new();
        let mut identical = true;
        for y in (y0..y0 + h).step_by((h / 64).max(1) as usize) {
            for x in (x0..x0 + w).step_by((w / 96).max(1) as usize) {
                let a = self.at(x, y);
                let b = next.at(x - dx, y - dy);
                identical &= a == b;
                // Ignore shadows and likely SDR clipping. A floating-point
                // scene-linear TIFF can also carry real samples above white.
                if [a, b].iter().all(|&v| v > 0.002 && (v - 1.0).abs() > 0.02) {
                    ratios.push(a / b);
                }
            }
        }
        if identical {
            return Ok(1.0);
        }
        ensure!(
            ratios.len() >= 12,
            "Insufficient midtones to match exposure"
        );
        let mid = ratios.len() / 2;
        Ok(*ratios.select_nth_unstable_by(mid, f32::total_cmp).1)
    }
}

// Zero-mean normalised cross-correlation cancels a change in exposure
// without favouring either a large overlap or a few very bright pixels.
#[derive(Clone, Copy, Default)]
struct Moments {
    a: f64,
    b: f64,
    aa: f64,
    bb: f64,
    ab: f64,
}

struct Covariance {
    aa: f64,
    bb: f64,
    ab: f64,
}

impl Moments {
    fn add(&mut self, a: f64, b: f64) {
        self.a += a;
        self.b += b;
        self.aa += a * a;
        self.bb += b * b;
        self.ab += a * b;
    }

    fn centred(self, n: f64) -> Covariance {
        Covariance {
            aa: self.aa - self.a * self.a / n,
            bb: self.bb - self.b * self.b / n,
            ab: self.ab - self.a * self.b / n,
        }
    }
}

impl Covariance {
    fn correlation(self) -> Option<f64> {
        if self.aa < 1e-10 || self.bb < 1e-10 {
            return None;
        }
        Some((self.ab / (self.aa * self.bb).sqrt()).clamp(-1.0, 1.0))
    }
}
