//! Adapted from LightCraft 1d18535 and its craft-libs b2d2a1e dependency.
//! Copyright (c) 2026 ArtCraft Team and the LightCraft contributors
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors
//! MIT license. See LICENSES-THIRD-PARTY.md for notices and modifications.

#[inline]
fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Vignette (post-crop) parameters.
#[derive(Clone, Copy, Debug)]
pub struct Vig {
    pub amount: f32,
    pub start: f32,
    pub width: f32,
    pub aspect_mix: f32,
    pub power: f32,
    pub highlights: f32,
}

/// A vignette's falloff over the summed per-axis terms, with the band edges raised to the power once.
#[derive(Clone, Copy, Debug)]
struct VigFalloff {
    power: f32,
    kx: f32,
    ky: f32,
    start: f32,
    end: f32,
    s0: f32,
    s1: f32,
}

impl VigFalloff {
    fn new(v: &Vig, aspect: f32) -> Self {
        let sx = 1.0 + (aspect - 1.0) * v.aspect_mix;
        let sy = 1.0 + (1.0 / aspect - 1.0) * v.aspect_mix;
        let m = sx.max(sy);
        let end = v.start + v.width;
        Self {
            power: v.power,
            kx: sx.max(1.0) / m,
            ky: sy.max(1.0) / m,
            start: v.start,
            end,
            s0: term(v.start, v.power),
            s1: term(end, v.power),
        }
    }

    /// One axis's share of the distance for a normalised coordinate `c` in -1..1 (`horizontal` picks the axis).
    fn axis(&self, c: f32, horizontal: bool) -> f32 {
        term(
            (c * if horizontal { self.kx } else { self.ky }).abs(),
            self.power,
        )
    }

    /// The vignette strength 0..1 from the summed axis terms.
    fn falloff(&self, s: f32) -> f32 {
        if s <= self.s0 {
            0.0
        } else if s >= self.s1 {
            1.0
        } else {
            let dist = if self.power == 2.0 {
                s.sqrt()
            } else {
                s.powf(1.0 / self.power)
            };
            smooth(self.start, self.end, dist)
        }
    }
}

/// `a` raised to the vignette power, for `a >= 0`.
#[inline]
fn term(a: f32, p: f32) -> f32 {
    if p == 2.0 {
        a * a
    } else {
        a.powf(p)
    }
}

/// Hash constants of [`grain_noise`] (shared with the GPU kernel).
pub const GRAIN_HASH: [u32; 4] = [0x8da6_b343, 0xd816_3841, 0xcb1a_b31f, 0x5bd1_e995];

/// Smooth value noise in `-1..1` at `(x, y)` for `seed`. Non-finite coordinates return `0.0`.
#[inline]
pub fn grain_noise(x: f32, y: f32, seed: u32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let h = |i: i32, j: i32| {
        let mut v = (i as u32).wrapping_mul(GRAIN_HASH[0])
            ^ (j as u32).wrapping_mul(GRAIN_HASH[1])
            ^ seed.wrapping_mul(GRAIN_HASH[2]);
        v ^= v >> 13;
        v = v.wrapping_mul(GRAIN_HASH[3]);
        v ^= v >> 15;
        (v & 0xffff) as f32 / 32768.0 - 1.0
    };
    let (i, j) = (x0 as i32, y0 as i32);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = h(i, j) + (h(i + 1, j) - h(i, j)) * u;
    let b = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * u;
    a + (b - a) * v
}

// Default quarter splits, adapted from ParametricCurve::new and ::at.
// Evaluate the same monotone 1024-sample curve, then resample for RGB8.
pub fn curve(amounts: [f32; 4]) -> [u8; 256] {
    let [low, darks, lights, high] = amounts;
    regional_curve([low, high], [0., darks, lights, 0.], DEFAULT_SPLITS)
}

pub const DEFAULT_SPLITS: [u8; 3] = [25, 50, 75];

pub fn valid_splits([lo, mid, hi]: [u8; 3]) -> bool {
    0 < lo && lo < mid && mid < hi && hi < 100
}

/// Combine fixed Basic shadows/highlights with adjustable curve regions.
/// Preserve the original evaluation order for edits made before region
/// controls were added. Moving the splits only moves the four curve bands.
pub fn regional_curve(basic: [f32; 2], amounts: [f32; 4], splits: [u8; 3]) -> [u8; 256] {
    const PARAM_LUT: usize = 1024;
    let [a0, a1, a2, a3] = amounts;
    let [s0, s1, s2] = splits.map(|n| f32::from(n) / 100.);
    let regions = [
        (0.0, 0.25, basic[0]),
        (s0, s1, a1),
        (s1, s2, a2),
        (0.75, 1.0, basic[1]),
        (0.0, s0, a0),
        (s2, 1.0, a3),
    ];
    let mut lut = [0.0_f32; PARAM_LUT];
    let mut prev = 0.0_f32;
    for (i, entry) in lut.iter_mut().enumerate() {
        let x = i as f32 / (PARAM_LUT - 1) as f32;
        let mut d = 0.0_f32;
        for (a, b, amt) in regions {
            if amt == 0.0 {
                continue;
            }
            let (ctr, half) = ((a + b) / 2.0, (b - a) * 0.75 + 0.05);
            if half <= f32::EPSILON {
                continue;
            }
            let t = ((x - ctr) / half).clamp(-1.0, 1.0);
            d += (amt / 100.0) * 0.22 * (0.5 + 0.5 * (t * std::f32::consts::PI).cos());
        }
        let y = (x + d * 4.0 * x * (1.0 - x)).clamp(0.0, 1.0);
        prev = prev.max(y);
        *entry = prev;
    }

    std::array::from_fn(|index| {
        let at = (index as f32 / 255.0) * (PARAM_LUT - 1) as f32;
        let i = at.floor() as usize;
        let cur = lut[i];
        let next = lut.get(i + 1).copied().unwrap_or(cur);
        ((cur + (next - cur) * (at - i as f32)) * 255.0).round() as u8
    })
}

/// RGB8 adaptation of LightCraft's SDR HighlightPriority and ValueGrain stages.
pub struct Finish {
    pub lut: [u8; 256],
    linear: [f32; 256],
    vig: Vig,
    fall: VigFalloff,
    cols: Vec<f32>,
    height: usize,
    grain: f32,
    cell: f32,
    rough: f32,
}

impl Finish {
    pub fn new(width: usize, height: usize, controls: [f32; 12]) -> Self {
        Self::with_regions(width, height, controls, [0.; 2], DEFAULT_SPLITS)
    }

    pub fn with_regions(
        width: usize,
        height: usize,
        controls: [f32; 12],
        outer: [f32; 2],
        splits: [u8; 3],
    ) -> Self {
        let [shadows, darks, lights, highlights, amount, midpoint, feather, roundness, protect, grain, size, roughness] =
            controls;
        let r = roundness / 100.;
        let vig = Vig {
            amount: amount / 100.,
            start: 0.15 + midpoint / 100. * 0.95,
            width: 0.05 + feather / 100. * 1.1,
            aspect_mix: ((r + 1.0) / 2.0).clamp(0.0, 1.0),
            power: if r >= 0.0 { 2.0 } else { 2.0 + (-r) * 6.0 },
            highlights: protect / 100.,
        };
        let fall = VigFalloff::new(&vig, width as f32 / height as f32);
        let cols = (0..width)
            .map(|x| fall.axis((x as f32 + 0.5) / width as f32 * 2. - 1., true))
            .collect();
        let linear = std::array::from_fn(|i| {
            let c = i as f32 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        Self {
            lut: regional_curve(
                [shadows, highlights],
                [outer[0], darks, lights, outer[1]],
                splits,
            ),
            linear,
            vig,
            fall,
            cols,
            height,
            grain: grain / 100. * 0.13,
            cell: ((0.0006 + size / 100. * 0.0024) * width.max(height) as f32).max(0.6),
            rough: roughness / 100.,
        }
    }

    pub fn row(&self, y: usize, data: &mut [u8]) {
        self.graded_row(y, data, None);
    }

    pub fn graded_row(&self, y: usize, data: &mut [u8], grade: Option<&crate::grading::Grade>) {
        let v = &self.vig;
        let row = self
            .fall
            .axis((y as f32 + 0.5) / self.height as f32 * 2. - 1., false);
        for (x, pixel) in data.chunks_exact_mut(3).enumerate() {
            let rgb = [pixel[0], pixel[1], pixel[2]].map(|b| self.lut[b as usize]);
            let rgb = grade.map_or(rgb, |g| g.apply(rgb));
            let mut e = rgb.map(|b| b as f32 / 255.);
            if v.amount != 0. {
                let t = self.fall.falloff(self.cols[x] + row);
                if t > 0. {
                    let mut d = rgb.map(|b| self.linear[b as usize]);
                    if v.amount < 0.0 {
                        let lum = (0.2126 * d[0] + 0.7152 * d[1] + 0.0722 * d[2]).clamp(0., 1.);
                        let mut f = 1. + v.amount * t;
                        f += (1. - f) * v.highlights * smooth(0.4, 1., lum);
                        d = d.map(|c| c * f);
                    } else {
                        d = d.map(|c| c + (1. - c) * v.amount * t * 0.85);
                    }
                    e = d.map(|c| {
                        if c <= 0.0031308 {
                            12.92 * c
                        } else {
                            1.055 * c.powf(1. / 2.4) - 0.055
                        }
                    });
                }
            }
            if self.grain > 0. {
                const SEED: u32 = 7;
                let (gx, gy) = ((x as f32 + 0.5) / self.cell, (y as f32 + 0.5) / self.cell);
                let mut noise = grain_noise(gx, gy, SEED);
                noise = noise * (1. - self.rough * 0.5)
                    + grain_noise(gx * 2.3, gy * 2.3, SEED ^ 0x55) * self.rough * 0.7;
                let lum = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
                let k = self.grain * noise * (0.35 + 2.6 * lum * (1. - lum));
                e = e.map(|c| c + k);
            }
            pixel.copy_from_slice(&e.map(|c| (c * 255.).round() as u8));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curve_is_monotone_and_anchored() {
        assert_eq!(curve([0.; 4]), std::array::from_fn(|i| i as u8));
        for amounts in [[100., -100., 100., -100.], [-30., 55., -20., 10.]] {
            let lut = curve(amounts);
            assert!(lut.windows(2).all(|w| w[0] <= w[1]));
            assert_eq!((lut[0], lut[255]), (0, 255));
        }
        assert!(curve([65., 0., 0., 0.])[32] > 32);
        assert!(curve([0., 0., 0., -65.])[224] < 224);
    }
    #[test]
    fn regions_follow_their_boundaries_without_moving_the_basic_controls() {
        let basic = [55., -40.];
        let fixed = curve([55., 0., 0., -40.]);
        for splits in [[1, 2, 99], [12, 30, 60], [30, 70, 80], [97, 98, 99]] {
            assert!(valid_splits(splits));
            assert_eq!(regional_curve(basic, [0.; 4], splits), fixed);
            let mixed = regional_curve(basic, [-80., 10., -20., 55.], splits);
            assert!(mixed.is_sorted());
            assert_eq!((mixed[0], mixed[255]), (0, 255));
            assert_ne!(mixed, fixed);
        }
        let amounts = [0., 60., 0., 0.];
        let left = regional_curve([0.; 2], amounts, [5, 25, 75]);
        let right = regional_curve([0.; 2], amounts, [60, 80, 95]);
        assert!(left[40] > 40 && right[40] == 40);
        assert!(right[180] > 180 && left[180] == 180);
        let old = [25., -20., 10., 15.];
        let finish = Finish::new(
            1,
            1,
            [25., -20., 10., 15., 0., 50., 50., 0., 0., 0., 25., 50.],
        );
        // The default region positions retain the original four-band curve.
        assert_eq!(finish.lut, curve(old));
        for invalid in [[0, 50, 75], [10, 10, 90], [25, 80, 60], [30, 60, 100]] {
            assert!(!valid_splits(invalid));
        }
    }

    #[test]
    fn vignette_axes_match_direct_distance() {
        for (w, h) in [(61, 41), (41, 61)] {
            for roundness in [-100., -50., 0., 100.] {
                let f = Finish::new(
                    w,
                    h,
                    [0., 0., 0., 0., -50., 30., 50., roundness, 0., 0., 0., 0.],
                );
                let v = f.vig;
                for y in 0..h {
                    let b = (y as f32 + 0.5) / h as f32 * 2. - 1.;
                    for x in 0..w {
                        let a = (x as f32 + 0.5) / w as f32 * 2. - 1.;
                        let dist = ((a * f.fall.kx).abs().powf(v.power)
                            + (b * f.fall.ky).abs().powf(v.power))
                        .powf(1. / v.power);
                        let actual = f.fall.falloff(f.cols[x] + f.fall.axis(b, false));
                        assert!((actual - smooth(v.start, v.start + v.width, dist)).abs() < 1e-4);
                    }
                }
            }
        }
    }
    #[test]
    fn grain_is_repeatable_and_neutral() {
        let f = Finish::new(
            256,
            256,
            [0., 0., 0., 0., 0., 50., 50., 0., 0., 65., 25., 50.],
        );
        let mut a = [128; 768];
        let mut b = a;
        f.row(45, &mut a);
        f.row(45, &mut b);
        assert_eq!(a, b);
        assert!(a.iter().any(|&x| x != 128));
        assert!(a.chunks(3).all(|p| p[0] == p[1] && p[1] == p[2]));
        assert_eq!(grain_noise(f32::NAN, 0., 0), 0.);
    }
}
