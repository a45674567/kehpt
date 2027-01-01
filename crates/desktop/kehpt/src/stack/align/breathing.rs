//! Small changes in field of view as a lens refocuses. Fit only a single
//! magnification and translation, then require agreement outside the fit.
use super::{brightness, Offset, Pyramid};
use crate::studio::check_cancel;
use anyhow::Result;
use image::Rgb32FImage;

#[derive(Clone, Copy, Default, Debug, serde::Serialize)]
pub(crate) struct Warp {
    // Reference to source, in original pixels. delta = magnification - 1.
    dx: f32,
    dy: f32,
    delta: f32,
}

impl Warp {
    pub(crate) fn map(self, image: &Rgb32FImage, x: u32, y: u32) -> Option<(f32, f32)> {
        let (w, h) = ((image.width() - 1) as f32, (image.height() - 1) as f32);
        let xx = x as f32 + self.dx + (x as f32 - 0.5 * w) * self.delta;
        let yy = y as f32 + self.dy + (y as f32 - 0.5 * h) * self.delta;
        ((0.0..=w).contains(&xx) && (0.0..=h).contains(&yy)).then_some((xx, yy))
    }
}

struct Sample {
    x: f32,
    y: f32,
    brightness: f32,
    quadrant: usize,
}

// Work in pixel-centre coordinates. A reduced level's first pixel represents
// the centre of its original block, including when the image has odd sides.
struct Plane<'a> {
    pyramid: &'a Pyramid<'a>,
    level: usize,
    factor: f32,
    cx: f32,
    cy: f32,
}

impl<'a> Plane<'a> {
    fn new(pyramid: &'a Pyramid<'a>, level: usize) -> Self {
        let factor = (1usize << level) as f32;
        Self {
            pyramid,
            level,
            factor,
            cx: (pyramid.image.width() as f32 / factor - 1.) * 0.5,
            cy: (pyramid.image.height() as f32 / factor - 1.) * 0.5,
        }
    }

    fn read(&self, x: i32, y: i32) -> f32 {
        if self.level == 0 {
            brightness(self.pyramid.image, x, y)
        } else {
            self.pyramid.levels[self.level - 1].at(x, y)
        }
    }

    fn samples(&self) -> (Vec<Sample>, Vec<Sample>) {
        let w = (self.pyramid.image.width() >> self.level) as i32;
        let h = (self.pyramid.image.height() >> self.level) as i32;
        // Fixed support includes the full search range and interpolation taps.
        let margin = |size: i32| {
            (self.pyramid.limit as f32 / self.factor + size as f32 * 0.02).ceil() as i32 + 2
        };
        let (mx, my) = (margin(w), margin(h));
        let step = (w.max(h) / 44).max(1) as usize;
        let mut train = Vec::new();
        let mut verify = Vec::new();
        for (row, y) in (my..h - my).step_by(step).enumerate() {
            let start = mx + ((row * 7) % step) as i32;
            for (col, x) in (start..w - mx).step_by(step).enumerate() {
                let value = self.read(x, y);
                let contrast =
                    (value - self.read(x + 1, y)).abs() + (value - self.read(x, y + 1)).abs();
                if contrast < 0.012 {
                    continue;
                }
                let point = Sample {
                    x: x as f32,
                    y: y as f32,
                    brightness: value,
                    quadrant: usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2),
                };
                if (row + col).is_multiple_of(4) {
                    verify.push(point)
                } else {
                    train.push(point)
                }
            }
        }
        (train, verify)
    }

    fn residual(&self, s: &Sample, warp: Warp) -> f32 {
        let x = s.x + warp.dx / self.factor + (s.x - self.cx) * warp.delta;
        let y = s.y + warp.dy / self.factor + (s.y - self.cy) * warp.delta;
        let (ix, iy) = (x as i32, y as i32);
        let (u, v) = (x - ix as f32, y - iy as f32);
        let row = |j| self.read(ix, j) * (1. - u) + self.read(ix + 1, j) * u;
        // Cap outliers from moving subjects and large defocus differences.
        (s.brightness - row(iy) * (1. - v) - row(iy + 1) * v)
            .abs()
            .min(0.12)
    }

    fn cost(&self, samples: &[Sample], warp: Warp) -> f32 {
        samples.iter().map(|p| self.residual(p, warp)).sum()
    }

    fn trusted(&self, samples: &[Sample], base: Warp, fit: Warp) -> bool {
        let mut regions = [(0., 0., 0); 4];
        for p in samples {
            let (before, after, count) = &mut regions[p.quadrant];
            *before += self.residual(p, base);
            *after += self.residual(p, fit);
            *count += 1;
        }
        let count = samples.len() as f32;
        let before = regions.iter().map(|r| r.0).sum::<f32>();
        let after = regions.iter().map(|r| r.1).sum::<f32>();
        after < 0.045 * count
            && before - after > 0.004 * count
            && after < 0.75 * before
            && regions
                .iter()
                .filter(|&&(a, b, n)| n >= 12 && b < 0.8 * a)
                .count()
                >= 3
    }
}

impl Pyramid<'_> {
    pub(crate) fn breathing(&self, other: &Self, offset: Offset) -> Result<Option<Warp>> {
        let (w, h) = self.image.dimensions();
        if w.min(h) < 64 {
            return Ok(None);
        }
        let initial = Warp {
            dx: offset.0 as f32,
            dy: offset.1 as f32,
            delta: 0.,
        };
        let mut base = initial;
        let mut fit = initial;
        let limit = self.limit as f32;
        // Do not reduce a small input so far that a repeating fine texture
        // aliases into a plausible but unrelated translation.
        let mut start_level = self.levels.len();
        if start_level > 0 && w.max(h) >> start_level < 96 {
            start_level -= 1;
        }
        for level in (0..=start_level).rev() {
            check_cancel()?;
            let (samples, verify) = Plane::new(self, level).samples();
            if samples.len() < 32 {
                continue;
            }
            let source = Plane::new(other, level);
            let factor = source.factor;
            let mut base_cost = source.cost(&samples, base);
            let initial_cost = source.cost(&samples, initial);
            if initial_cost < base_cost {
                base = initial;
                base_cost = initial_cost;
            }
            let mut best = source.cost(&samples, fit);
            if base_cost < best {
                fit = base;
                best = base_cost;
            }
            if level == 0 && base_cost < samples.len() as f32 * 0.001 {
                return Ok(None);
            }
            // Track the best translation-only model separately. A fractional
            // camera shift alone must not trigger scale interpolation.
            if level == start_level {
                let radius = self.limit >> level;
                for dx in -radius..=radius {
                    for dy in -radius..=radius {
                        for step in -4..=4 {
                            let proposal = Warp {
                                dx: dx as f32 * factor,
                                dy: dy as f32 * factor,
                                delta: step as f32 * 0.01,
                            };
                            let cost = source.cost(&samples, proposal);
                            if step == 0 && cost < base_cost {
                                base = proposal;
                                base_cost = cost;
                            }
                            if cost < best {
                                fit = proposal;
                                best = cost;
                            }
                        }
                    }
                }
            }
            let mut shift = factor * 0.5;
            let mut scale = 0.005_f32.min(factor / w.max(h) as f32);
            for _ in 0..4 {
                let (start, plain) = (fit, base);
                for dx in [-shift, 0., shift] {
                    for dy in [-shift, 0., shift] {
                        let moved = |p: Warp, ds: f32| Warp {
                            dx: (p.dx + dx).clamp(-limit, limit),
                            dy: (p.dy + dy).clamp(-limit, limit),
                            delta: p.delta + ds,
                        };
                        let proposal = moved(plain, 0.);
                        let cost = source.cost(&samples, proposal);
                        if cost < base_cost {
                            base = proposal;
                            base_cost = cost;
                        }
                        for ds in [-scale, 0., scale] {
                            let proposal = moved(start, ds);
                            if proposal.delta.abs() > 0.04 {
                                continue;
                            }
                            let cost = source.cost(&samples, proposal);
                            if cost < best {
                                fit = proposal;
                                best = cost;
                            }
                        }
                    }
                }
                shift *= 0.5;
                scale *= 0.5;
            }
            // Search beyond the accepted range so a larger zoom cannot pin
            // the optimum to a plausible-looking boundary value.
            if level == 0
                && fit.delta.abs() <= 0.03
                && fit.delta.abs() * w.max(h) as f32 >= 0.85
                && source.trusted(&verify, base, fit)
            {
                return Ok(Some(fit));
            }
        }
        Ok(None)
    }
}
