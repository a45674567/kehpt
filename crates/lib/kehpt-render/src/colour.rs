//! Adapted from LightCraft's colorops.rs (b752b5f) and craft-libs (b2d2a1e).
//! Copyright (c) 2026 ArtCraft Team and the LightCraft contributors
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors
//! MIT license. See LICENSES-THIRD-PARTY.md for notices and modifications.
//!
//! Kehpt works on display-referred sRGB. Use the direct linear sRGB ↔ Oklab
//! matrices and preserve the original RGB bytes on neutral operations.
use std::f32::consts::{PI, TAU};

fn linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(x: f32) -> u8 {
    let s = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (255. * s).round() as u8
}

fn lab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn rgb(light: f32, a: f32, b: f32) -> [u8; 3] {
    let l = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(encoded)
}

// HSV band centres projected into Oklab hue angles.
fn hue(degrees: f32) -> f32 {
    let h = degrees / 60.;
    let x = 1. - (h % 2. - 1.).abs();
    let colour = match h as u32 {
        0 => [1., x, 0.],
        1 => [x, 1., 0.],
        2 => [0., 1., x],
        3 => [0., x, 1.],
        4 => [x, 0., 1.],
        _ => [1., 0., x],
    };
    let [_, a, b] = lab(colour.map(linear));
    b.atan2(a).rem_euclid(TAU)
}

const HUES: [f32; 8] = [0., 30., 60., 120., 180., 225., 270., 315.];

static CENTRES: std::sync::LazyLock<[f32; 8]> = std::sync::LazyLock::new(|| HUES.map(hue));

/// Return the two mixer controls touched by a pre-mixer sRGB sample.
/// Below 0.01 Oklab chroma the hue is too sensitive to rounding and noise.
pub fn mixer_weights(pixel: [u8; 3]) -> Option<[(usize, f32); 2]> {
    let [_, a, b] = lab(pixel.map(|v| linear(f32::from(v) / 255.)));
    if a * a + b * b < 0.01 * 0.01 {
        return None;
    }
    let (left, right, t) = neighbours(&CENTRES, b.atan2(a));
    Some([(left, 1. - t), (right, t)])
}

// LightCraft raised-cosine weights. Only the two neighbours contribute.
fn neighbours(centres: &[f32; 8], angle: f32) -> (usize, usize, f32) {
    let mut h = angle.rem_euclid(TAU);
    if h < centres[0] {
        h += TAU
    }
    let left = centres.partition_point(|&centre| centre <= h) - 1;
    let right = (left + 1) % 8;
    let end = centres[right] + if right == 0 { TAU } else { 0. };
    let t = (h - centres[left]) / (end - centres[left]);
    (left, right, 0.5 - 0.5 * (t * PI).cos())
}

/// Eight independent brightness trims for a monochrome conversion.
/// The caller supplies the existing grey value so unchanged bands retain
/// the same rounding, contrast pivot and appearance as earlier versions.
pub struct Monochrome {
    bands: [f32; 8],
    centres: [f32; 8],
    decode: [f32; 256],
}

impl Monochrome {
    pub fn new(bands: [f32; 8]) -> Option<Self> {
        (bands != [0.; 8]).then(|| Self {
            bands: bands.map(|v| v.clamp(-100., 100.) / 100.),
            centres: HUES.map(hue),
            decode: std::array::from_fn(|i| linear(i as f32 / 255.)),
        })
    }

    pub fn apply(&self, pixel: [u8; 3], grey: u8) -> u8 {
        if pixel[0] == pixel[1] && pixel[1] == pixel[2] {
            return grey;
        }
        let [_, a, b] = lab(pixel.map(|c| self.decode[c as usize]));
        let (left, right, t) = neighbours(&self.centres, b.atan2(a));
        let trim = self.bands[left] * (1. - t) + self.bands[right] * t;
        let chroma = ((a * a + b * b).sqrt() / 0.12).min(1.);
        // Fade on near-neutrals and approach both endpoints smoothly.
        // For fixed hue and chroma the curve is increasing even at ±100.
        let y = f32::from(grey) / 255.;
        ((y + 0.9 * trim * chroma * y * (1. - y)) * 255.).round() as u8
    }
}

/// Match the stored adjustment names without accepting arbitrary suffixes.
pub fn mixer_slot(field: &str) -> Option<(usize, usize)> {
    let (component, colour) = field.split_once('_')?;
    let band = [
        "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
    ]
    .iter()
    .position(|&k| k == colour)?;
    let channel = ["hue", "saturation", "luminance"]
        .iter()
        .position(|&k| k == component)?;
    Some((band, channel))
}

/// Small enough to send to the GPU on each edit. The fourth component of
/// each band is its centre in Oklab radians, including the wrap to red.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerParams {
    pub bands: [[f32; 4]; 8],
    pub vibrance: f32,
    pub skin: f32,
}

impl MixerParams {
    pub fn new(vibrance: f32, bands: [[f32; 3]; 8]) -> Option<Self> {
        if vibrance == 0. && bands.iter().flatten().all(|&v| v == 0.) {
            return None;
        }
        static SKIN: std::sync::LazyLock<f32> = std::sync::LazyLock::new(|| hue(25.));
        Some(Self {
            bands: std::array::from_fn(|i| {
                let [h, s, l] = bands[i];
                [h * 0.005, s * 0.01, l * 0.0018, CENTRES[i]]
            }),
            vibrance: vibrance / 100.,
            skin: *SKIN,
        })
    }
}

pub struct Mixer {
    vibrance: f32,
    bands: [[f32; 3]; 8],
    centres: [f32; 8],
    skin: f32,
    decode: [f32; 256],
    mixing: bool,
}

impl Mixer {
    /// Hue, saturation and luminance per band, all controls in −100…100.
    /// Band order is red, orange, yellow, green, aqua, blue, purple, magenta.
    pub fn new(vibrance: f32, bands: [[f32; 3]; 8]) -> Option<Self> {
        let mixing = bands.iter().flatten().any(|&v| v != 0.);
        let params = MixerParams::new(vibrance, bands)?;
        Some(Self {
            vibrance: params.vibrance,
            bands: params.bands.map(|[h, s, l, _]| [h, s, l]),
            centres: params.bands.map(|v| v[3]),
            skin: params.skin,
            decode: std::array::from_fn(|i| linear(i as f32 / 255.)),
            mixing,
        })
    }

    fn adjustment(&self, angle: f32) -> [f32; 3] {
        let (left, right, weight) = neighbours(&self.centres, angle);
        std::array::from_fn(|i| self.bands[left][i] * (1. - weight) + self.bands[right][i] * weight)
    }

    pub fn apply(&self, pixel: [u8; 3]) -> [u8; 3] {
        if pixel[0] == pixel[1] && pixel[1] == pixel[2] {
            return pixel;
        }
        let [mut l, a, b] = lab(pixel.map(|x| self.decode[x as usize]));
        let mut c = (a * a + b * b).sqrt();
        let mut h = b.atan2(a);
        if self.mixing {
            let [dh, ds, dl] = self.adjustment(h);
            if self.vibrance == 0. && [dh, ds, dl] == [0.; 3] {
                return pixel;
            }
            let amount = (c / 0.12).min(1.);
            h += dh * amount;
            c *= (1. + ds).max(0.);
            l += dl * amount * l.max(0.05).sqrt();
        }
        if self.vibrance != 0. {
            let low = 1. - (c / 0.22).clamp(0., 1.);
            let angle = (h - self.skin + PI).rem_euclid(TAU) - PI;
            let skin = if self.vibrance > 0. {
                1. - 0.6 * (-(angle / 0.35).powi(2)).exp()
            } else {
                1.
            };
            c *= (1. + self.vibrance * low * low * skin * 1.2).max(0.);
        }
        let (sin, cos) = h.sin_cos();
        rgb(l.clamp(0., 1.), c * cos, c * sin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_uses_the_same_neighbours_as_the_mixer_across_the_red_seam() {
        for n in 0..=255 {
            assert_eq!(mixer_weights([n; 3]), None);
        }
        assert_eq!(mixer_weights([120, 121, 120]), None);
        let bands = std::array::from_fn(|j| [0., j as f32 * 10., 0.]);
        let mixer = Mixer::new(0., bands).unwrap();
        let mut pairs = [false; 8];
        for step in 0..=255u8 {
            let inv = 255 - step;
            for pixel in [
                [255, step, 0],
                [inv, 255, 0],
                [0, 255, step],
                [0, inv, 255],
                [step, 0, 255],
                [255, 0, inv],
                [189, 134, 101],
            ] {
                let [(l, a), (r, b)] = mixer_weights(pixel).unwrap();
                assert_eq!((l + 1) % 8, r);
                assert!((a + b - 1.).abs() < 1e-6);
                pairs[l] = true;
                let [_, x, y] = lab(pixel.map(|c| mixer.decode[c as usize]));
                let value = mixer.adjustment(y.atan2(x))[1];
                assert!((value - (a * l as f32 + b * r as f32) * 0.1).abs() < 1e-6);
            }
        }
        assert_eq!(pairs, [true; 8]);
    }

    #[test]
    fn monochrome_separates_all_eight_bands_and_preserves_neutral_steps() {
        assert!(Monochrome::new([0.; 8]).is_none());
        let anchors = [
            [255, 0, 0],
            [255, 128, 0],
            [255, 255, 0],
            [0, 255, 0],
            [0, 255, 255],
            [0, 64, 255],
            [128, 0, 255],
            [255, 0, 191],
        ];
        for (i, &pixel) in anchors.iter().enumerate() {
            for delta in [-100., 100.] {
                let mut values = [0.; 8];
                values[i] = delta;
                let mix = Monochrome::new(values).unwrap();
                for grey in 0..=255 {
                    assert_eq!(mix.apply([grey; 3], grey), grey);
                }
                let levels: [u8; 256] = std::array::from_fn(|n| mix.apply(pixel, n as u8));
                assert!(levels.is_sorted());
                assert_eq!((levels[0], levels[255]), (0, 255));
                assert!((f32::from(levels[128]) - 128.) * delta > 3000.);
                for (other, &colour) in anchors.iter().enumerate() {
                    if other != i {
                        assert_eq!(mix.apply(colour, 128), 128);
                    }
                }
            }
        }
    }

    #[test]
    fn monochrome_fades_toward_grey_and_blends_across_red() {
        let mix = Monochrome::new([100., 0., 0., 0., 0., 0., 0., -100.]).unwrap();
        assert!(mix.apply([129, 128, 128], 128) <= 130);
        let mut last = mix.apply([255, 0, 191], 128);
        for blue in (0..=191).rev() {
            let current = mix.apply([255, 0, blue], 128);
            assert!(current.abs_diff(last) <= 3);
            last = current;
        }
        assert!(last > 170);
    }

    #[test]
    fn neutral_greys_and_unselected_hues_remain_exact() {
        assert!(Mixer::new(0., [[0.; 3]; 8]).is_none());
        let mut bands = [[0.; 3]; 8];
        bands[0] = [0., -100., 0.];
        let mixer = Mixer::new(0., bands).unwrap();
        assert!(mixer.centres.windows(2).all(|p| p[0] < p[1]));
        for gray in 0..=255 {
            assert_eq!(mixer.apply([gray; 3]), [gray; 3]);
        }
        assert_eq!(mixer.apply([20, 150, 240]), [20, 150, 240]);
        let red = mixer.apply([255, 0, 0]);
        assert!(red.iter().all(|&v| v.abs_diff(red[0]) <= 1));
        assert_eq!(mixer.adjustment(0.), mixer.adjustment(TAU));
        for (i, &centre) in mixer.centres.iter().enumerate() {
            assert_eq!(mixer.adjustment(centre), mixer.bands[i]);
        }
    }
    #[test]
    fn vibrance_prefers_muted_colours_and_protects_warm_hues() {
        let vivid = Mixer::new(100., [[0.; 3]; 8]).unwrap();
        let muted = Mixer::new(-100., [[0.; 3]; 8]).unwrap();
        let chroma = |pixel: [u8; 3]| {
            let [_, a, b] = lab(pixel.map(|x| linear(x as f32 / 255.)));
            a.hypot(b)
        };
        let gain = |angle: f32| {
            let pixel = rgb(0.6, 0.055 * angle.cos(), 0.055 * angle.sin());
            assert!(chroma(muted.apply(pixel)) < chroma(pixel));
            chroma(vivid.apply(pixel)) / chroma(pixel)
        };
        assert!(gain(hue(180.)) > gain(hue(25.)) + 0.2);
        assert_eq!(vivid.apply([255, 0, 0]), [255, 0, 0]);
    }
}
