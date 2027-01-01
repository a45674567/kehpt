//! Geometry shared by the live crop preview, local tools and finished pixels.
//! Coordinates are normalised pixel edges, with Y increasing downwards.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rotation {
    /// Clockwise quarter turns after decoding the camera orientation.
    pub turns: u8,
    /// Additional clockwise rotation in hundredths of a degree.
    pub angle: i16,
}

impl Rotation {
    pub fn checked(turns: u8, angle: i16) -> Option<Self> {
        (turns < 4 && (-4500..=4500).contains(&angle)).then_some(Self { turns, angle })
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
            sin,
            cos,
            aspect,
            fit,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mapping {
    turns: u8,
    sin: f64,
    cos: f64,
    aspect: f64,
    fit: f64,
}

impl Mapping {
    /// Fraction of each original dimension kept after straightening.
    pub fn fit(self) -> f64 {
        self.fit
    }

    pub fn source(self, [u, v]: [f64; 2]) -> [f64; 2] {
        let x = (u - 0.5) * self.fit;
        let y = (v - 0.5) * self.fit;
        let a = 0.5 + self.cos * x + self.sin * y / self.aspect;
        let b = 0.5 - self.sin * x * self.aspect + self.cos * y;
        match self.turns {
            1 => [b, 1. - a],
            2 => [1. - a, 1. - b],
            3 => [1. - b, a],
            _ => [a, b],
        }
    }

    /// A marker can legitimately fall outside the visible frame.
    pub fn display(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let (a, b) = match self.turns {
            1 => (1. - y, x),
            2 => (1. - x, 1. - y),
            3 => (y, 1. - x),
            _ => (x, y),
        };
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
    fn clockwise_turn_moves_top_left_to_top_right() {
        let r = Rotation::checked(1, 0).unwrap();
        assert_eq!(r.mapping(2.).display([0., 0.]), [1., 0.]);
        assert!(r.swaps_axes());
        assert!(Rotation::checked(4, 0).is_none());
        assert!(Rotation::checked(0, -4501).is_none());
    }
}
