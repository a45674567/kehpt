//! Guided foreground selection. Shortest paths from both markers favour
//! nearby pixels reached without crossing a strong colour edge. The working
//! grid stays small even for full-size RAW delivery.
use image::{imageops, RgbImage};
use std::{cmp::Reverse, collections::BinaryHeap};

pub struct Guide {
    grid: RgbImage,
    scale: [f32; 2],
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

    pub fn segment(&self, subject: [f32; 2], background: [f32; 2], feather: u8) -> Vec<u8> {
        let fg = self.index(subject);
        let bg = self.index(background);
        let pixels = self.grid.as_raw().as_chunks::<3>().0;
        if fg == bg || pixels.iter().all(|p| difference(p, &pixels[fg]) < 64) {
            return vec![0; pixels.len()];
        }
        let positive = self.cost(fg);
        let negative = self.cost(bg);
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

    // Joint interpolation respects edges in the full-resolution image.
    pub fn weight(&self, mask: &[u8], x: f32, y: f32, pixel: &[u8; 3]) -> f32 {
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
    fn subject_follows_edges_and_leaves_disconnected_background_alone() {
        let photo = RgbImage::from_fn(1200, 800, |x, y| {
            if (450..750).contains(&x) {
                Rgb([140 + (y / 10) as u8, 83, 55])
            } else {
                Rgb([55, 100, 200])
            }
        });
        let guide = Guide::new(&photo);
        let mask = guide.segment([600., 400.], [100., 400.], 50);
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
    fn flat_areas_and_collapsed_markers_cannot_identify_a_subject() {
        let photo = RgbImage::from_pixel(320, 200, Rgb([110, 110, 110]));
        let guide = Guide::new(&photo);
        assert!(guide
            .segment([30., 40.], [220., 130.], 60)
            .iter()
            .all(|p| *p == 0));
        let photo = RgbImage::from_fn(1, 200, |_, y| Rgb([y as u8; 3]));
        let guide = Guide::new(&photo);
        assert!(guide
            .segment([0., 40.], [0.9, 40.], 10)
            .iter()
            .all(|p| *p == 0));
    }
}
