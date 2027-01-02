//! Parameters shared by scene-linear CPU rendering and interactive shaders.
//! Exposure and white balance precede highlight compression and sRGB encoding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub gain: [f32; 3],
    pub knee: f32,
}

impl Grade {
    /// Caller validates the recipe and supplies relative trims, not Kelvin.
    pub fn new(stops: f32, gains: [f32; 3], warmth: i16, tint: i16, rolloff: u8) -> Self {
        let w = f32::from(warmth) / 100.;
        let t = f32::from(tint) / 100.;
        let trim = [w.exp2(), (-t).exp2(), (-w).exp2()];
        // Keep the luminance of a neutral patch constant across trims.
        let scale = stops.exp2() / (trim[0] * 0.2126 + trim[1] * 0.7152 + trim[2] * 0.0722);
        Self {
            gain: std::array::from_fn(|i| gains[i] * trim[i] * scale),
            knee: 1. - 0.008 * f32::from(rolloff),
        }
    }

    #[inline]
    pub fn apply(self, rgb: [f32; 3]) -> [f32; 3] {
        let adjusted: [f32; 3] = std::array::from_fn(|i| rgb[i] * self.gain[i]);
        let peak = adjusted.into_iter().fold(0., f32::max);
        // Compress the brightest component and preserve the channel ratios.
        if self.knee < 1. && peak > self.knee {
            let room = 1. - self.knee;
            let ratio = (self.knee + room * (peak - self.knee) / (room + peak - self.knee)) / peak;
            adjusted.map(|v| v * ratio)
        } else {
            adjusted
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_trims_keep_neutral_luminance_and_sampled_gains_separate() {
        for warmth in [-100, -25, 0, 75, 100] {
            for tint in [-100, 0, 100] {
                let grade = Grade::new(-1., [1.; 3], warmth, tint, 0);
                let [r, g, b] = grade.apply([1.; 3]);
                assert!((r * 0.2126 + g * 0.7152 + b * 0.0722 - 0.5).abs() < 1e-6);
            }
        }
        assert_eq!(
            Grade::new(1., [0.5, 1., 2.], 0, 0, 0).apply([1.; 3]),
            [1., 2., 4.]
        );
    }

    #[test]
    fn highlight_shoulder_preserves_colour_and_does_not_clip_linear_input() {
        let grade = Grade::new(0., [1.; 3], 0, 0, 50);
        let mid = [0.25, 0.5, 0.1];
        assert_eq!(grade.apply(mid), mid);
        let [r, g, b] = grade.apply([4., 2., 1.]);
        assert!(r > 0.9 && r < 1.);
        assert_eq!([r, g], [g * 2., b * 2.]);
        assert_eq!(Grade::new(0., [1.; 3], 0, 0, 0).apply([4.; 3]), [4.; 3]);
    }
}
