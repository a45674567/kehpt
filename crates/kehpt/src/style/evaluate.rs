//! Compare learned RGB curves to held-out, aligned reference photos.
//! CIEDE2000 (ISO/CIE 11664-6), unit parametric factors, sRGB D65.
use super::Profile;
use crate::{edit, photo};
use anyhow::{ensure, Context, Result};
use image::RgbImage;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

fn lab(rgb: [u8; 3]) -> [f64; 3] {
    static LINEAR: LazyLock<[f64; 256]> =
        LazyLock::new(|| std::array::from_fn(|i| edit::linear(i as u8)));
    let [r, g, b] = rgb.map(|v| LINEAR[v as usize]);
    let f = |v: f64| {
        if v > 216. / 24389. {
            v.cbrt()
        } else {
            v * (841. / 108.) + 4. / 29.
        }
    };
    let x = f((0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047);
    let y = f(0.2126729 * r + 0.7151522 * g + 0.0721750 * b);
    let z = f((0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883);
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}

fn delta([l1, a1, b1]: [f64; 3], [l2, a2, b2]: [f64; 3]) -> f64 {
    let chroma_ratio = |c: f64| {
        let c7 = c.powi(7);
        (c7 / (c7 + 25_f64.powi(7))).sqrt()
    };
    let scale = 1. + 0.5 * (1. - chroma_ratio((a1.hypot(b1) + a2.hypot(b2)) * 0.5));
    let polar = |a: f64, b: f64| {
        let a = a * scale;
        (a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.))
    };
    let (c1, h1) = polar(a1, b1);
    let (c2, h2) = polar(a2, b2);
    let c = (c1 + c2) * 0.5;
    let diff = h2 - h1;
    let sum = h1 + h2;
    // Achromatic colours have no hue. Otherwise take the shorter arc.
    let (dh, h) = if c1 * c2 == 0. {
        (0., sum)
    } else if diff.abs() <= 180. {
        (diff, sum * 0.5)
    } else {
        (
            diff - 360. * diff.signum(),
            (sum + 360.).rem_euclid(720.) * 0.5,
        )
    };
    let cos = |a: f64| a.to_radians().cos();
    let t = 1. - 0.17 * cos(h - 30.) + 0.24 * cos(2. * h) + 0.32 * cos(3. * h + 6.)
        - 0.20 * cos(4. * h - 63.);
    let offset = ((l1 + l2) * 0.5 - 50.).powi(2);
    let dl = (l2 - l1) / (1. + 0.015 * offset / (20. + offset).sqrt());
    let dc = (c2 - c1) / (1. + 0.045 * c);
    let d_hue = 2. * (c1 * c2).sqrt() * (dh * 0.5).to_radians().sin() / (1. + 0.015 * c * t);
    let rotation = 60. * (-((h - 275.) / 25.).powi(2)).exp();
    let rt = -2. * chroma_ratio(c) * rotation.to_radians().sin();
    (dl * dl + dc * dc + d_hue * d_hue + rt * dc * d_hue).sqrt()
}

// Sample corresponding pixel centres across the image without blurring
// colour edges. This bounds evaluation work and avoids a second full image.
fn grid(photo: &RgbImage) -> RgbImage {
    let (w, h) = photo.dimensions();
    let (nx, ny) = (w.min(256), h.min(256));
    let centre =
        |i: u32, n: u32, full: u32| (((2 * i + 1) as u64 * full as u64) / (2 * n) as u64) as u32;
    RgbImage::from_fn(nx, ny, |x, y| photo[(centre(x, nx, w), centre(y, ny, h))])
}

fn errors(photo: &RgbImage, reference: &[[f64; 3]]) -> (f64, f64) {
    let mut scores: Vec<_> = photo
        .pixels()
        .zip(reference)
        .map(|(p, r)| delta(lab(p.0), *r))
        .collect();
    let n = scores.len();
    let avg = scores.iter().sum::<f64>() / n as f64;
    let (_, p95, _) = scores.select_nth_unstable_by((95 * n).div_ceil(100) - 1, f64::total_cmp);
    (avg, *p95)
}

pub fn evaluate(path: &Path, pairs: &[PathBuf]) -> Result<Value> {
    ensure!(
        !pairs.is_empty() && pairs.len().is_multiple_of(2),
        "Supply original/reference pairs"
    );
    let profile = Profile::load(path)?;
    let mut entries = Vec::new();
    let mut totals = [0.; 3];
    let mut improved = 0;
    for (i, [source, target]) in pairs.as_chunks::<2>().0.iter().enumerate() {
        let index = i + 1;
        let photo =
            photo::decode(source).with_context(|| format!("Read original in pair {index}"))?;
        let dimensions = photo.dimensions();
        ensure!(
            dimensions.0 > 0 && dimensions.1 > 0,
            "Empty original in pair {index}"
        );
        let curves = profile.resolve(&photo);
        let mut input = grid(&photo);
        drop(photo);
        let reference =
            photo::decode(target).with_context(|| format!("Read reference in pair {index}"))?;
        ensure!(
            dimensions == reference.dimensions(),
            "Pair {index} needs the same oriented dimensions and crop"
        );
        let reference_grid = grid(&reference);
        drop(reference);
        let reference: Vec<_> = reference_grid.pixels().map(|p| lab(p.0)).collect();
        let (original, _) = errors(&input, &reference);
        let (global, avg, p95) = if profile.examples.is_empty() {
            edit::render(&mut input, &edit::defaults(), Some(&curves))?;
            let (avg, p95) = errors(&input, &reference);
            (avg, avg, p95)
        } else {
            let mut base = input.clone();
            edit::render(&mut base, &edit::defaults(), Some(&profile.curves))?;
            edit::render(&mut input, &edit::defaults(), Some(&curves))?;
            let (avg, p95) = errors(&input, &reference);
            (errors(&base, &reference).0, avg, p95)
        };
        improved += usize::from(avg < original);
        for (total, v) in totals.iter_mut().zip([original, global, avg]) {
            *total += v
        }
        entries.push(json!({"pair":index,"sample_count":reference.len(),"original_mean":original,"global_mean":global,"style_mean":avg,"style_p95":p95}));
    }
    let [original, global, avg] = totals.map(|v| v / entries.len() as f64);
    Ok(
        json!({"metric":"CIEDE2000","white_point":"D65","style_sha256":profile.sha256,
        "adaptive":!profile.examples.is_empty(),"pairs":entries.len(),"improved_pairs":improved,
        "original_mean":original,"global_mean":global,"style_mean":avg,"entries":entries}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn srgb_d65_and_standard_colour_difference_examples() {
        for (rgb, expected) in [
            ([0; 3], [0.; 3]),
            ([255; 3], [100., 0., 0.]),
            ([255, 0, 0], [53.2408, 80.0925, 67.2032]),
        ] {
            for (v, want) in lab(rgb).into_iter().zip(expected) {
                assert!((v - want).abs() < 0.001)
            }
        }
        // Sharma, Wu and Dalal, CIEDE2000 supplementary test data (2005).
        for (a, b, expected) in [
            ([50., 2.6772, -79.7751], [50., 0., -82.7485], 2.0425),
            ([50., 0., 0.], [50., -1., 2.], 2.3669),
            ([50., 2.49, -0.001], [50., -2.49, 0.0011], 7.2195),
            ([50., 2.5, 0.], [50., 3.2972, 0.], 1.),
            (
                [60.2574, -34.0099, 36.2677],
                [60.4626, -34.1751, 39.4387],
                1.2644,
            ),
            (
                [2.0776, 0.0795, -1.1350],
                [0.9033, -0.0636, -0.5514],
                0.9082,
            ),
        ] {
            assert_eq!(delta(a, a), 0.);
            for score in [delta(a, b), delta(b, a)] {
                assert!(
                    (score - expected).abs() < 0.0001,
                    "{score} versus {expected}"
                )
            }
        }
    }
}
