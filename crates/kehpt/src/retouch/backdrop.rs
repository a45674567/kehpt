//! Select a connected colour region in the oriented, repaired photo. Use a
//! fixed sample to prevent gradual colour drift across the subject.
use anyhow::{ensure, Result};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backdrop {
    x: f64,
    y: f64,
    colour: [u8; 3],
    tolerance: u8,
    opacity: u8,
}

pub fn read(record: &Value) -> Result<Option<Backdrop>> {
    let Some(data) = record.get("backdrop").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let b: Backdrop = serde_json::from_value(data.clone())?;
    ensure!(
        (0.0..=1.0).contains(&b.x)
            && (0.0..=1.0).contains(&b.y)
            && (1..=100).contains(&b.tolerance)
            && (1..=100).contains(&b.opacity),
        "Invalid backdrop sample or settings"
    );
    Ok(Some(b))
}

impl Backdrop {
    fn mask(&self, photo: &RgbImage) -> Result<Vec<u8>> {
        let (w, h) = (photo.width() as usize, photo.height() as usize);
        ensure!(w > 0 && h > 0, "Empty backdrop image");
        let x = (self.x * w as f64).floor().min((w - 1) as f64) as usize;
        let y = (self.y * h as f64).floor().min((h - 1) as f64) as usize;
        let seed = y * w + x;
        let pixels = photo.as_raw().as_chunks::<3>().0;
        let sample = pixels[seed];
        let limit = 6. + 1.5 * f32::from(self.tolerance);
        let mut mask = vec![0u8; pixels.len()];
        // Mark pixels when enqueued. 0 is unseen, 1 is rejected and 2..255
        // are coverage values, softened near the colour cutoff.
        mask[seed] = 255;
        let mut todo = VecDeque::from([seed]);
        while let Some(i) = todo.pop_front() {
            ensure!(
                todo.len() < 2_000_000,
                "Selection too complex. Reduce backdrop tolerance."
            );
            let mut visit = |j: usize| {
                if mask[j] != 0 {
                    return;
                }
                let rgb = pixels[j];
                let dist = (0..3)
                    .map(|k| f32::from(rgb[k].abs_diff(sample[k])).powi(2))
                    .sum::<f32>();
                mask[j] = 1;
                if dist < limit * limit {
                    let t = ((1. - dist.sqrt() / limit) / 0.3).clamp(0., 1.);
                    let weight = (254. * t * t * (3. - 2. * t)).round() as u8;
                    if weight > 0 {
                        mask[j] = weight + 1;
                        todo.push_back(j);
                    }
                }
            };
            if !i.is_multiple_of(w) {
                visit(i - 1)
            }
            if !(i + 1).is_multiple_of(w) {
                visit(i + 1)
            }
            if i >= w {
                visit(i - w)
            }
            if i + w < pixels.len() {
                visit(i + w)
            }
        }
        Ok(mask)
    }
}

pub fn apply(photo: &mut RgbImage, backdrop: Option<Backdrop>, mask_only: bool) -> Result<()> {
    let Some(b) = backdrop else { return Ok(()) };
    let mask = b.mask(photo)?;
    for (px, weight) in photo.pixels_mut().zip(mask) {
        let alpha = u32::from(weight.saturating_sub(1)) * u32::from(b.opacity);
        if mask_only {
            px.0 = [((alpha * 255 + 12700) / 25400) as u8; 3];
        } else if alpha > 0 {
            for (channel, colour) in px.0.iter_mut().zip(b.colour) {
                *channel =
                    ((u32::from(*channel) * (25400 - alpha) + u32::from(colour) * alpha + 12700)
                        / 25400) as u8;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use serde_json::json;
    #[test]
    fn connectivity_soft_edges_and_mask_agree() {
        let base = RgbImage::from_fn(8, 5, |x, y| {
            Rgb(match (x, y) {
                (3, _) => [200, 100, 20],
                (2, 2) => [40, 10, 10],
                _ => [10, 10, 10],
            })
        });
        let mut image = base.clone();
        let b = Backdrop {
            x: 0.,
            y: 1.,
            colour: [250, 220, 0],
            opacity: 100,
            tolerance: 20,
        };
        apply(&mut image, Some(b), false).unwrap();
        assert_eq!(image[(1, 1)].0, b.colour);
        assert_eq!(image[(3, 2)], base[(3, 2)]);
        assert_eq!(image[(4, 2)], base[(4, 2)]);
        assert!((41..250).contains(&image[(2, 2)].0[0]));
        let mut mask = base.clone();
        apply(&mut mask, Some(b), true).unwrap();
        assert_eq!(mask[(0, 0)].0, [255; 3]);
        assert_eq!(mask[(7, 0)].0, [0; 3]);
        assert!((1..255).contains(&mask[(2, 2)].0[0]));
        let mut half = base;
        apply(
            &mut half,
            Some(Backdrop {
                x: 1.,
                y: 0.,
                opacity: 50,
                ..b
            }),
            false,
        )
        .unwrap();
        assert_eq!(half[(7, 4)].0, [130, 115, 5]);
        assert_eq!(half[(0, 0)].0, [10; 3]);
        let mut value = json!({"backdrop":b});
        assert!(read(&value).unwrap().is_some());
        for (name, v) in [
            ("x", json!(-0.01)),
            ("tolerance", json!(0)),
            ("opacity", json!(101)),
            ("colour", json!([256, 0, 0])),
        ] {
            value["backdrop"] = json!(b);
            value["backdrop"][name] = v;
            assert!(read(&value).is_err());
        }
    }
}
