//! Preview measurements in display-referred sRGB. Never feed overlays back
//! into the measurement, a saved recipe, or a full-size render.
use anyhow::{ensure, Result};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, Rgb, RgbImage};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Plot {
    Rgb,
    Luma,
    Waveform,
    Parade,
    Vector,
}
#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Overlay {
    Off,
    Clipping,
    Focus,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    plot: Plot,
    overlay: Overlay,
    pub layer: Option<usize>,
}

const COLORS: [[u8; 3]; 3] = [[255, 100, 105], [95, 236, 155], [100, 164, 255]];
const LIGHT: [u8; 3] = [228, 240, 248];
fn y709([r, g, b]: [u8; 3]) -> f32 {
    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)
}
fn chroma(p: [u8; 3]) -> (u32, u32) {
    let y = y709(p);
    let cb = (f32::from(p[2]) - y) / 1.8556;
    let cr = (f32::from(p[0]) - y) / 1.5748;
    (
        (128. + 0.9 * cb).round() as u32,
        (128. - 0.9 * cr).round() as u32,
    )
}
fn grid(vector: bool) -> RgbImage {
    let line = Rgb([71, 79, 88]);
    let mut chart = RgbImage::from_fn(
        if vector { 256 } else { 510 },
        if vector { 256 } else { 180 },
        |x, y| {
            let grid = if vector {
                let d = ((x as f32 - 128.).powi(2) + (y as f32 - 128.).powi(2)).sqrt();
                x == 128 || y == 128 || (d - 115.).abs() < 0.6 || (d - 57.5).abs() < 0.6
            } else {
                y % 45 == 0 || x % 170 == 0
            };
            if grid {
                line
            } else {
                Rgb([22, 25, 30])
            }
        },
    );
    if vector {
        for rgb in [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [0, 255, 255],
            [255, 0, 255],
            [255, 255, 0],
        ] {
            let (x, y) = chroma(rgb);
            for i in 0..=10 {
                for j in [0, 10] {
                    chart[(x + i - 5, y + j - 5)] = Rgb(rgb);
                    chart[(x + j - 5, y + i - 5)] = Rgb(rgb);
                }
            }
        }
    }
    chart
}
fn light(pixel: &mut Rgb<u8>, color: [u8; 3], strength: f32) {
    for (p, c) in pixel.0.iter_mut().zip(color) {
        *p = (*p).max((f32::from(c) * strength).round() as u8);
    }
}

fn draw(plot: Plot, bins: &[[u32; 256]; 3], density: &[u32]) -> RgbImage {
    let mut graph = grid(plot == Plot::Vector);
    if matches!(plot, Plot::Rgb | Plot::Luma) {
        let max = (*bins.iter().flatten().max().unwrap()).max(1) as f32;
        for (x, y, p) in graph.enumerate_pixels_mut() {
            for (channel, counts) in bins.iter().enumerate() {
                let fraction = counts[(x * 256 / 510) as usize] as f32 / max;
                if (180 - y) as f32 <= 178. * fraction.sqrt() {
                    light(
                        p,
                        if plot == Plot::Rgb {
                            COLORS[channel]
                        } else {
                            LIGHT
                        },
                        0.86,
                    );
                }
            }
        }
    } else {
        let peak = (*density.iter().max().unwrap()).max(1) as f32;
        let width = graph.width() as usize;
        for (i, (p, &count)) in graph.pixels_mut().zip(density).enumerate() {
            if count == 0 {
                continue;
            }
            let color = if plot == Plot::Parade {
                COLORS[(i % width) / 170]
            } else {
                LIGHT
            };
            light(
                p,
                color,
                0.52 + 0.48 * (count as f32).ln_1p() / peak.ln_1p(),
            );
        }
    }
    graph
}

// A local high-contrast edge is a focus aid, never proof of sharpness.
fn edge(rgb: &RgbImage, x: u32, y: u32) -> bool {
    if x == 0 || y == 0 || x + 1 == rgb.width() || y + 1 == rgb.height() {
        return false;
    }
    let l = |x, y| y709(rgb[(x, y)].0);
    let gx = l(x + 1, y) - l(x - 1, y);
    let gy = l(x, y + 1) - l(x, y - 1);
    gx * gx + gy * gy >= 48. * 48.
}

impl Options {
    pub fn render(&self, im: &mut RgbImage, mask: Option<&RgbImage>) -> Result<Value> {
        let (w, h) = im.dimensions();
        ensure!(
            w > 0 && h > 0 && w <= 1600 && h <= 1600,
            "Expected a bounded preview"
        );
        ensure!(
            mask.is_none_or(|m| m.dimensions() == (w, h)) && self.layer.is_some() == mask.is_some(),
            "Invalid scope mask"
        );
        let mut bins = [[0u32; 256]; 3];
        let mut density = vec![
            0u32;
            if self.plot == Plot::Vector {
                256 * 256
            } else {
                510 * 180
            }
        ];
        let mut count = 0_u32;
        let mut low = 0_u32;
        let mut high = 0_u32;
        let mut sum = [0u64; 3];
        let source = (self.overlay == Overlay::Focus).then(|| im.clone());
        for (x, y, p) in im.enumerate_pixels_mut() {
            if mask.is_some_and(|m| m[(x, y)][0] < 128) {
                continue;
            }
            count += 1;
            let shadow = p.0.contains(&0);
            let highlight = p.0.contains(&255);
            low += u32::from(shadow);
            high += u32::from(highlight);
            for (s, c) in sum.iter_mut().zip(p.0) {
                *s += u64::from(c);
            }
            let row = |c: u8| (179 - usize::from(c) * 179 / 255) * 510;
            match self.plot {
                Plot::Luma => bins[0][y709(p.0).round() as usize] += 1,
                Plot::Rgb => {
                    for (i, c) in p.0.into_iter().enumerate() {
                        bins[i][usize::from(c)] += 1;
                    }
                }
                Plot::Parade => {
                    for (i, c) in p.0.into_iter().enumerate() {
                        density[row(c) + i * 170 + (x * 170 / w) as usize] += 1;
                    }
                }
                Plot::Waveform => {
                    density[row(y709(p.0).round() as u8) + (x * 510 / w) as usize] += 1
                }
                Plot::Vector => {
                    let (u, v) = chroma(p.0);
                    density[(v * 256 + u) as usize] += 1;
                }
            }
            if self.overlay == Overlay::Clipping {
                p.0 = match (shadow, highlight) {
                    (true, true) => [255, 67, 255],
                    (true, false) => [29, 111, 255],
                    (false, true) => [255, 45, 26],
                    _ => p.0,
                };
            } else if source.as_ref().is_some_and(|frame| edge(frame, x, y)) {
                p.0 = [34, 255, 130];
            }
        }
        let graph = draw(self.plot, &bins, &density);
        let mut bytes = vec![];
        PngEncoder::new(&mut bytes).write_image(
            graph.as_raw(),
            graph.width(),
            graph.height(),
            ExtendedColorType::Rgb8,
        )?;
        let average = (count > 0).then(|| sum.map(|s| (s as f64 / f64::from(count)).round() as u8));
        Ok(
            json!({"png":base64::encode(bytes),"samples":count,"low":low,"high":high,"average":average}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scopes_measure_before_overlays_and_exclude_unselected_pixels() -> Result<()> {
        let original =
            RgbImage::from_raw(3, 1, vec![0, 23, 255, 80, 90, 100, 250, 250, 250]).unwrap();
        let mask = RgbImage::from_fn(3, 1, |x, _| Rgb([if x == 2 { 127 } else { 128 }; 3]));
        for plot in [
            Plot::Rgb,
            Plot::Luma,
            Plot::Parade,
            Plot::Waveform,
            Plot::Vector,
        ] {
            let opts = Options {
                plot,
                layer: Some(0),
                overlay: Overlay::Clipping,
            };
            let mut im = original.clone();
            let a = opts.render(&mut im, Some(&mask))?;
            assert_eq!(a["samples"], 2);
            assert_eq!(a["average"], json!([40, 57, 178]));
            assert_eq!(a["low"], 1);
            assert_eq!(a["high"], 1);
            assert_eq!(im[(0, 0)].0, [255, 67, 255]);
            assert_eq!(im[(2, 0)], original[(2, 0)]);
            let mut plain = original.clone();
            let b = Options {
                overlay: Overlay::Off,
                ..opts
            }
            .render(&mut plain, Some(&mask))?;
            assert_eq!(plain, original);
            assert_eq!(a, b);
        }
        Ok(())
    }
    #[test]
    fn flat_fields_empty_masks_and_edge_positions() -> Result<()> {
        assert_eq!(chroma([128; 3]), (128, 128));
        assert!(chroma([255, 0, 0]).1 < 30 && chroma([0, 0, 255]).0 > 230);
        let mut frame = RgbImage::from_fn(8, 5, |x, _| Rgb([if x < 4 { 32 } else { 220 }; 3]));
        let opts = Options {
            plot: Plot::Vector,
            layer: Some(0),
            overlay: Overlay::Focus,
        };
        let a = opts.render(&mut frame, Some(&RgbImage::new(8, 5)))?;
        assert!(a["average"].is_null());
        assert_eq!(a["samples"], 0);
        assert!(opts.render(&mut frame, None).is_err());
        Options {
            layer: None,
            ..opts
        }
        .render(&mut frame, None)?;
        assert_eq!(frame[(1, 2)].0, [32; 3]);
        assert_eq!(frame[(3, 2)].0, [34, 255, 130]);
        assert_eq!(frame[(4, 2)].0, [34, 255, 130]);
        assert_eq!(frame[(5, 2)].0, [220; 3]);
        Ok(())
    }
}
