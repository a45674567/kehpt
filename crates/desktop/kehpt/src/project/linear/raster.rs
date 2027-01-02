//! Read straight from the developed RGB16 bitmap for linear RAW previews.
//! A 64 MP original would otherwise need a second 732 MiB float raster.
use super::{boundary, dimensions, photo, reduced, Rgb32FImage};
use rayon::prelude::*;
use std::borrow::Cow;

pub(super) enum Source<'a> {
    Float(Rgb32FImage),
    Raw((u32, u32), &'a [photo::LinearPixel]),
}

impl Source<'_> {
    pub(super) fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Float(image) => image.dimensions(),
            Self::Raw(size, _) => *size,
        }
    }

    pub(super) fn grid(&self, edge: u32) -> Cow<'_, Rgb32FImage> {
        match self {
            Self::Float(image) => match reduced(image, edge) {
                Some(grid) => Cow::Owned(grid),
                None => Cow::Borrowed(image),
            },
            Self::Raw(size, pixels) => Cow::Owned(raw_grid(*size, pixels, edge)),
        }
    }

    pub(super) fn into_full(self) -> Rgb32FImage {
        match self {
            Self::Float(image) => image,
            Self::Raw(size, pixels) => raw_grid(size, pixels, u32::MAX),
        }
    }
}

fn raw_grid((w, h): (u32, u32), pixels: &[photo::LinearPixel], edge: u32) -> Rgb32FImage {
    let (dw, dh) = dimensions((w, h), edge);
    let mut result = Rgb32FImage::new(dw, dh);
    let cols: Vec<_> = (0..=dw).map(|i| boundary(i, w, dw) as usize).collect();
    result
        .as_mut()
        .par_chunks_exact_mut(dw as usize * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let top = boundary(y as u32, h, dh) as usize;
            let bottom = boundary(y as u32 + 1, h, dh) as usize;
            let stride = w as usize;
            let lines = &pixels[top * stride..bottom * stride];
            for (out, x) in row.as_chunks_mut::<3>().0.iter_mut().zip(cols.windows(2)) {
                // Match the float route exactly: normalize each sample before
                // accumulating in f64, in source row order within every cell.
                let mut sum = [0_f64; 3];
                for line in lines.chunks_exact(stride) {
                    for &pixel in &line[x[0]..x[1]] {
                        for i in 0..3 {
                            sum[i] += f64::from(photo::linear_sample(pixel[i]));
                        }
                    }
                }
                let count = ((bottom - top) * (x[1] - x[0])) as f64;
                *out = sum.map(|v| (v / count) as f32);
            }
        });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_previews_match_expansion_then_reduction_bit_for_bit() {
        for (w, h) in [(1, 1), (1, 41), (57, 1), (127, 95), (97, 132), (257, 256)] {
            let pixels: Vec<_> = (0..w * h)
                .map(|i| {
                    let n = i as u16;
                    [n, u16::MAX - n, n.wrapping_mul(3571)].map(u16::to_ne_bytes)
                })
                .collect();
            let samples = pixels
                .as_flattened()
                .iter()
                .map(|&b| f32::from(u16::from_ne_bytes(b)) / 65535.)
                .collect();
            let expanded = Rgb32FImage::from_raw(w, h, samples).unwrap();
            let raw = Source::Raw((w, h), &pixels);
            for edge in [1, 2, 7, 16, 64, 99, 256, 1600] {
                let expected = reduced(&expanded, edge);
                let expected = expected.as_ref().unwrap_or(&expanded);
                let grid = raw.grid(edge);
                assert_eq!(grid.dimensions(), expected.dimensions());
                assert!(
                    grid.as_raw()
                        .iter()
                        .zip(expected.as_raw())
                        .all(|(a, b)| a.to_bits() == b.to_bits()),
                    "{w}x{h} at {edge}"
                );
            }
        }
    }
}
