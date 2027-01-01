//! Display-referred local contrast. Keep one byte per pixel for the source
//! and two rolling sets of column sums instead of several full-size blurs.

#[derive(Clone, Copy, Default)]
struct Moments {
    sum: u32,
    squares: u32,
}

impl Moments {
    fn add(&mut self, other: Self) {
        self.sum += other.sum;
        self.squares += other.squares;
    }

    fn remove(&mut self, other: Self) {
        self.sum -= other.sum;
        self.squares -= other.squares;
    }
}

impl From<u8> for Moments {
    fn from(v: u8) -> Self {
        let sum = u32::from(v);
        Self {
            sum,
            squares: sum * sum,
        }
    }
}

struct Window {
    radius: usize,
    columns: Vec<Moments>,
}

impl Window {
    fn new(width: usize, radius: usize) -> Self {
        // Even the largest square sum fits in u32 (241² × 255²).
        Self {
            radius: radius.min(120),
            columns: vec![Moments::default(); width],
        }
    }

    // Return the mean and variance at each x, clipping both axes at the
    // photo boundary. Rows are visited once in increasing y order.
    fn row(&mut self, source: &[u8], y: usize) -> impl Iterator<Item = (f32, f32)> + '_ {
        let r = self.radius;
        let w = self.columns.len();
        let h = source.len() / w;
        if y > r {
            let start = (y - r - 1) * w;
            for (column, &pixel) in self.columns.iter_mut().zip(&source[start..]) {
                column.remove(pixel.into());
            }
        }
        let first = if y == 0 { 0 } else { y + r };
        let end = (y + r + 1).min(h);
        for i in first..end {
            for (column, &pixel) in self.columns.iter_mut().zip(&source[i * w..]) {
                column.add(pixel.into());
            }
        }
        let height = end - y.saturating_sub(r);
        let mut window = Moments::default();
        for &column in self.columns.iter().take(r) {
            window.add(column);
        }
        (0..w).map(move |x| {
            if x > r {
                window.remove(self.columns[x - r - 1]);
            }
            if x + r < w {
                window.add(self.columns[x + r]);
            }
            let count = height * ((x + r + 1).min(w) - x.saturating_sub(r));
            let scale = 1. / count as f32;
            let mean = window.sum as f32 * scale;
            (mean, (window.squares as f32 * scale - mean * mean).max(0.))
        })
    }
}

// Attenuate strong boundaries such as a dark roof against sky. Include the
// centre residual so even a few bright pixels in a large window are protected.
fn detail(difference: f32, variance: f32, threshold: f32) -> f32 {
    let energy = (variance + 0.5 * difference * difference) / (threshold * threshold);
    difference / (1. + energy * energy)
}

/// Apply Texture and Clarity (−100 to 100) to packed 8-bit sRGB rows.
/// The two bands always read the same unmodified image.
pub fn apply(rgb: &mut [u8], width: usize, texture: f32, clarity: f32) {
    if (texture == 0. && clarity == 0.) || width == 0 || rgb.is_empty() {
        return;
    }
    let pixels = rgb.chunks_exact(3);
    assert!(pixels.remainder().is_empty() && pixels.len() % width == 0);
    let height = pixels.len() / width;
    let edge = width.max(height);
    let mut medium = Window::new(width, (edge / 640).clamp(2, 24));
    let mut broad = Window::new(width, (edge / 64).max(9));
    let mut luma: Vec<u8> = pixels
        .map(|p| {
            ((54 * u16::from(p[0]) + 183 * u16::from(p[1]) + 19 * u16::from(p[2]) + 128) >> 8) as u8
        })
        .collect();
    // Suppress pixel-scale noise with a separable [1 2 1] filter. Hold
    // the previous input row before replacing it in place.
    // A conventional blur leaks a hard boundary into the next window
    // one pixel early, before its variance can protect the edge. Taper
    // each neighbour's contribution from full at 32 to zero at 64.
    let blur = |a: u8, b: u8, c: u8| {
        let contribution = |sample: u8| {
            let d = i16::from(sample) - i16::from(b);
            d * (64 - d.abs()).clamp(0, 32)
        };
        ((128 * i32::from(b) + i32::from(contribution(a) + contribution(c)) + 64) >> 7) as u8
    };
    // Reflect at the border so a one-pixel pattern cannot leak into
    // the first or last row of the filtered image.
    for line in luma.chunks_exact_mut(width) {
        let mut prev = line[1.min(width - 1)];
        for x in 0..width {
            let here = line[x];
            line[x] = blur(prev, here, line.get(x + 1).copied().unwrap_or(prev));
            prev = here;
        }
    }
    let mut prev = luma
        .chunks_exact(width)
        .nth(1.min(height - 1))
        .unwrap()
        .to_vec();
    for y in 0..height {
        let next = (y + 1) * width;
        for x in 0..width {
            let here = luma[y * width + x];
            luma[y * width + x] = blur(
                prev[x],
                here,
                luma.get(next + x).copied().unwrap_or(prev[x]),
            );
            prev[x] = here;
        }
    }
    for (y, row) in rgb.chunks_exact_mut(3 * width).enumerate() {
        let bands = medium.row(&luma, y).zip(broad.row(&luma, y));
        for (x, (p, ((mid, local), (base, wide)))) in row.chunks_exact_mut(3).zip(bands).enumerate()
        {
            let fine = f32::from(luma[y * width + x]) - mid;
            let delta = texture * 0.01 * detail(fine, local, 20.)
                + clarity * 0.008 * detail(mid - base, wide.max(local), 22.);
            // A single offset within the available RGB headroom preserves
            // channel differences and never clips one channel independently.
            let lo = p[0].min(p[1]).min(p[2]);
            let hi = p[0].max(p[1]).max(p[2]);
            let change = (delta.round() as i16).clamp(-i16::from(lo), 255 - i16::from(hi));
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
    fn rolling_statistics_match_direct_samples_at_edges_and_on_thin_frames() {
        for (w, h) in [(1, 1), (1, 31), (37, 1), (31, 23), (6, 7)] {
            let source = (0..w * h).map(|i| (i * 179) as u8).collect::<Vec<_>>();
            for r in [2, 9, 120] {
                let mut rolling = Window::new(w, r);
                for y in 0..h {
                    for (x, (mean, var)) in rolling.row(&source, y).enumerate() {
                        let mut count = 0.;
                        let mut direct = Moments::default();
                        for j in y.saturating_sub(r)..(y + r + 1).min(h) {
                            for i in x.saturating_sub(r)..(x + r + 1).min(w) {
                                direct.add(source[j * w + i].into());
                                count += 1.;
                            }
                        }
                        let expected = direct.sum as f32 / count;
                        assert!((mean - expected).abs() < 0.001);
                        assert!(
                            (var - (direct.squares as f32 / count - expected * expected)).abs()
                                < 0.02
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn neutral_flat_pixel_noise_and_hard_boundaries_are_protected() {
        for (w, h) in [(1, 1), (1, 81), (79, 1), (255, 251)] {
            let mut flat = vec![255; w * h * 3];
            apply(&mut flat, w, 100., 100.);
            assert!(flat.iter().all(|&c| c == 255));
        }
        for f in [
            (|x| if x < 64 { 24u8 } else { 232 }) as fn(usize) -> u8,
            |x| if x % 2 == 0 { 114 } else { 142 },
        ] {
            let original: Vec<_> = (0..128).flat_map(|x| [f(x); 3]).collect();
            for amount in [0., 100., -100.] {
                let mut p = original.clone();
                apply(&mut p, 128, amount, amount);
                for (x, (&a, &b)) in p.iter().zip(&original).enumerate() {
                    assert!(a.abs_diff(b) <= 1, "at {} got {a} expected {b}", x / 3);
                }
            }
        }
    }

    #[test]
    fn sliders_target_separate_scales_without_shifting_colour() {
        // Sample the peaks of two sine waves far from either boundary.
        for period in [5, 24] {
            let original: Vec<_> = (0..240)
                .flat_map(|x| {
                    let c = (100. + 14. * (x as f32 * std::f32::consts::TAU / period as f32).cos())
                        .round() as u8;
                    [c, c + 12, c + 25]
                })
                .collect();
            for amount in [0., 100., -100.] {
                let mut p = original.clone();
                let mut q = original.clone();
                apply(&mut p, 240, amount, 0.);
                apply(&mut q, 240, 0., amount);
                if amount == 0. {
                    assert_eq!(p, original);
                    assert_eq!(q, original);
                    continue;
                }
                let delta = |pixels: &[u8]| {
                    (f32::from(pixels[360]) - f32::from(original[360])) * amount.signum()
                };
                let (active, other) = if period == 5 { (&p, &q) } else { (&q, &p) };
                assert!(delta(active) >= 5. && delta(other).abs() <= 2.);
                for c in active.chunks_exact(3) {
                    assert_eq!((c[1] - c[0], c[2] - c[0]), (12, 25));
                }
            }
        }
    }
}
