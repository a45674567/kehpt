//! Luminance sharpening at the rendered pixel scale. Keep only the rows
//! needed for the current Gaussian window, even on a full-resolution RAW.
use std::collections::VecDeque;

pub const KEYS: [&str; 4] = [
    "sharpen",
    "sharpen_radius",
    "sharpen_detail",
    "sharpen_masking",
];

const SCALE: u32 = 4096;

// Quantise symmetric coefficients with an exact unit sum. Even a solid
// white image fits in a u32 accumulator after both passes (255 * 4096²).
fn kernel(radius: f64) -> Vec<u32> {
    let r = (3. * radius).ceil() as usize;
    let weights: Vec<_> = (0..=2 * r)
        .map(|i| {
            let x = i.abs_diff(r) as f64 / radius;
            (-0.5 * x * x).exp()
        })
        .collect();
    let scale = f64::from(SCALE) / weights.iter().sum::<f64>();
    let mut taps: Vec<_> = weights.iter().map(|w| (w * scale).round() as u32).collect();
    taps[r] = SCALE - (taps.iter().sum::<u32>() - taps[r]);
    taps
}

struct Row {
    luma: Vec<u8>,
    horizontal: Vec<u32>,
}

impl Row {
    fn new(width: usize, r: usize) -> Self {
        Self {
            luma: vec![0; width + 2 * r],
            horizontal: vec![0; width],
        }
    }

    fn read(&mut self, src: &[u8], taps: &[u32]) {
        let r = taps.len() / 2;
        let w = self.horizontal.len();
        let (left, rest) = self.luma.split_at_mut(r);
        let (line, right) = rest.split_at_mut(w);
        for (dst, p) in line.iter_mut().zip(src.chunks_exact(3)) {
            *dst = ((54 * u16::from(p[0]) + 183 * u16::from(p[1]) + 19 * u16::from(p[2]) + 128)
                >> 8) as u8;
        }
        left.fill(line[0]);
        right.fill(line[w - 1]);
        self.horizontal.fill(0);
        for (start, &weight) in taps.iter().enumerate() {
            for (sum, &l) in self.horizontal.iter_mut().zip(&self.luma[start..]) {
                *sum += weight * u32::from(l);
            }
        }
    }
}

/// Amount 0–150, radius 0.5–3 px, detail and masking 0–100.
/// The optional edge mask uses a Sobel gradient, so isolated sensor noise
/// gets much less gain than the outline of an eye or a building.
pub fn apply(rgb: &mut [u8], width: usize, amount: f32, radius: f64, detail: f32, masking: f32) {
    if amount == 0. || rgb.is_empty() || width == 0 {
        return;
    }
    assert!((0.5..=3.).contains(&radius));
    assert!(width <= rgb.len() / 3 && rgb.len() % (width * 3) == 0);
    let stride = width * 3;
    let height = rgb.len() / stride;
    let taps = kernel(radius);
    let r = taps.len() / 2;
    let mut window = VecDeque::with_capacity(taps.len());
    for i in 0..taps.len() {
        let mut row = Row::new(width, r);
        let y = i.saturating_sub(r).min(height - 1);
        row.read(&rgb[y * stride..], &taps);
        window.push_back(row);
    }
    let mut blurred = vec![0u32; width];
    let gain = amount * 0.01;
    let fine_gain = detail * 0.01;
    let threshold = (masking * 0.5).powi(2);
    for y in 0..height {
        if y > 0 {
            // Read ahead before writing the current output. Never sample
            // pixels that already received sharpening.
            let mut row = window.pop_front().unwrap();
            let next = (y + r).min(height - 1);
            row.read(&rgb[next * stride..], &taps);
            window.push_back(row);
        }
        blurred.fill(0);
        for (row, weight) in window.iter().zip(&taps) {
            for (sum, h) in blurred.iter_mut().zip(&row.horizontal) {
                *sum += weight * h;
            }
        }
        let above = &window[r - 1].luma;
        let here = &window[r].luma;
        let below = &window[r + 1].luma;
        for (i, p) in rgb[y * stride..(y + 1) * stride]
            .chunks_exact_mut(3)
            .enumerate()
        {
            let x = i + r;
            let center = f32::from(here[x]);
            let mean = blurred[i] as f32 / (SCALE * SCALE) as f32;
            let cross = f32::from(here[x - 1])
                + f32::from(here[x + 1])
                + f32::from(above[x])
                + f32::from(below[x]);
            let fine = center - 0.25 * cross;
            let mut signal = (center - mean) * 0.8 + fine * fine_gain * 0.5;
            if threshold > 0. {
                let horizontal = |line: &[u8]| f32::from(line[x + 1]) - f32::from(line[x - 1]);
                let vertical = |i: usize| f32::from(below[i]) - f32::from(above[i]);
                let dx = horizontal(above) + 2. * horizontal(here) + horizontal(below);
                let dy = vertical(x - 1) + 2. * vertical(x) + vertical(x + 1);
                let energy = (dx * dx + dy * dy) / 16.;
                signal *= energy / (energy + threshold);
            }
            // Roll off high contrast edges to limit halos. A common RGB
            // offset within channel headroom avoids clipping colour fringes.
            let delta = gain * signal / (1. + (signal / 24.).powi(2));
            let low = p[0].min(p[1]).min(p[2]);
            let high = p[0].max(p[1]).max(p[2]);
            let change = (delta.round() as i16).clamp(-i16::from(low), 255 - i16::from(high));
            for c in p {
                *c = (i16::from(*c) + change) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_solid_colours_survive_all_radii_and_small_frames() {
        for n in 5..=30 {
            let radius = f64::from(n) / 10.;
            let taps = kernel(radius);
            assert_eq!(taps.iter().sum::<u32>(), SCALE);
            assert!(taps.iter().eq(taps.iter().rev()));
            for (w, h) in [(1, 1), (1, 11), (6, 2), (17, 29)] {
                for color in [[255, 255, 255], [13, 44, 109], [0, 0, 0]] {
                    let mut pixels = color.repeat(w * h);
                    apply(&mut pixels, w, 150., radius, 100., 0.);
                    assert_eq!(pixels, color.repeat(w * h));
                }
            }
        }
    }

    #[test]
    fn edge_mask_spares_isolated_noise_and_preserves_colour_differences() {
        let mut src = [70, 90, 105].repeat(31 * 13);
        for row in src.chunks_exact_mut(31 * 3) {
            for v in &mut row[18 * 3..] {
                *v += 55;
            }
        }
        let spot = (31 * 6 + 5) * 3;
        for v in &mut src[spot..spot + 3] {
            *v += 7;
        }
        let run = |a, r, d, m| {
            let mut out = src.clone();
            apply(&mut out, 31, a, r, d, m);
            out
        };
        assert_eq!(run(0., 1.4, 90., 30.), src);
        let masked = run(100., 1., 25., 90.);
        assert_eq!(masked[spot], src[spot]);
        assert!(masked[17 * 3] < src[17 * 3] && masked[18 * 3] > src[18 * 3]);
        assert!(run(100., 1., 25., 0.)[spot] > src[spot]);
        assert!(run(100., 1., 100., 0.)[spot] > run(100., 1., 0., 0.)[spot]);
        assert_ne!(run(100., 0.5, 25., 0.), run(100., 3., 25., 0.));
        for p in masked.chunks_exact(3) {
            assert_eq!(p[1] - p[0], 20);
            assert_eq!(p[2] - p[1], 15);
        }
    }

    #[test]
    fn row_window_matches_transposed_processing_without_directional_artifacts() {
        let (w, h) = (23, 16);
        let pattern = |x: usize, y: usize| [(30 + (x * 5 + y * 17) % 180) as u8; 3];
        let mut a: Vec<_> = (0..w * h).flat_map(|i| pattern(i % w, i / w)).collect();
        let mut b: Vec<_> = (0..w * h).flat_map(|i| pattern(i / h, i % h)).collect();
        apply(&mut a, w, 130., 2.3, 70., 24.);
        apply(&mut b, h, 130., 2.3, 70., 24.);
        for i in 0..w * h {
            assert_eq!(a[i * 3], b[(i % w * h + i / w) * 3]);
        }
    }
}
