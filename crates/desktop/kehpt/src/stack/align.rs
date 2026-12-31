//! Integer registration for a small tripod bump or handheld drift. Correlating
//! gradient directions keeps a change in shutter speed from counting as motion.
mod breathing;
use super::luma;
pub(super) use breathing::Warp;
use image::Rgb32FImage;

type Offset = (i32, i32);

// Only materialise the reduced levels. Two pyramids take less memory than a
// single full-resolution RGB float copy, independent of the number of frames.
struct Level {
    width: i32,
    height: i32,
    values: Vec<f32>,
}

impl Level {
    fn half(w: i32, h: i32, read: impl Fn(i32, i32) -> f32) -> Self {
        let (width, height) = (w / 2, h / 2);
        let mut values = Vec::with_capacity(width as usize * height as usize);
        for j in 0..height {
            let y = 2 * j;
            for i in 0..width {
                let x = 2 * i;
                values.push(
                    (read(x, y) + read(x + 1, y) + read(x, y + 1) + read(x + 1, y + 1)) * 0.25,
                );
            }
        }
        Self {
            width,
            height,
            values,
        }
    }

    fn at(&self, x: i32, y: i32) -> f32 {
        self.values[y as usize * self.width as usize + x as usize]
    }
}

fn brightness(image: &Rgb32FImage, x: i32, y: i32) -> f32 {
    // Compress the highlights before averaging so a clipped window or lamp
    // cannot dominate the score.
    luma(image.get_pixel(x as u32, y as u32).0).min(1.).sqrt()
}

pub(super) struct Pyramid<'a> {
    image: &'a Rgb32FImage,
    levels: Vec<Level>,
    limit: i32,
}

impl<'a> Pyramid<'a> {
    pub(super) fn new(image: &'a Rgb32FImage) -> Self {
        let w = image.width() as i32;
        let h = image.height() as i32;
        let limit = (w.min(h) / 8).min(64);
        let mut levels: Vec<Level> = Vec::new();
        while limit >> levels.len() > 6 {
            let next = match levels.last() {
                Some(level) => Level::half(level.width, level.height, |x, y| level.at(x, y)),
                None => Level::half(w, h, |x, y| brightness(image, x, y)),
            };
            levels.push(next);
        }
        Self {
            image,
            levels,
            limit,
        }
    }

    pub(super) fn offset(&self, other: &Self) -> Option<Offset> {
        if self.limit < 2 {
            return None;
        }
        let mut shift = None;
        for (i, (a, b)) in self.levels.iter().zip(&other.levels).enumerate().rev() {
            shift = search(
                (a.width, a.height),
                self.limit >> (i + 1),
                shift,
                |x, y| a.at(x, y),
                |x, y| b.at(x, y),
            );
        }
        search(
            (self.image.width() as i32, self.image.height() as i32),
            self.limit,
            shift,
            |x, y| brightness(self.image, x, y),
            |x, y| brightness(other.image, x, y),
        )
    }
}

fn gradient(read: &impl Fn(i32, i32) -> f32, x: i32, y: i32) -> (f32, f32) {
    let centre = read(x, y);
    let (dx, dy) = (read(x + 1, y) - centre, read(x, y + 1) - centre);
    // Bound the influence of strong edges and attenuate sensor noise.
    let scale = (dx * dx + dy * dy + 0.0004).sqrt().recip();
    (dx * scale, dy * scale)
}

fn search(
    (w, h): Offset,
    limit: i32,
    coarse: Option<Offset>,
    reference: impl Fn(i32, i32) -> f32,
    candidate: impl Fn(i32, i32) -> f32,
) -> Option<Offset> {
    let mut samples = Vec::new();
    let mut power = 0.;
    // Fixed overlap for every candidate. Stagger the grid to avoid aliasing
    // regular patterns such as window blinds.
    let step = (w.max(h) / 120).max(1) as usize;
    for (row, y) in (limit..h - limit - 1).step_by(step).enumerate() {
        let start = limit + ((row * 7) % step) as i32;
        for x in (start..w - limit - 1).step_by(step) {
            let (gx, gy) = gradient(&reference, x, y);
            power += gx * gx + gy * gy;
            samples.push((x, y, gx, gy));
        }
    }
    if power < 1. {
        return None;
    }
    let score = |(dx, dy): Offset| {
        let (mut dot, mut norm) = (0., 0.);
        for &(x, y, gx, gy) in &samples {
            let (tx, ty) = gradient(&candidate, x + dx, y + dy);
            dot += tx * gx + ty * gy;
            norm += tx * tx + ty * ty;
        }
        dot / (power * norm.max(1.)).sqrt()
    };
    let zero = score((0, 0));
    if zero > 0.9999 {
        return Some((0, 0));
    }
    let mut best = (0, 0);
    let mut high = zero;
    let (cx, cy, r) = coarse.map_or((0, 0, limit), |(x, y)| (2 * x, 2 * y, 2));
    for dy in (cy - r).max(-limit)..=(cy + r).min(limit) {
        for dx in (cx - r).max(-limit)..=(cx + r).min(limit) {
            let value = score((dx, dy));
            if value > high + 1e-5
                || ((value - high).abs() <= 1e-5
                    && dx * dx + dy * dy < best.0 * best.0 + best.1 * best.1)
            {
                high = value;
                best = (dx, dy);
            }
        }
    }
    if high < 0.24
        || best.0.abs() == limit
        || best.1.abs() == limit
        || (best != (0, 0) && high - zero < 0.025)
    {
        None
    } else {
        Some(best)
    }
}
