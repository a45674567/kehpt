//! Multiresolution exposure fusion. Blend detail bands with successively
//! smoother weights, avoiding the hard halos of a pixelwise exposure switch.
use super::{luma, Frame, Pixel};
use anyhow::Result;

pub(super) const TILE: usize = 128;
const DEPTH: usize = 3;
// Each [1 2 1] reduction and bilinear expansion reaches one pixel either
// side at its scale. Include the extra pixel used by the contrast measure.
// Keep every tile on the same decimation grid.
const HALO: usize = 1 << (DEPTH + 1);
const SIDE: usize = TILE + 2 * HALO;

struct Layer {
    side: usize,
    // RGB, followed by a scalar weight shared by all channels.
    data: Vec<[f32; 4]>,
}

impl Layer {
    fn new(side: usize) -> Self {
        Self {
            side,
            data: vec![[0.; 4]; side * side],
        }
    }

    fn reduce(&self) -> Self {
        let n = self.side;
        let mut small = Self::new(n / 2);
        for (i, out) in small.data.iter_mut().enumerate() {
            let x = (i % small.side) * 2;
            let y = (i / small.side) * 2;
            for (row, weight) in [(y.saturating_sub(1), 1.), (y, 2.), (y + 1, 1.)] {
                let a = self.data[row * n + x.saturating_sub(1)];
                let b = self.data[row * n + x];
                let c = self.data[row * n + x + 1];
                for (k, total) in out.iter_mut().enumerate() {
                    *total += (a[k] + 2. * b[k] + c[k]) * (weight / 16.);
                }
            }
        }
        small
    }

    fn expanded(&self, index: usize) -> Pixel {
        let n = self.side;
        let x = index % (2 * n);
        let y = index / (2 * n);
        let x0 = x / 2;
        let y0 = y / 2;
        let x1 = x.div_ceil(2).min(n - 1);
        let y1 = y.div_ceil(2).min(n - 1);
        let a = self.data[y0 * n + x0];
        let b = self.data[y0 * n + x1];
        let c = self.data[y1 * n + x0];
        let d = self.data[y1 * n + x1];
        std::array::from_fn(|k| (a[k] + b[k] + c[k] + d[k]) * 0.25)
    }

    fn accumulate(&mut self, source: &Self, low: Option<&Self>) {
        for (i, (total, p)) in self.data.iter_mut().zip(&source.data).enumerate() {
            let base = low.map_or([0.; 3], |layer| layer.expanded(i));
            for (k, b) in base.into_iter().enumerate() {
                total[k] += (p[k] - b) * p[3];
            }
            total[3] += p[3];
        }
    }

    fn reconstruct(&mut self, coarse: Option<&Self>) {
        for (i, p) in self.data.iter_mut().enumerate() {
            let base = coarse.map_or([0.; 3], |layer| layer.expanded(i));
            for (k, b) in base.into_iter().enumerate() {
                p[k] = p[k] / p[3] + b;
            }
        }
    }
}

fn rgb([r, g, b, _]: [f32; 4]) -> Pixel {
    [r, g, b]
}

fn exposure_weights(layer: &mut Layer) {
    let n = layer.side;
    for i in 0..layer.data.len() {
        if layer.data[i][3] == 0. {
            continue;
        }
        let [r, g, b] = rgb(layer.data[i]);
        let high = r.max(g).max(b);
        let chroma = high - r.min(g).min(b);
        let value = luma([r, g, b]);
        let brightness = value.sqrt();
        let midtone = 4. * brightness * (1. - brightness);
        let headroom = ((1. - high) * 12.).min(1.);
        let contrast = if i >= n
            && i + n < layer.data.len()
            && !i.is_multiple_of(n)
            && !(i + 1).is_multiple_of(n)
        {
            let neighbour = [i - 1, i + 1, i - n, i + n]
                .into_iter()
                .map(|j| luma(rgb(layer.data[j])))
                .sum::<f32>();
            (4. * value - neighbour).abs().min(1.)
        } else {
            0.
        };
        // Keep finite support even in black or clipped regions. Prefer
        // preserved colour and local detail to a completely blank exposure.
        layer.data[i][3] = (0.001 + midtone * midtone * headroom) * (1. + chroma + contrast);
    }
}

fn tile(frames: &[Frame<'_>], left: usize, top: usize) -> Layer {
    let reference = frames[0].image;
    let mut layers: Vec<_> = (0..=DEPTH).map(|i| Layer::new(SIDE >> i)).collect();
    let mut moving = vec![false; SIDE * SIDE];
    let x = |i: usize| {
        (left + i % SIDE)
            .saturating_sub(HALO)
            .min(reference.width() as usize - 1) as u32
    };
    let y = |i: usize| {
        (top + i / SIDE)
            .saturating_sub(HALO)
            .min(reference.height() as usize - 1) as u32
    };
    for frame in frames {
        let mut source = Layer::new(SIDE);
        for (i, p) in source.data.iter_mut().enumerate() {
            let (xx, yy) = (x(i), y(i));
            let original = reference.get_pixel(xx, yy).0;
            let candidate = frame.sample(xx, yy).filter(|v| frame.agrees(original, *v));
            // Fill missing samples before reduction so motion and registration
            // borders never inject black into a neighbouring detail band.
            moving[i] |= candidate.is_none();
            let [r, g, b] = candidate.unwrap_or(original).map(|c| c.min(1.));
            *p = [r, g, b, if candidate.is_some() { 1. } else { 0. }];
        }
        exposure_weights(&mut source);
        for level in &mut layers[..DEPTH] {
            let low = source.reduce();
            level.accumulate(&source, Some(&low));
            source = low;
        }
        layers[DEPTH].accumulate(&source, None);
    }
    let mut coarse = None;
    for mut layer in layers.into_iter().rev() {
        layer.reconstruct(coarse.as_ref());
        coarse = Some(layer);
    }
    let mut result = coarse.expect("fusion always includes a base layer");
    // Expand the motion mask by one pixel into mixed foreground edges.
    // The surrounding halo provides the neighbours even at tile boundaries.
    for i in SIDE..moving.len() - SIDE {
        if moving[i] || moving[i - 1] || moving[i + 1] || moving[i - SIDE] || moving[i + SIDE] {
            let reference = reference.get_pixel(x(i), y(i)).0;
            result.data[i][..3].copy_from_slice(&reference);
        }
    }
    result
}

pub(super) fn blend_strip(frames: &[Frame<'_>], top: usize, strip: &mut [f32]) -> Result<()> {
    let width = frames[0].image.width() as usize;
    for left in (0..width).step_by(TILE) {
        super::check_cancel()?;
        let fused = tile(frames, left, top);
        for (y, line) in strip.chunks_exact_mut(width * 3).enumerate() {
            let pixels = &mut line[left * 3..(left + TILE).min(width) * 3];
            for (x, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let index = (y + HALO) * SIDE + x + HALO;
                pixel.copy_from_slice(&rgb(fused.data[index]).map(|c| c.clamp(0., 1.)));
            }
        }
    }
    Ok(())
}
