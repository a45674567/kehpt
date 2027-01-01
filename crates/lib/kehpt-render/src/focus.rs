//! Display-only focus peaking shared by browser previews and native 1:1 tiles.
//! Apply to unmarked sRGB pixels. Contrast alone cannot establish focus.

pub const INK: [u8; 3] = [34, 255, 130];

#[inline]
pub fn y709([r, g, b]: [u8; 3]) -> f32 {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
}

/// Higher sensitivity includes finer, lower-contrast edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sensitivity {
    Low,
    #[default]
    Medium,
    High,
}

impl Sensitivity {
    /// Central differences across the four neighbours of an interior pixel.
    #[inline]
    pub fn edge(self, left: [u8; 3], right: [u8; 3], above: [u8; 3], below: [u8; 3]) -> bool {
        let threshold = match self {
            Self::Low => 112.,
            Self::Medium => 80.,
            Self::High => 48.,
        };
        let gx = y709(right) - y709(left);
        let gy = y709(below) - y709(above);
        gx * gx + gy * gy >= threshold * threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_contrast_in_either_direction_or_diagonally() {
        let grey = [100; 3];
        let edge = |l, r, u, d| Sensitivity::High.edge(l, r, u, d);
        assert!(!Sensitivity::Low.edge(grey, [190; 3], grey, grey));
        assert!(Sensitivity::Medium.edge(grey, [190; 3], grey, grey));
        assert!(!Sensitivity::Medium.edge(grey, [160; 3], grey, grey));
        assert!(Sensitivity::High.edge(grey, [160; 3], grey, grey));
        assert!(!edge(grey, grey, grey, grey));
        assert!(!edge(grey, [120; 3], grey, [120; 3]));
        assert!(edge(grey, [135; 3], grey, [135; 3]));
        assert!(edge([0; 3], [255; 3], grey, grey));
        assert!(edge(grey, grey, [255; 3], [0; 3]));
        // A strong blue-only transition can still have low luma contrast.
        assert!(!edge([0; 3], [0, 0, 255], grey, grey));
    }
}
