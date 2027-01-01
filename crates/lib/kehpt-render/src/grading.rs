//! Four colour wheels evaluated in display RGB. Build a small table for
//! the frame, then apply it between the tone curve and vignette/grain.

pub const WHEELS: [[&str; 3]; 4] = [
    ["grade_shadow_hue", "grade_shadow_sat", "grade_shadow_lum"],
    [
        "grade_midtone_hue",
        "grade_midtone_sat",
        "grade_midtone_lum",
    ],
    [
        "grade_highlight_hue",
        "grade_highlight_sat",
        "grade_highlight_lum",
    ],
    ["grade_global_hue", "grade_global_sat", "grade_global_lum"],
];
pub const BALANCE: &str = "grade_balance";
pub const BLENDING: &str = "grade_blending";

#[derive(Clone, Copy)]
pub struct Control {
    pub key: &'static str,
    pub min: i32,
    pub max: i32,
    pub default: i32,
}

pub fn controls() -> impl Iterator<Item = Control> {
    WHEELS
        .into_iter()
        .flat_map(|[hue, sat, lum]| {
            [
                Control {
                    key: hue,
                    min: 0,
                    max: 360,
                    default: 0,
                },
                Control {
                    key: sat,
                    min: 0,
                    max: 100,
                    default: 0,
                },
                Control {
                    key: lum,
                    min: -100,
                    max: 100,
                    default: 0,
                },
            ]
        })
        .chain([
            Control {
                key: BALANCE,
                min: -100,
                max: 100,
                default: 0,
            },
            Control {
                key: BLENDING,
                min: 0,
                max: 100,
                default: 50,
            },
        ])
}

/// The same hue directions are used for the wheel, chips and renderer.
pub fn hue_rgb(degrees: f32) -> [f32; 3] {
    [0., 4., 2.].map(|phase| {
        let x = (degrees / 60. + phase).rem_euclid(6.);
        ((x - 3.).abs() - 1.).clamp(0., 1.)
    })
}

fn luma([r, g, b]: [f32; 3]) -> f32 {
    (54. * r + 183. * g + 19. * b) / 256.
}

// At low blending the midtones occupy a distinct band. At high blending
// the two outer tints overlap across the frame as in split toning.
fn weights(x: f32, balance: f32, blend: f32) -> [f32; 4] {
    let t = x + 0.8 * balance * x * (1. - x);
    let outer = |v: f32| {
        let f = ((0.425 - v) / 0.35).clamp(0., 1.);
        f * f * (3. - 2. * f)
    };
    let dark = outer(t);
    let light = outer(1. - t);
    let narrow = [dark, 1. - dark - light, light];
    let broad = [1. - t, 4. * t * (1. - t), t];
    let [s, m, h] = std::array::from_fn(|i| narrow[i] + blend * (broad[i] - narrow[i]));
    [s, m, h, 1.]
}

pub struct Grade([[f32; 3]; 256]);

impl Grade {
    /// Inputs are validated whole degrees, percentages and signed percentages.
    pub fn new(wheels: [[f32; 3]; 4], balance: f32, blending: f32) -> Option<Self> {
        if wheels.iter().all(|&[_, s, l]| s == 0. && l == 0.) {
            return None;
        }
        let offsets = wheels.map(|[h, s, l]| {
            let rgb = hue_rgb(h);
            let grey = luma(rgb);
            // Colour alone has zero luma. The separate luminance control
            // lifts or lowers all three channels together.
            rgb.map(|c| (c - grey) * s * 0.6 + l * 0.14)
        });
        Some(Self(std::array::from_fn(|index| {
            let x = index as f32 / 255.;
            let weights = weights(x, balance / 100., blending / 100.);
            let taper = 4. * x * (1. - x);
            std::array::from_fn(|c| taper * (0..4).map(|i| offsets[i][c] * weights[i]).sum::<f32>())
        })))
    }

    #[inline]
    pub fn apply(&self, rgb: [u8; 3]) -> [u8; 3] {
        let input = rgb.map(f32::from);
        let delta = self.0[luma(input).round() as usize];
        let shifted: [f32; 3] = std::array::from_fn(|i| input[i] + delta[i]);
        let [r, g, b] = shifted;
        let lo = r.min(g).min(b);
        let hi = r.max(g).max(b);
        if lo >= 0. && hi <= 255. {
            return shifted.map(|v| v.round() as u8);
        }
        // Reduce chroma toward the new neutral point only as far as
        // necessary to fit the gamut. Keep the requested luma and hue.
        let y = luma(shifted).clamp(0., 255.);
        let mut scale = 1_f32;
        if lo < 0. {
            scale = y / (y - lo);
        }
        if hi > 255. {
            scale = scale.min((255. - y) / (hi - y));
        }
        shifted.map(|v| (y + (v - y) * scale).round() as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_and_dormant_wheels_are_exact() {
        assert!(Grade::new([[180., 0., 0.]; 4], -100., 85.).is_none());
        for (h, rgb) in [
            (0., [1., 0., 0.]),
            (120., [0., 1., 0.]),
            (240., [0., 0., 1.]),
            (360., [1., 0., 0.]),
        ] {
            assert_eq!(hue_rgb(h), rgb);
        }
        let grade = Grade::new(
            [[0., 0., 0.], [0., 0., 0.], [0., 0., 0.], [45., 60., 0.]],
            0.,
            50.,
        )
        .unwrap();
        for c in [0, 255] {
            assert_eq!(grade.apply([c; 3]), [c; 3]);
        }
        let [r, g, b] = grade.apply([128; 3]);
        assert!(r > g && g > b);
    }

    #[test]
    fn grading_separates_zones_and_balance_favours_the_requested_side() {
        let wheels = [[240., 70., 0.], [120., 50., 0.], [30., 70., 0.], [0.; 3]];
        let grade = Grade::new(wheels, 0., 0.).unwrap();
        let [r, g, b] = grade.apply([16; 3]);
        assert!(b > g && g == r);
        let [r, g, b] = grade.apply([128; 3]);
        assert!(g > r && r == b);
        let [r, g, b] = grade.apply([210; 3]);
        assert!(r > g && g > b);
        let middle = |balance, blend| {
            Grade::new([wheels[0], [0.; 3], wheels[2], [0.; 3]], balance, blend)
                .unwrap()
                .apply([128; 3])
        };
        assert_eq!(middle(0., 0.), [128; 3]);
        assert_ne!(middle(0., 100.), [128; 3]);
        let cool = middle(-100., 100.);
        let warm = middle(100., 100.);
        assert!(cool[2] > cool[0] && warm[0] > warm[2]);
    }

    #[test]
    fn luminance_never_reverses_a_neutral_ramp() {
        for mask in 0..16 {
            for balance in [-100., 0., 100.] {
                for blend in [0., 50., 100.] {
                    let wheels = std::array::from_fn(|i| {
                        [0., 0., if mask & (1 << i) == 0 { -100. } else { 100. }]
                    });
                    let grade = Grade::new(wheels, balance, blend).unwrap();
                    assert!(
                        (0..=255).map(|v| grade.apply([v; 3])[0]).is_sorted(),
                        "{mask} {balance} {blend}"
                    );
                }
            }
        }
    }

    #[test]
    fn tint_preserves_luma_even_at_gamut_limits_and_luminance_does_not_tint() {
        for h in (0..360).step_by(17) {
            let grade = Grade::new([[h as f32, 100., 0.]; 4], -32., 80.).unwrap();
            for c in 0..=255 {
                for p in [[c; 3], [0, c, 255], [255, 0, c], [c, 255, 0]] {
                    assert!(
                        (luma(p.map(f32::from)) - luma(grade.apply(p).map(f32::from))).abs()
                            <= 0.51
                    );
                }
            }
        }
        for i in 0..4 {
            let mut settings = [[0.; 3]; 4];
            settings[i] = [215., 0., 100.];
            let grade = Grade::new(settings, 0., 50.).unwrap();
            let c = [48, 128, 208, 128][i];
            let [r, g, b] = grade.apply([c; 3]);
            assert!(r > c && r == g && g == b);
        }
    }
}
