//! Edge-aware noise reduction on rendered RGB. Work in luma and two
//! colour differences so the two amounts can be adjusted independently.

/// Key, label and default. All six controls are integers from 0 to 100.
pub const CONTROLS: [(&str, &str, u8); 6] = [
    ("noise_luma", "Luminance", 0),
    ("noise_luma_detail", "Fine detail", 50),
    ("noise_luma_contrast", "Contrast", 0),
    ("noise_color", "Colour", 0),
    ("noise_color_detail", "Colour detail", 50),
    ("noise_color_smoothness", "Smoothness", 50),
];

#[derive(Clone, Copy, Default)]
struct Sample {
    y: i32,
    rg: i32,
    bg: i32,
}

fn read(row: &mut [Sample], src: &[u8]) {
    let end = row.len() - 2;
    for (s, p) in row[2..end].iter_mut().zip(src.chunks_exact(3)) {
        let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
        *s = Sample {
            y: (54 * r + 183 * g + 19 * b + 128) >> 8,
            rg: r - g,
            bg: b - g,
        };
    }
    let first = row[2];
    let last = row[end - 1];
    row[..2].fill(first);
    row[end..].fill(last);
}

// A compact range kernel. Differences beyond the threshold have exactly
// zero influence. Higher detail settings narrow the accepted range.
fn weights(cutoff: usize) -> [i32; 512] {
    std::array::from_fn(|d| {
        let c = cutoff * cutoff;
        let w = 256 * c.saturating_sub(d * d) / c;
        (w * w / 256) as i32
    })
}

/// Apply controls in CONTROLS order. The two-pixel halo is replicated at
/// image boundaries. Only five unfiltered rows are held at any resolution.
pub fn apply(rgb: &mut [u8], width: usize, values: [u8; 6]) {
    apply_strip(rgb, width, values, &[], &[]);
}

/// For parallel processing, supply up to two original rows immediately
/// above and below the strip, in top-to-bottom order. A shorter slice
/// indicates the frame boundary.
pub fn apply_strip(rgb: &mut [u8], width: usize, values: [u8; 6], above: &[u8], below: &[u8]) {
    let [luma, detail, contrast, color, color_detail, smoothness] = values;
    if (luma == 0 && color == 0) || rgb.is_empty() || width == 0 {
        return;
    }
    assert!(values.iter().all(|&n| n <= 100));
    assert!(width <= rgb.len() / 3 && rgb.len() % (width * 3) == 0);
    let stride = width * 3;
    let height = rgb.len() / stride;
    for edge in [above, below] {
        assert!(edge.len() % stride == 0 && edge.len() / stride <= 2);
    }
    // i is the row in the padded strip. Never read from an already
    // filtered output row, including when the last strip is one line.
    let read_source = |row: &mut [Sample], pixels: &[u8], i: usize| {
        let src = if i < 2 && !above.is_empty() {
            &above[above.len().saturating_sub((2 - i) * stride)..]
        } else if i >= height + 2 && !below.is_empty() {
            &below[((i - height - 2) * stride).min(below.len() - stride)..]
        } else {
            &pixels[i.saturating_sub(2).min(height - 1) * stride..]
        };
        read(row, src);
    };
    let lum = weights(12 + usize::from(100 - detail) / 2);
    let chroma = weights(24 + usize::from(100 - color_detail));
    let mut rows: [_; 5] = std::array::from_fn(|i| {
        let mut row = vec![Sample::default(); width + 4];
        read_source(&mut row, rgb, i);
        row
    });
    for y in 0..height {
        if y > 0 {
            rows.rotate_left(1);
            read_source(&mut rows[4], rgb, y + 4);
        }
        for (i, pixel) in rgb[y * stride..(y + 1) * stride]
            .chunks_exact_mut(3)
            .enumerate()
        {
            let x = i + 2;
            let c = rows[2][x];
            let mut dy = 0;
            let mut yw = 256;
            let mut dr = 0;
            let mut db = 0;
            let mut cw = 256;
            // Full weight for the inner 3x3. Smoothness gradually includes
            // the outer ring for wider chroma blotches, never for texture.
            let radius = if color > 0 && smoothness > 0 { 2 } else { 1 };
            for (j, row) in rows[2 - radius..=2 + radius].iter().enumerate() {
                for (k, p) in row[x - radius..=x + radius].iter().enumerate() {
                    let distance = j.abs_diff(radius).max(k.abs_diff(radius));
                    if distance == 0 {
                        continue;
                    }
                    let d = p.y - c.y;
                    if distance == 1 && luma > 0 {
                        let w = lum[d.unsigned_abs() as usize];
                        dy += d * w;
                        yw += w;
                    }
                    if color > 0 {
                        let r = p.rg - c.rg;
                        let b = p.bg - c.bg;
                        let diff = r.abs().max(b.abs()).max(d.abs());
                        let mut w = chroma[diff as usize];
                        if distance == 2 {
                            w = w * i32::from(smoothness) / 100;
                        }
                        dr += r * w;
                        db += b * w;
                        cw += w;
                    }
                }
            }
            let mut light = dy as f32 * (f32::from(luma) / 100.) / yw as f32;
            if contrast > 0 && dy != 0 {
                // Protect gradients that extend across the neighbourhood.
                let gx = rows[2][x + 1].y - rows[2][x - 1].y;
                let gy = rows[3][x].y - rows[1][x].y;
                let energy = (gx * gx + gy * gy) as f32;
                light *= 1. - f32::from(contrast) * 0.01 * energy / (energy + 128.);
            }
            let scale = f32::from(color) * 0.01 / cw as f32;
            let r = dr as f32 * scale;
            let b = db as f32 * scale;
            // Remove the luma component of the colour change. Limit it
            // uniformly to the available gamut before shifting luminance.
            let g = -(54. * r + 19. * b) / 256.;
            let offsets = [r + g, g, b + g];
            let mut gain = 1.0_f32;
            for (&v, offset) in pixel.iter().zip(offsets) {
                if offset > f32::from(255 - v) {
                    gain = gain.min(f32::from(255 - v) / offset);
                } else if offset < -f32::from(v) {
                    gain = gain.min(-f32::from(v) / offset);
                }
            }
            for (v, offset) in pixel.iter_mut().zip(offsets) {
                *v = (f32::from(*v) + gain * offset).round() as u8;
            }
            let low = pixel[0].min(pixel[1]).min(pixel[2]);
            let high = pixel[0].max(pixel[1]).max(pixel[2]);
            let change = (light.round() as i16).clamp(-i16::from(low), 255 - i16::from(high));
            for v in pixel {
                *v = (i16::from(*v) + change) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filtered(src: &[u8], width: usize, values: [u8; 6]) -> Vec<u8> {
        let mut rgb = src.to_vec();
        apply(&mut rgb, width, values);
        rgb
    }

    #[test]
    fn inactive_flat_and_high_contrast_boundaries_are_exact() {
        for width in [1, 2, 3, 15] {
            for height in [1, 2, 13] {
                for pair in [
                    [[8, 20, 39], [8, 20, 39]],
                    [[0; 3], [255; 3]],
                    [[255, 0, 0], [0, 75, 0]], // similar luma, different hue
                ] {
                    let input: Vec<_> = (0..height * width)
                        .flat_map(|i| pair[(i % width > width / 2) as usize])
                        .collect();
                    assert_eq!(filtered(&input, width, [100, 0, 0, 100, 0, 100]), input);
                }
            }
        }
        let bytes: Vec<_> = (0..=254).collect();
        assert_eq!(filtered(&bytes, 5, [0, 25, 15, 0, 63, 55]), bytes);
    }

    #[test]
    fn grain_and_speckles_are_reduced_independently() {
        let mut seed = 90421_u32;
        let mut jitter = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 24) % 17) as i32 - 8
        };
        let src: Vec<_> = (0..4096)
            .flat_map(|_| {
                let y = 120 + jitter();
                let a = jitter();
                let b = jitter();
                [y + a, y, y + b].map(|v| v as u8)
            })
            .collect();
        let gray = filtered(&src, 64, [100, 50, 0, 0, 50, 50]);
        let color = filtered(&src, 64, [0, 50, 0, 100, 50, 50]);
        let channels = |p: &[u8]| {
            let y =
                (54 * i32::from(p[0]) + 183 * i32::from(p[1]) + 19 * i32::from(p[2]) + 128) >> 8;
            (
                y,
                i32::from(p[0]) - i32::from(p[1]),
                i32::from(p[2]) - i32::from(p[1]),
            )
        };
        let mut before = [0; 2];
        let mut after = [0; 2];
        for ((p, g), c) in src
            .chunks_exact(3)
            .zip(gray.chunks_exact(3))
            .zip(color.chunks_exact(3))
        {
            let (y, r, b) = channels(p);
            let (gy, gr, gb) = channels(g);
            let (cy, cr, cb) = channels(c);
            assert_eq!((r, b), (gr, gb));
            assert!((cy - y).abs() <= 1);
            before[0] += (y - 120).pow(2);
            after[0] += (gy - 120).pow(2);
            before[1] += r * r + b * b;
            after[1] += cr * cr + cb * cb;
        }
        assert!(after[0] * 4 < before[0], "{before:?} {after:?}");
        assert!(after[1] * 6 < before[1], "{before:?} {after:?}");
    }

    #[test]
    fn detail_contrast_and_smoothness_change_their_respective_scales() {
        let mut src = [110; 3].repeat(7 * 7);
        let center = 24 * 3;
        src[center..center + 3].fill(132);
        src[center + 3..center + 6].fill(137);
        let sample = |s| filtered(&src, 7, s)[center];
        assert!(sample([100, 100, 0, 0, 0, 0]) > sample([100, 0, 0, 0, 0, 0]));
        assert!(sample([100, 0, 100, 0, 0, 0]) > sample([100, 0, 0, 0, 0, 0]));
        let mut src = [110; 3].repeat(7 * 7);
        src[center] = 150;
        assert!(
            filtered(&src, 7, [0, 0, 0, 100, 100, 0])[center]
                > filtered(&src, 7, [0, 0, 0, 100, 0, 0])[center]
        );
        for y in 2..=4 {
            for x in 2..=4 {
                src[(y * 7 + x) * 3] = 150;
            }
        }
        assert_eq!(filtered(&src, 7, [0, 0, 0, 100, 0, 0])[center], 150);
        assert!(filtered(&src, 7, [0, 0, 0, 100, 0, 100])[center] < 150);
    }
}
