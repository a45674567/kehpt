//! Geometry shared by the live crop preview, local tools and finished pixels.
//! Coordinates are normalised pixel edges, with Y increasing downwards.

/// Manual radial correction. Positive values correct barrel distortion,
/// negative values correct pincushion distortion. Zero is an exact bypass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Distortion(i16);

impl Distortion {
    pub fn checked(amount: i16) -> Option<Self> {
        (-100..=100).contains(&amount).then_some(Self(amount))
    }

    pub fn amount(self) -> i16 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rotation {
    /// Reflect the decoded image left to right before applying either rotation.
    pub mirrored: bool,
    /// Clockwise quarter turns after decoding the camera orientation.
    pub turns: u8,
    /// Additional clockwise rotation in hundredths of a degree.
    pub angle: i16,
}

impl Rotation {
    pub fn checked(turns: u8, angle: i16) -> Option<Self> {
        (turns < 4 && (-4500..=4500).contains(&angle)).then_some(Self {
            turns,
            angle,
            mirrored: false,
        })
    }

    /// Reflect in display space. Reversing the rotation keeps the
    /// correction aligned with the same horizon after a flip.
    pub fn flip_horizontal(&mut self) {
        self.mirrored = !self.mirrored;
        self.turns = (4 - self.turns) % 4;
        self.angle = -self.angle;
    }

    pub fn flip_vertical(&mut self) {
        self.flip_horizontal();
        self.turns = (self.turns + 2) % 4;
    }

    pub fn swaps_axes(self) -> bool {
        self.turns % 2 == 1
    }

    /// Aspect of the image after quarter turns, before user cropping.
    pub fn mapping(self, aspect: f64) -> Mapping {
        let (sin, cos) = (f64::from(self.angle) / 100.).to_radians().sin_cos();
        // Largest centred rectangle with the same aspect whose four
        // corners are inside the rotated image. No synthetic borders.
        let fit = 1. / (cos + sin.abs() * aspect.max(1. / aspect));
        Mapping {
            turns: self.turns,
            mirrored: self.mirrored,
            sin,
            cos,
            aspect,
            fit,
            radial: 0.,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mapping {
    mirrored: bool,
    turns: u8,
    sin: f64,
    cos: f64,
    aspect: f64,
    fit: f64,
    radial: f64,
}

impl Mapping {
    pub fn with_distortion(mut self, correction: Distortion) -> Self {
        self.radial = f64::from(correction.amount()) * 0.004;
        self
    }

    // Work in the sensor's aspect ratio, after undoing the straighten angle
    // and before undoing quarter turns. The corner radius is one. The scale
    // s² = c / (1 + k r²) has an analytic inverse, so tools and finished
    // pixels share the same mapping. c keeps the sample inside the frame.
    fn radial_map(self, a: f64, b: f64, inverse: bool) -> (f64, f64) {
        let k = self.radial;
        if k == 0. {
            return (a, b);
        }
        let x = a - 0.5;
        let y = b - 0.5;
        let aspect2 = self.aspect * self.aspect;
        let radius2 = 4. * (x * x * aspect2 + y * y) / (aspect2 + 1.);
        let c = 1. + k.min(0.);
        let scale = if inverse {
            1. / (c - k * radius2).max(1e-12).sqrt()
        } else {
            (c / (1. + k * radius2)).sqrt()
        };
        (0.5 + x * scale, 0.5 + y * scale)
    }

    /// Fraction of each original dimension kept after straightening.
    pub fn fit(self) -> f64 {
        self.fit
    }

    pub fn source(self, [u, v]: [f64; 2]) -> [f64; 2] {
        let x = (u - 0.5) * self.fit;
        let y = (v - 0.5) * self.fit;
        let a = 0.5 + self.cos * x + self.sin * y / self.aspect;
        let b = 0.5 - self.sin * x * self.aspect + self.cos * y;
        let (a, b) = self.radial_map(a, b, false);
        let [x, y] = match self.turns {
            1 => [b, 1. - a],
            2 => [1. - a, 1. - b],
            3 => [1. - b, a],
            _ => [a, b],
        };
        [if self.mirrored { 1. - x } else { x }, y]
    }

    /// A marker can legitimately fall outside the visible frame.
    pub fn display(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let x = if self.mirrored { 1. - x } else { x };
        let (a, b) = match self.turns {
            1 => (1. - y, x),
            2 => (1. - x, 1. - y),
            3 => (y, 1. - x),
            _ => (x, y),
        };
        let (a, b) = self.radial_map(a, b, true);
        let u = (a - 0.5) / self.fit;
        let v = (b - 0.5) / self.fit;
        [
            0.5 + self.cos * u - self.sin * v / self.aspect,
            0.5 + self.sin * u * self.aspect + self.cos * v,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radial_mapping_is_invertible_and_fits_all_orientations() {
        assert!(Distortion::checked(-101).is_none() && Distortion::checked(101).is_none());
        for amount in [-100, -63, 0, 27, 100] {
            for aspect in [0.125, 0.75, 1., 1.5, 8.] {
                for turns in 0..4 {
                    for angle in [-4500, 0, 1345] {
                        for mirrored in [true, false] {
                            let plain = Rotation {
                                turns,
                                angle,
                                mirrored,
                            }
                            .mapping(aspect);
                            let map = plain.with_distortion(Distortion::checked(amount).unwrap());
                            for y in 0..=12 {
                                for x in 0..=12 {
                                    let p = [f64::from(x) / 12., f64::from(y) / 12.];
                                    let src = map.source(p);
                                    if amount == 0 {
                                        assert_eq!(src, plain.source(p));
                                    }
                                    assert!(src
                                        .into_iter()
                                        .all(|a| (-1e-12..=1. + 1e-12).contains(&a)));
                                    let q = map.display(src);
                                    assert!(
                                        (p[0] - q[0]).abs() < 1e-10 && (p[1] - q[1]).abs() < 1e-10
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn inverse_mapping_keeps_original_points_and_trims_every_corner() {
        for aspect in [0.125, 0.75, 1., 1.5, 8.] {
            for turns in 0..4 {
                for angle in [-4500, -1312, 0, 78, 4500] {
                    let map = Rotation::checked(turns, angle).unwrap().mapping(aspect);
                    for p in [[0., 0.], [1., 0.], [0., 1.], [1., 1.], [0.29, 0.73]] {
                        let s = map.source(p);
                        assert!(s.into_iter().all(|x| (-1e-12..=1. + 1e-12).contains(&x)));
                        let q = map.display(s);
                        assert!((q[0] - p[0]).abs() < 1e-10 && (q[1] - p[1]).abs() < 1e-10);
                    }
                }
            }
        }
    }
    #[test]
    fn display_flips_preserve_the_selected_point_and_are_involutions() {
        for turns in 0..4 {
            for angle in [-4500, -735, 0, 823, 4500] {
                for mirrored in [true, false] {
                    let r = Rotation {
                        turns,
                        angle,
                        mirrored,
                    };
                    for aspect in [0.5, 1.5] {
                        let p = [0.17, 0.66];
                        let original = r.mapping(aspect).source(p);
                        for (flip, expected) in [
                            (Rotation::flip_horizontal as fn(&mut Rotation), [0.83, 0.66]),
                            (Rotation::flip_vertical, [0.17, 0.34]),
                        ] {
                            let mut next = r;
                            flip(&mut next);
                            let map = next.mapping(aspect);
                            assert!(map
                                .display(original)
                                .iter()
                                .zip(expected)
                                .all(|(u, v)| (u - v).abs() < 1e-12));
                            assert!(map
                                .source(expected)
                                .iter()
                                .zip(original)
                                .all(|(u, v)| (u - v).abs() < 1e-12));
                            flip(&mut next);
                            assert_eq!(next, r);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn clockwise_turn_moves_top_left_to_top_right() {
        let r = Rotation::checked(1, 0).unwrap();
        assert_eq!(r.mapping(2.).display([0., 0.]), [1., 0.]);
        assert!(r.swaps_axes());
        assert!(Rotation::checked(4, 0).is_none());
        assert!(Rotation::checked(0, -4501).is_none());
    }
}
