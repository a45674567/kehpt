//! Global neutral haze on rendered RGB. A shared transmission estimate
//! avoids halos at silhouettes and never needs a full-size depth map.

const ONE: u32 = 1 << 16;

fn darkest(pixel: &[u8]) -> u8 {
    pixel[0].min(pixel[1]).min(pixel[2])
}

// Average the dark channel between two percentile ranks. A few black
// pixels, dust spots or specular highlights should not set the strength.
fn band(hist: &[u64; 256], count: u64, start: u64, end: u64) -> f64 {
    let lo = count * start / 100;
    let hi = (count * end).div_ceil(100);
    let mut offset = 0;
    let mut sum = 0;
    for (level, &n) in hist.iter().enumerate() {
        let next = offset + n;
        sum += level as u64 * next.min(hi).saturating_sub(offset.max(lo));
        offset = next;
        if offset >= hi {
            break;
        }
    }
    sum as f64 / (hi - lo) as f64
}

fn estimate(rgb: &[u8]) -> f64 {
    let mut hist = [0u64; 256];
    for p in rgb.chunks_exact(3) {
        hist[darkest(p) as usize] += 1;
    }
    let n = (rgb.len() / 3) as u64;
    let dark = band(&hist, n, 1, 5);
    let bright = band(&hist, n, 95, 99);
    // Flat fields have little evidence of a lifted black point. Limit
    // the correction on those and cap the maximum gain even in white fog.
    (15. + 0.8 * dark).min(110.) * ((bright - dark) / 48.).clamp(0., 1.)
}

// The common veil cannot exceed the darkest channel. Keep a fifth of
// shadow differences and smoothly ease into the full correction.
fn gain(minimum: usize, veil: f64) -> u32 {
    let limit = 0.8 * minimum.saturating_sub(1) as f64;
    let removed = if limit >= 1.2 * veil {
        veil
    } else if limit <= 0.8 * veil {
        limit
    } else {
        veil - (1.2 * veil - limit).powi(2) / (0.8 * veil)
    };
    (f64::from(ONE) * 255. / (255. - removed)).round() as u32
}

/// Positive values remove a neutral veil. Negative values add one.
/// Each pixel uses the same gain on all channels relative to white, so
/// neutral tones stay neutral and saturated edges retain their hue.
pub fn apply(rgb: &mut [u8], amount: i32) {
    if amount == 0 || rgb.is_empty() {
        return;
    }
    assert!(rgb.len() % 3 == 0 && (-100..=100).contains(&amount));
    let gains: [u32; 256] = if amount < 0 {
        [(f64::from(ONE) * (1. + f64::from(amount) * 0.004)).round() as u32; 256]
    } else {
        let veil = estimate(rgb) * f64::from(amount) / 100.;
        std::array::from_fn(|i| gain(i, veil))
    };
    for p in rgb.chunks_exact_mut(3) {
        let k = gains[darkest(p) as usize];
        for c in p {
            let distance = (u32::from(255 - *c) * k + ONE / 2) / ONE;
            *c = (255 - distance) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_exact_and_featureless_frames_have_no_inferred_veil() {
        let mut rgb = (0..=254).collect::<Vec<u8>>();
        let before = rgb.clone();
        apply(&mut rgb, 0);
        assert_eq!(rgb, before);
        for pixel in [[0; 3], [140, 180, 217], [255; 3]] {
            for count in [1, 2, 113] {
                let mut image = pixel.repeat(count);
                apply(&mut image, 100);
                assert_eq!(image, pixel.repeat(count));
            }
        }
    }

    #[test]
    fn every_shadow_ramp_is_monotone_and_retains_nonzero_samples() {
        for veil in 0..=110 {
            let mut previous = 0;
            for minimum in 0..=255 {
                let k = gain(minimum, f64::from(veil));
                let output = 255 - ((255 - minimum as u32) * k + ONE / 2) / ONE;
                assert!(output >= previous && output <= minimum as u32);
                assert_eq!(output == 0, minimum == 0);
                previous = output;
            }
        }
    }

    #[test]
    fn improves_neutral_veil_with_outliers_and_preserves_hue() {
        let chart: Vec<u8> = (0..=200).flat_map(|i| [i, i + 15, i + 45]).collect();
        for veil in [0.12, 0.25, 0.40] {
            let mut input: Vec<_> = chart
                .iter()
                .map(|&c| (f64::from(c) * (1. - veil) + 255. * veil).round() as u8)
                .collect();
            let error = |a: &[u8]| {
                a.iter()
                    .zip(&chart)
                    .map(|(&v, &c)| i32::from(v.abs_diff(c)).pow(2))
                    .sum::<i32>()
            };
            let initial = error(&input);
            let hazy = input.clone();
            input.extend([0, 0, 0, 255, 255, 255, 0, 72, 180]);
            apply(&mut input, 100);
            assert!(error(&input) * 4 < initial);
            assert_eq!(&input[chart.len()..], &[0, 0, 0, 255, 255, 255, 0, 72, 180]);
            // Compare against the quantised input to isolate rounding by
            // this filter. Green's position between red and blue should
            // be unchanged to within one output level.
            for (p, q) in input.chunks_exact(3).zip(hazy.chunks_exact(3)) {
                assert!(p[0] < p[1] && p[1] < p[2]);
                let t = f64::from(q[1] - q[0]) / f64::from(q[2] - q[0]);
                assert!((f64::from(p[1] - p[0]) - t * f64::from(p[2] - p[0])).abs() <= 1.);
            }
        }
    }

    #[test]
    fn negative_amount_lifts_blacks_and_softens_contrast_without_a_cast() {
        let mut ramp: Vec<_> = (0..=255).flat_map(|i| [i; 3]).collect();
        apply(&mut ramp, -100);
        assert_eq!(ramp[0], 102);
        assert_eq!(ramp[767], 255);
        assert!(ramp.windows(2).all(|w| w[0] <= w[1]));
        assert!(ramp.chunks_exact(3).all(|p| p[0] == p[1] && p[1] == p[2]));
    }
}
