//! A Fit pixel represents a whole number of original pixels. The count can
//! differ by one even for adjacent columns. Intersect the two grids in source
//! coordinates so a drag preserves area and the direct render's aspect ratio.
use super::{boundary, dimensions, Base, Rgb32FImage};
use rayon::prelude::*;

struct Axis {
    offsets: Vec<usize>,
    taps: Vec<(u32, u32)>,
}

impl Axis {
    fn new(original: u32, fit: u32, draft: u32) -> Self {
        debug_assert!(original >= fit && fit >= draft && draft > 0);
        let mut offsets = Vec::with_capacity(draft as usize + 1);
        let mut taps = Vec::with_capacity((fit + draft) as usize);
        let mut cell = 0;
        let mut end = boundary(1, original, fit);
        offsets.push(0);
        for i in 0..draft {
            let mut start = boundary(i, original, draft);
            let limit = boundary(i + 1, original, draft);
            while start < limit {
                if start == end {
                    cell += 1;
                    end = boundary(cell + 1, original, fit);
                }
                let next = end.min(limit);
                taps.push((cell, next - start));
                start = next;
            }
            offsets.push(taps.len());
        }
        Self { offsets, taps }
    }

    fn at(&self, index: u32) -> &[(u32, u32)] {
        let i = index as usize;
        &self.taps[self.offsets[i]..self.offsets[i + 1]]
    }
}

impl Base {
    pub(in crate::project) fn draft(&self, edge: u32) -> Option<Self> {
        let (w, h) = self.pixels.dimensions();
        if w.max(h) <= edge {
            return None;
        }
        let (dw, dh) = dimensions(self.original, edge);
        let cols = Axis::new(self.original.0, w, dw);
        let rows = Axis::new(self.original.1, h, dh);
        // Share the same pool as rendering. Each row owns its output, so
        // summation order and rounding within a pixel stay unchanged.
        let mut pixels = Rgb32FImage::new(dw, dh);
        pixels
            .as_mut()
            .par_chunks_mut(dw as usize * 3)
            .enumerate()
            .for_each(|(y, line)| {
                let row_taps = rows.at(y as u32);
                for (x, out) in line.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let col_taps = cols.at(x as u32);
                    let mut sum = [0.0_f64; 3];
                    let mut area = 0;
                    for &(row, height) in row_taps {
                        for &(col, width) in col_taps {
                            let weight = width * height;
                            let rgb = self.pixels[(col, row)];
                            for i in 0..3 {
                                sum[i] += f64::from(rgb[i]) * f64::from(weight);
                            }
                            area += weight;
                        }
                    }
                    *out = sum.map(|v| (v / f64::from(area)) as f32);
                }
            });
        Some(Self {
            pixels,
            original: self.original,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::linear::reduced;

    #[test]
    fn each_source_sample_is_counted_once_per_axis() {
        for (original, fit, draft) in [
            (1, 1, 1),
            (3, 3, 2),
            (6048, 1600, 800),
            (4024, 1065, 532),
            (8000, 1600, 768),
            (6019, 1600, 1536),
        ] {
            let axis = Axis::new(original, fit, draft);
            let mut partition = vec![0; fit as usize];
            for i in 0..draft {
                let mut width = 0;
                for &(cell, weight) in axis.at(i) {
                    assert!(weight > 0);
                    width += weight;
                    partition[cell as usize] += weight;
                }
                assert_eq!(
                    width,
                    boundary(i + 1, original, draft) - boundary(i, original, draft)
                );
            }
            for i in 0..fit {
                assert_eq!(
                    partition[i as usize],
                    boundary(i + 1, original, fit) - boundary(i, original, fit)
                );
            }
        }
    }

    #[test]
    fn irregular_draft_rows_match_their_expanded_fit_samples() {
        for original in [(317, 203), (203, 317)] {
            let (w, h) = dimensions(original, 153);
            let fit = Base {
                original,
                pixels: Rgb32FImage::from_fn(w, h, |x, y| {
                    image::Rgb([x as f32 / 16., y as f32 / 32., (x ^ y) as f32 / 64.])
                }),
            };
            // Fill each original rectangle with its Fit value, then use the
            // ordinary direct reducer as an independent reference.
            let mut expanded = Rgb32FImage::new(original.0, original.1);
            for (x, y, sample) in fit.pixels.enumerate_pixels() {
                for row in boundary(y, original.1, h)..boundary(y + 1, original.1, h) {
                    for col in boundary(x, original.0, w)..boundary(x + 1, original.0, w) {
                        expanded[(col, row)] = *sample;
                    }
                }
            }
            for edge in [80, 83, 144] {
                let actual = fit.draft(edge).unwrap();
                assert!(
                    actual.pixels == reduced(&expanded, edge).unwrap(),
                    "{original:?} at {edge}"
                );
            }
        }
    }

    #[test]
    fn half_size_preserves_highlights_and_matches_aligned_source_boundaries() {
        let src = Rgb32FImage::from_fn(23, 17, |x, y| image::Rgb([x as f32, y as f32, 8.]));
        let fit = Base {
            pixels: reduced(&src, 8).unwrap(),
            original: src.dimensions(),
        };
        let draft = fit.draft(4).unwrap();
        let direct = reduced(&src, 4).unwrap();
        assert_eq!(draft.pixels, direct);
        assert!(fit.draft(8).is_none());
        assert!(fit.draft(12).is_none());
    }
}
