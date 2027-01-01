//! Profile-independent approximation of primary adjustments in linear sRGB.
//! This is separate from HSL: changing the red primary affects yellow and
//! magenta mixtures too. It does not emulate a camera's RAW colour profile.

/// In input order for Calibration::new. The first control is followed by
/// the hue and saturation pair for each primary in RGB order.
pub const CONTROLS: [(&str, &str, &str); 7] = [
    ("calibration_tint", "Shadow tint", "ShadowTint"),
    ("calibration_red_hue", "Red hue", "RedHue"),
    ("calibration_red_sat", "Red saturation", "RedSaturation"),
    ("calibration_green_hue", "Green hue", "GreenHue"),
    (
        "calibration_green_sat",
        "Green saturation",
        "GreenSaturation",
    ),
    ("calibration_blue_hue", "Blue hue", "BlueHue"),
    ("calibration_blue_sat", "Blue saturation", "BlueSaturation"),
];

type Rgb = [f64; 3];

fn luminance([r, g, b]: Rgb) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub struct Calibration {
    primaries: [Rgb; 3],
    tint: f64,
}

impl Calibration {
    pub fn new(values: [i32; 7]) -> Option<Self> {
        if values == [0; 7] {
            return None;
        }
        let [tint, rh, rs, gh, gs, bh, bs] = values.map(|n| f64::from(n.clamp(-100, 100)) / 100.);
        let primaries = std::array::from_fn(|i| {
            let (hue, sat) = [(rh, rs), (gh, gs), (bh, bs)][i];
            let mut primary = [0.; 3];
            primary[i] = 1.;
            primary[(i + if hue > 0. { 1 } else { 2 }) % 3] = hue.abs() * 0.5;
            let y = luminance(primary);
            primary.map(|v| (v - y) * (1. + sat))
        });
        Some(Self { primaries, tint })
    }

    /// Mix only the chromatic part of each primary. Restore the original
    /// luminance, reducing chroma uniformly when a channel would clip.
    pub fn apply(&self, rgb: Rgb) -> Rgb {
        let y = luminance(rgb);
        let floor = rgb[0].min(rgb[1]).min(rgb[2]);
        let weights = rgb.map(|v| v - floor);
        let mut chroma = [0.; 3];
        for (weight, primary) in weights.into_iter().zip(self.primaries) {
            for (c, v) in chroma.iter_mut().zip(primary) {
                *c += weight * v;
            }
        }
        // Smooth fade from the deepest shadows to 18% middle grey.
        let dark = (1. - y / 0.18).max(0.);
        let tint = self.tint * y * dark * dark;
        for (c, v) in chroma.iter_mut().zip([0.7152, -0.2848, 0.7152]) {
            *c += tint * v;
        }
        let mut scale = 1_f64;
        for c in chroma {
            if c < -y {
                scale = scale.min(-y / c);
            } else if c > 1. - y {
                scale = scale.min((1. - y) / c);
            }
        }
        chroma.map(|c| (y + c * scale).clamp(0., 1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primaries_rotate_both_ways_and_neutrals_stay_neutral() {
        assert!(Calibration::new([0; 7]).is_none());
        for i in 0..3 {
            let mut input = [0.2; 3];
            input[i] = 0.5;
            let mut values = [0; 7];
            for direction in [-1, 1] {
                values[1 + 2 * i] = 80 * direction;
                let c = Calibration::new(values).unwrap();
                let output = c.apply(input);
                assert_eq!(output[(i + 1) % 3] > output[(i + 2) % 3], direction > 0);
                assert_eq!(c.apply([0.25; 3]), [0.25; 3]);
            }
            values[1 + 2 * i] = 0;
            values[2 + 2 * i] = -100;
            assert_eq!(
                Calibration::new(values).unwrap().apply(input),
                [luminance(input); 3]
            );
            values[2 + 2 * i] = 100;
            assert!(Calibration::new(values).unwrap().apply(input)[i] > input[i]);
        }
    }

    #[test]
    fn tint_is_limited_to_shadows_and_extremes_keep_luminance() {
        for sign in [-1, 1] {
            let tint = Calibration::new([sign * 100, 0, 0, 0, 0, 0, 0]).unwrap();
            let [r, g, b] = tint.apply([0.05; 3]);
            assert_eq!(r, b);
            assert_eq!(g < r, sign > 0);
            assert_eq!(tint.apply([0.; 3]), [0.; 3]);
            assert_eq!(tint.apply([0.5; 3]), [0.5; 3]);
            let c = Calibration::new([100 * sign; 7]).unwrap();
            for r in [0., 0.04, 0.6, 1.] {
                for g in [0., 0.1, 0.75, 1.] {
                    for b in [0., 0.12, 0.5, 1.] {
                        let input = [r, g, b];
                        let output = c.apply(input);
                        assert!(output.iter().all(|v| (0.0..=1.0).contains(v)));
                        assert!((luminance(input) - luminance(output)).abs() < 1e-12);
                    }
                }
            }
        }
    }
}
