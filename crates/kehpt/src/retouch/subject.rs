//! Guided foreground selection. Shortest paths from both markers favour
//! nearby pixels reached without crossing a strong colour edge. The working
//! grid stays small even for full-size RAW delivery.
use image::{imageops, RgbImage};
use std::{cmp::Reverse, collections::BinaryHeap};

pub struct Guide {
    grid: RgbImage,
    scale: [f32; 2],
}

// One optional pair of local colour estimates per guide cell. Pixels away
// from a boundary never need a colour projection at output resolution.
#[derive(Clone, Copy, Default)]
struct Edge {
    background: [u8; 3],
    foreground: [u8; 3],
}

// A colour key for a near-uniform studio background. The guide supplies
// the sample colours, but even sub-grid gaps use the original pixel.
pub struct Solid {
    background: [u8; 3],
    lower: f32,
    upper: f32,
}

impl Solid {
    pub fn sample(&self, pixel: &[u8; 3]) -> f32 {
        if self.upper <= self.lower {
            return 0.;
        }
        let distance = (difference(pixel, &self.background) as f32).sqrt();
        let t = ((distance - self.lower) / (self.upper - self.lower)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}

pub(super) struct MatteEdges<'a> {
    guide: &'a Guide,
    edges: Vec<Edge>,
}
impl MatteEdges<'_> {
    // Stored alpha represents coverage. Project in linear light, so a
    // half-transparent dark strand over white is not treated as mostly clear.
    pub(super) fn sample(&self, x: f32, y: f32, pixel: &[u8; 3], base: f32) -> f32 {
        let edge = self.edges[self.guide.index([x, y])];
        if edge.foreground == edge.background {
            return base;
        }
        static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
            std::array::from_fn(|i| crate::edit::linear(i as u8) as f32)
        });
        let delta = |color: [u8; 3]| -> [f32; 3] {
            std::array::from_fn(|i| LINEAR[color[i] as usize] - LINEAR[edge.background[i] as usize])
        };
        let axis = delta(edge.foreground);
        let value = delta(*pixel);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let power = dot(axis, axis);
        if power < 0.01 {
            return base;
        }
        let alpha = (dot(value, axis) / power).clamp(0., 1.);
        let residual = std::array::from_fn(|i| value[i] - alpha * axis[i]);
        let confidence = (1. - dot(residual, residual) / (0.02 * power)).max(0.);
        base + confidence * confidence * (alpha - base)
    }
}

pub struct Selection {
    alpha: Vec<u8>,
    edges: Vec<Edge>,
    tones: Vec<[u8; 3]>,
}

impl Edge {
    fn refine(&self, pixel: &[u8; 3], base: f32) -> f32 {
        if self.foreground == self.background {
            return base;
        }
        let delta = |a: [u8; 3]| -> [f32; 3] {
            std::array::from_fn(|i| f32::from(a[i]) - f32::from(self.background[i]))
        };
        let direction = delta(self.foreground);
        let value = delta(*pixel);
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let t = (dot(value, direction) / dot(direction, direction)).clamp(0., 1.);
        // When the pixel does not resemble a mixture of the two local
        // colours, keep the guided segmentation (e.g. a third object).
        let residual = std::array::from_fn(|i| value[i] - t * direction[i]);
        let confidence = (1. - dot(residual, residual) / 1600.).max(0.);
        base + confidence * confidence * (t - base)
    }
}

fn difference(a: &[u8; 3], b: &[u8; 3]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| u32::from(a.abs_diff(*b)).pow(2))
        .sum()
}

impl Guide {
    pub fn new(photo: &RgbImage) -> Self {
        let (w, h) = photo.dimensions();
        let ratio = (512. / w.max(h) as f64).min(1.);
        let size = |n| (ratio * n as f64).round().max(1.) as u32;
        let grid = if ratio == 1. {
            photo.clone()
        } else {
            imageops::thumbnail(photo, size(w), size(h))
        };
        Self {
            scale: [
                grid.width() as f32 / w as f32,
                grid.height() as f32 / h as f32,
            ],
            grid,
        }
    }
    fn index(&self, [x, y]: [f32; 2]) -> usize {
        let col = ((x * self.scale[0]) as u32).min(self.grid.width() - 1);
        let row = ((y * self.scale[1]) as u32).min(self.grid.height() - 1);
        (row * self.grid.width() + col) as usize
    }

    pub fn solid(&self, subject: [f32; 2], background: [f32; 2], tolerance: u8) -> Solid {
        let w = self.grid.width() as usize;
        let h = self.grid.height() as usize;
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        let bg = self.index(background);
        let fg = self.index(subject);
        let (x, y) = (bg % w, bg / w);
        let mut sum = [0u32; 3];
        let mut count = 0;
        for row in y.saturating_sub(3)..(y + 4).min(h) {
            for col in x.saturating_sub(3)..(x + 4).min(w) {
                for (total, channel) in sum.iter_mut().zip(pixels[row * w + col]) {
                    *total += u32::from(channel);
                }
                count += 1;
            }
        }
        let background = sum.map(|v| ((v + count / 2) / count) as u8);
        let contrast = (difference(&pixels[fg], &background) as f32).sqrt();
        // The default tolerance of 60 suppresses small sensor variations.
        // Keep the foreground sample opaque even for subtle differences.
        let t = f32::from(tolerance);
        let upper = if fg == bg || contrast < 8. {
            0.
        } else {
            (10. + t * 0.5).min(contrast)
        };
        let lower = (t * 0.15).min(upper * 0.5);
        Solid {
            background,
            lower,
            upper,
        }
    }

    fn cost(&self, seed: usize) -> Vec<u32> {
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        let width = self.grid.width() as usize;
        let mut cost = vec![u32::MAX; pixels.len()];
        cost[seed] = 0;
        let mut queue = BinaryHeap::from([Reverse((0_u32, seed))]);
        while let Some(Reverse((d, i))) = queue.pop() {
            if d != cost[i] {
                continue;
            }
            let mut visit = |j: usize| {
                let step = 8 + difference(&pixels[i], &pixels[j]);
                let next = d.saturating_add(step);
                if next < cost[j] {
                    cost[j] = next;
                    queue.push(Reverse((next, j)));
                }
            };
            if i >= width {
                visit(i - width)
            }
            if i + width < pixels.len() {
                visit(i + width)
            }
            if !i.is_multiple_of(width) {
                visit(i - 1)
            }
            if !(i + 1).is_multiple_of(width) {
                visit(i + 1)
            }
        }
        // Allow disconnected areas with nearly identical colour, such as
        // the backdrop on both sides of a studio portrait.
        for (value, p) in cost.iter_mut().zip(pixels) {
            *value = (*value).min(4096 + 4 * difference(p, &pixels[seed]));
        }
        cost
    }

    // A single sample of a striped or checked background misses recurring
    // colours. Look for up to four common tones in a 13x13 patch of the
    // bounded guide grid. Exclude colours which favour the subject marker.
    fn pattern(&self, fg: usize, bg: usize) -> Vec<[u8; 3]> {
        let w = self.grid.width() as usize;
        let h = self.grid.height() as usize;
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        let (x, y) = (bg % w, bg / w);
        let mut samples = Vec::new();
        for b in y.saturating_sub(6)..(y + 7).min(h) {
            for a in x.saturating_sub(6)..(x + 7).min(w) {
                let p = pixels[b * w + a];
                if difference(&p, &pixels[fg]) > difference(&p, &pixels[bg])
                    && difference(&p, &pixels[fg]) > 48 * 48
                {
                    samples.push(p);
                }
            }
        }
        let mut tones = vec![];
        for _ in 0..4 {
            let best = samples
                .iter()
                .map(|p| {
                    let count = samples
                        .iter()
                        .filter(|q| difference(p, q) < 24 * 24)
                        .count();
                    (count, *p)
                })
                .max();
            let Some((count, p)) = best else { break };
            if count < 12 {
                break;
            }
            tones.push(p);
            samples.retain(|q| difference(q, &p) > 32 * 32);
        }
        // Preserve the standard result for flat or undersampled patches.
        if tones.len() < 2 {
            tones.clear();
        }
        tones
    }

    fn segment(
        &self,
        subject: [f32; 2],
        background: [f32; 2],
        feather: u8,
        tones: &[[u8; 3]],
    ) -> Vec<u8> {
        let fg = self.index(subject);
        let bg = self.index(background);
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        if fg == bg || pixels.iter().all(|p| difference(p, &pixels[fg]) < 64) {
            return vec![0; pixels.len()];
        }
        let positive = self.cost(fg);
        let mut negative = self.cost(bg);
        // Provide a short path back to the sampled background for repeated
        // colours separated by strong edges, including gaps between strands.
        for (value, p) in negative.iter_mut().zip(pixels) {
            for tone in tones {
                *value = (*value).min(512 + 4 * difference(p, tone));
            }
        }
        let softness = 0.04 + 0.0096 * f32::from(feather);
        positive
            .into_iter()
            .zip(negative)
            .map(|(a, b)| {
                let (a, b) = (a as f32, b as f32);
                let confidence = (b - a) / (a + b).max(1.);
                let t = (0.5 + 0.5 * confidence / softness).clamp(0., 1.);
                (255. * t * t * (3. - 2. * t)).round() as u8
            })
            .collect()
    }

    pub fn select(
        &self,
        subject: [f32; 2],
        background: [f32; 2],
        feather: u8,
        refine: bool,
        pattern: bool,
    ) -> Selection {
        let tones = if refine && pattern {
            self.pattern(self.index(subject), self.index(background))
        } else {
            Vec::new()
        };
        let alpha = self.segment(subject, background, feather, &tones);
        let edges = if refine {
            self.edges(&alpha)
        } else {
            Vec::new()
        };
        Selection {
            alpha,
            edges,
            tones,
        }
    }

    pub(super) fn matte_edges(&self, plane: &image::GrayImage) -> MatteEdges<'_> {
        let mask = imageops::resize(
            plane,
            self.grid.width(),
            self.grid.height(),
            imageops::Triangle,
        );
        // edges() leaves a cell inactive unless both sides of the edge
        // have at least three confident samples within four grid cells.
        MatteEdges {
            guide: self,
            edges: self.edges(mask.as_raw()),
        }
    }

    fn edges(&self, mask: &[u8]) -> Vec<Edge> {
        let w = self.grid.width() as usize;
        let h = self.grid.height() as usize;
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        // Estimate foreground and background only from confident neighbours.
        // Avoid crossing low-contrast boundaries where noise dominates.
        let mut edges = vec![Edge::default(); mask.len()];
        for (i, edge) in edges.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let (left, right) = (x.saturating_sub(4), (x + 5).min(w));
            let (top, bottom) = (y.saturating_sub(4), (y + 5).min(h));
            let mut sums = [[0u32; 3]; 2];
            let mut counts = [0u32; 2];
            for row in top..bottom {
                for j in row * w + left..row * w + right {
                    let k = match mask[j] {
                        0..=12 => 0,
                        243.. => 1,
                        _ => continue,
                    };
                    counts[k] += 1;
                    for (v, c) in sums[k].iter_mut().zip(pixels[j]) {
                        *v += u32::from(c);
                    }
                }
            }
            if counts.iter().any(|&n| n < 3) {
                continue;
            }
            let [background, foreground] =
                std::array::from_fn(|k| sums[k].map(|s| ((s + counts[k] / 2) / counts[k]) as u8));
            if difference(&foreground, &background) >= 48 * 48 {
                *edge = Edge {
                    foreground,
                    background,
                };
            }
        }
        edges
    }

    pub fn sample(&self, selection: &Selection, x: f32, y: f32, pixel: &[u8; 3]) -> f32 {
        let base = self.weight(&selection.alpha, x, y, pixel);
        if selection.edges.is_empty() {
            return base;
        }
        let mut edge = selection.edges[self.index([x, y])];
        // At a transition, the average of two background colours may not
        // exist in the photo. Use the closest sampled tone only if the local
        // estimate supports it and the edge retains enough contrast.
        if edge.background != edge.foreground && !selection.tones.is_empty() {
            if let Some(tone) = selection.tones.iter().min_by_key(|t| difference(pixel, t)) {
                if difference(&edge.background, tone) < 96 * 96
                    && difference(&edge.foreground, tone) >= 48 * 48
                {
                    edge.background = *tone;
                }
            }
        }
        edge.refine(pixel, base)
    }

    // Joint interpolation respects edges in the full-resolution image.
    fn weight(&self, mask: &[u8], x: f32, y: f32, pixel: &[u8; 3]) -> f32 {
        let w = self.grid.width() as usize;
        let h = self.grid.height() as usize;
        let u = (self.scale[0] * x - 0.5).clamp(0., (w - 1) as f32);
        let v = (self.scale[1] * y - 0.5).clamp(0., (h - 1) as f32);
        let (col, row) = (u as usize, v as usize);
        let first = row * w + col;
        let right = (col + 1).min(w - 1);
        let below = (row + 1).min(h - 1) * w;
        let ids = [first, row * w + right, below + col, below + right];
        if ids.iter().all(|&i| mask[i] == mask[first]) {
            return f32::from(mask[first]) / 255.;
        }
        let (dx, dy) = (u - col as f32, v - row as f32);
        let spatial = [
            (1. - dx) * (1. - dy),
            dx * (1. - dy),
            (1. - dx) * dy,
            dx * dy,
        ];
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        let (mut total, mut sum) = (0., 0.);
        for (i, s) in ids.into_iter().zip(spatial) {
            let weight = s / (400. + difference(pixel, &pixels[i]) as f32);
            total += weight;
            sum += weight * f32::from(mask[i]);
        }
        sum / (255. * total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn solid_key_preserves_isolated_strands_and_rejects_noise() {
        let img = RgbImage::from_fn(2048, 128, |x, y| {
            if x < 900 || x == 1250 {
                Rgb([115, 90, 70])
            } else {
                Rgb([70 + (x % 5) as u8, 70 + (y % 5) as u8, 72])
            }
        });
        let guide = Guide::new(&img);
        let key = guide.solid([300., 64.], [2048., 128.], 60);
        assert_eq!(key.sample(&img[(1250, 60)].0), 1.);
        assert_eq!(key.sample(&img[(1249, 60)].0), 0.);
        let mid = key.sample(&[96, 72, 72]);
        assert!(mid > 0.3 && mid < 0.7);
        assert!(
            guide
                .solid([300., 64.], [2048., 128.], 20)
                .sample(&[96, 72, 72])
                > mid
        );
        assert_eq!(
            guide
                .solid([2048., 128.], [2048., 128.], 20)
                .sample(&[255; 3]),
            0.
        );
    }

    #[test]
    fn subject_follows_edges_and_leaves_disconnected_background_alone() {
        let photo = RgbImage::from_fn(1200, 800, |x, y| {
            if (450..750).contains(&x) {
                Rgb([140 + (y / 10) as u8, 83, 55])
            } else {
                Rgb([55, 100, 200])
            }
        });
        let guide = Guide::new(&photo);
        let mask = guide.segment([600., 400.], [100., 400.], 50, &[]);
        let at = |x, y| guide.weight(&mask, x as f32 + 0.5, y as f32 + 0.5, &photo[(x, y)].0);
        for y in [0, 399, 799] {
            for x in [0, 100, 445, 755, 1199] {
                assert!(at(x, y) < 0.05, "{x} {y}")
            }
            for x in [455, 600, 745] {
                assert!(at(x, y) > 0.95, "{x} {y}")
            }
        }
    }

    #[test]
    fn fine_edges_recover_single_pixel_strands_and_gaps() {
        let img = RgbImage::from_fn(4096, 256, |x, y| {
            let inside = if y == 120 {
                x < 2060
            } else if y == 134 {
                x < 2036
            } else {
                x < 2048
            };
            Rgb(if inside {
                [52, 35, 24]
            } else {
                [232, 215, 204]
            })
        });
        let g = Guide::new(&img);
        let sample = |refine| {
            let s = g.select([100., 120.], [3800., 120.], 60, refine, false);
            let at = |x, y| g.sample(&s, x as f32 + 0.5, y as f32 + 0.5, &img[(x, y)].0);
            [at(2057, 120), at(2038, 134), at(2057, 121), at(2038, 135)]
        };
        let plain = sample(false);
        assert!(plain[0] < 0.1 && plain[1] > 0.9, "{plain:?}");
        let fine = sample(true);
        assert!(
            fine[0] > 0.9 && fine[1] < 0.1 && fine[2] < 0.1 && fine[3] > 0.9,
            "{fine:?}"
        );
    }

    #[test]
    fn edge_refinement_preserves_mixed_pixels_and_unrelated_colours() {
        let edge = Edge {
            foreground: [40; 3],
            background: [220; 3],
        };
        assert!((edge.refine(&[130; 3], 1.) - 0.5).abs() < 0.001);
        assert_eq!(edge.refine(&[255, 0, 0], 0.25), 0.25);
        assert_eq!(Edge::default().refine(&[1; 3], 0.7), 0.7);
        let guide = Guide::new(&RgbImage::from_fn(31, 13, |x, _| {
            Rgb([100 + (x % 5) as u8; 3])
        }));
        let edges = guide.edges(
            &(0..31 * 13)
                .map(|i| if i % 31 > 14 { 255 } else { 0 })
                .collect::<Vec<_>>(),
        );
        assert!(edges.iter().all(|edge| edge.foreground == edge.background));
    }

    #[test]
    fn fine_strands_on_patterned_backgrounds() {
        // Known opacity on a wavy edge with a series of narrow diagonal
        // strands. Compare the same geometry at preview and delivery sizes.
        for scale in [1, 2, 4, 8] {
            for pattern in 0..6 {
                let (w, h) = (512 * scale, 96 * scale);
                let width = scale as f32;
                let center = w / 2;
                let fg = [45., 32., 20.];
                let alpha = |x: u32, y: u32| {
                    let u = (x as f32 - center as f32 + 0.5) / width;
                    let v = (y as f32 + 0.5) / width;
                    let hair = (0.105 + 0.5 / width
                        - ((v - 0.4 * u + 1.2 * (v * 0.3).sin()).rem_euclid(3.) - 1.5).abs())
                        * width;
                    let body = (0.5 - (u - 0.7 * (v * 0.6).sin()) * width).clamp(0., 1.);
                    body.max(hair.clamp(0., 1.) * (3. - u).clamp(0., 1.))
                };
                let photo = RgbImage::from_fn(w, h, |x, y| {
                    let a = alpha(x, y);
                    let base = [220., 209., 194.];
                    let tile = (x / (3 * scale) + y / (3 * scale)) % 2;
                    let bg = match pattern {
                        1 if tile == 0 => [181., 170., 155.],
                        2 if tile == 0 => [141., 130., 115.],
                        3 if tile == 0 => [100., 169., 227.],
                        4 => [85., 72., 60.],
                        5 => {
                            let t = ((x as f32 + y as f32) * 0.21).cos() * 25.;
                            base.map(|z| z + t)
                        }
                        _ => base,
                    };
                    Rgb(std::array::from_fn(|i| {
                        (a * fg[i] + (1. - a) * bg[i]).round() as u8
                    }))
                });
                let guide = Guide::new(&photo);
                let error = |patterned| {
                    let mask = guide.select(
                        [w as f32 * 0.25, h as f32 / 2.],
                        [w as f32 * 0.75, h as f32 / 2.],
                        40,
                        true,
                        patterned,
                    );
                    let mut sum = 0.;
                    for x in center - 4 * scale..center + 4 * scale {
                        for y in 0..h {
                            let observed = guide.sample(
                                &mask,
                                x as f32 + 0.5,
                                y as f32 + 0.5,
                                &photo[(x, y)].0,
                            );
                            sum += (alpha(x, y) - observed).abs();
                        }
                    }
                    sum / (8 * scale * h) as f32
                };
                let base = error(false);
                let adjusted = error(true);
                eprintln!("width={w} pattern={pattern} standard={base:.4} patterned={adjusted:.4}");
                match pattern {
                    0 | 4 => assert_eq!(base, adjusted, "Flat backgrounds must be unchanged"),
                    1..=3 => assert!(adjusted < 0.04 && adjusted < base * 0.25),
                    // Continuous texture has no fixed palette. The sampled version
                    // can lose some detail at the smallest resolution.
                    _ => assert!(adjusted < 0.04),
                }
            }
        }
    }

    #[test]
    fn flat_areas_and_collapsed_markers_cannot_identify_a_subject() {
        let photo = RgbImage::from_pixel(320, 200, Rgb([110, 110, 110]));
        let guide = Guide::new(&photo);
        assert!(guide
            .segment([30., 40.], [220., 130.], 60, &[])
            .iter()
            .all(|p| *p == 0));
        let photo = RgbImage::from_fn(1, 200, |_, y| Rgb([y as u8; 3]));
        let guide = Guide::new(&photo);
        assert!(guide
            .segment([0., 40.], [0.9, 40.], 10, &[])
            .iter()
            .all(|p| *p == 0));
    }
}
