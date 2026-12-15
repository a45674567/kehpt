//! Local light and colour adjustments in the oriented image, after repairs
//! and before global grading. No full-frame mask buffers are needed.
use anyhow::{ensure, Result};
use image::RgbImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Linear,
    Radial,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    shape: Shape,
    start: [f64; 2],
    end: [f64; 2],
    invert: bool,
    feather: u8,
    exposure: f64,
    saturation: i16,
}

pub fn read(record: &Value) -> Result<Vec<Gradient>> {
    let Some(data) = record.get("gradients") else {
        return Ok(vec![]);
    };
    ensure!(
        data.as_array().is_some_and(|v| v.len() <= 8),
        "Expected up to 8 gradients"
    );
    let gradients: Vec<Gradient> = serde_json::from_value(data.clone())?;
    for g in &gradients {
        ensure!(
            g.start
                .iter()
                .chain(&g.end)
                .all(|v| (0.0..=1.0).contains(v))
                && (g.start[0] - g.end[0]).hypot(g.start[1] - g.end[1]) >= 0.005
                && (1..=100).contains(&g.feather)
                && (-4.0..=4.0).contains(&g.exposure)
                && (-100..=100).contains(&g.saturation),
            "Invalid gradient. Check both points and the adjustment range."
        );
    }
    Ok(gradients)
}

struct Mask {
    shape: Shape,
    origin: [f32; 2],
    delta: [f32; 2],
    norm: f32,
    width: f32,
    invert: bool,
    gain: f32,
    saturation: f32,
}
impl Mask {
    fn new(g: &Gradient, w: u32, h: u32) -> Self {
        let scale = |[x, y]: [f64; 2]| [x as f32 * w as f32, y as f32 * h as f32];
        let origin = scale(g.start);
        let [x, y] = scale(g.end);
        let delta = [x - origin[0], y - origin[1]];
        Self {
            shape: g.shape,
            origin,
            delta,
            norm: 1. / (delta[0] * delta[0] + delta[1] * delta[1]),
            width: 100. / g.feather as f32,
            invert: g.invert,
            gain: (g.exposure as f32).exp2() - 1.,
            saturation: g.saturation as f32 / 100.,
        }
    }
    fn weight(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x - self.origin[0], y - self.origin[1]);
        let t = match self.shape {
            Shape::Linear => 1. - (x * self.delta[0] + y * self.delta[1]) * self.norm,
            Shape::Radial => 1. - ((x * x + y * y) * self.norm).sqrt(),
        };
        let t = (t * self.width).clamp(0., 1.);
        let weight = t * t * (3. - 2. * t);
        if self.invert {
            1. - weight
        } else {
            weight
        }
    }
}

// A single conversion in and out of linear sRGB preserves precision through
// overlapping adjustments, even when an intermediate highlight exceeds white.
static LINEAR: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| crate::edit::linear(i as u8) as f32));
static SRGB: LazyLock<Vec<u8>> = LazyLock::new(|| {
    (0..=65535)
        .map(|i| crate::edit::srgb(i as f64 / 65535.))
        .collect()
});

pub fn apply(photo: &mut RgbImage, gradients: &[Gradient], inspect: Option<usize>) -> Result<()> {
    ensure!(
        inspect.is_none_or(|i| i < gradients.len()),
        "Select an existing gradient"
    );
    if gradients.is_empty() {
        return Ok(());
    }
    let (w, h) = photo.dimensions();
    let masks: Vec<_> = gradients.iter().map(|g| Mask::new(g, w, h)).collect();
    let decode = &*LINEAR;
    let encode = &*SRGB;
    ensure!(w > 0 && h > 0, "Empty gradient image");
    photo
        .as_mut()
        .par_chunks_exact_mut(3 * w as usize)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                if let Some(i) = inspect {
                    p.fill((masks[i].weight(x, y) * 255.).round() as u8);
                    continue;
                }
                let mut rgb = p.map(|b| decode[b as usize]);
                for m in &masks {
                    let a = m.weight(x, y);
                    if a == 0. {
                        continue;
                    }
                    let gain = 1. + m.gain * a;
                    let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
                    rgb = rgb.map(|c| (c + (c - luma) * m.saturation * a) * gain);
                }
                *p = rgb.map(|c| encode[(c.clamp(0., 1.) * 65535.).round() as usize]);
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use serde_json::json;
    fn sample() -> Value {
        json!({"shape":"linear","start":[0.25,0.5],"end":[0.75,0.5],"feather":100,"invert":false,"exposure":1,"saturation":0})
    }
    #[test]
    fn gradients_have_bounded_geometry_and_adjustments() {
        assert!(read(&Value::Null).unwrap().is_empty());
        for (key, value) in [
            ("end", json!([0.25, 0.5])),
            ("start", json!([-0.1, 0.5])),
            ("feather", json!(0)),
            ("shape", json!("unknown")),
            ("exposure", json!(-4.1)),
            ("saturation", json!(101)),
        ] {
            let mut g = sample();
            g[key] = value;
            assert!(read(&json!({"gradients":[g]})).is_err());
        }
        assert!(read(&json!({"gradients":vec![sample();9]})).is_err());
    }
    #[test]
    fn linear_light_and_overlaps_preserve_unaffected_pixels() {
        let mut g = read(&json!({"gradients":[sample()]})).unwrap()[0];
        let mut image = RgbImage::from_pixel(101, 25, Rgb([100, 120, 200]));
        apply(&mut image, &[g], None).unwrap();
        assert_eq!(image[(0, 0)].0, [138, 165, 255]);
        assert_eq!(image[(100, 0)].0, [100, 120, 200]);
        assert!(image[(50, 0)][0] > 100 && image[(50, 0)][0] < 138);
        let original = RgbImage::from_fn(256, 1, |x, _| Rgb([x as u8; 3]));
        let mut im = original.clone();
        g.exposure = 0.;
        apply(&mut im, &[g], None).unwrap();
        assert_eq!(original, im);
        let mut other = g;
        g.exposure = 3.;
        other.exposure = -3.;
        g.invert = true;
        other.invert = true;
        apply(&mut im, &[g, other], None).unwrap();
        assert_eq!(im[(230, 0)], original[(230, 0)]);
        g.saturation = -100;
        g.exposure = 0.;
        apply(&mut image, &[g], None).unwrap();
        let [r, b, c] = image[(100, 0)].0;
        assert!(r == b && b == c);
    }
    #[test]
    fn radial_masks_are_round_in_non_square_photos_and_invert() {
        let mut g = read(&json!({"gradients":[sample()]})).unwrap()[0];
        g.shape = Shape::Radial;
        g.start = [0.5, 0.5];
        let mut im = RgbImage::new(101, 61);
        apply(&mut im, &[g], Some(0)).unwrap();
        assert_eq!(im[(50, 30)].0, [255; 3]);
        assert_eq!(im[(50, 60)].0, [0; 3]);
        let mid = im[(63, 30)][0];
        assert_eq!(im[(50, 17)][0], mid);
        g.invert = true;
        apply(&mut im, &[g], Some(0)).unwrap();
        assert_eq!(im[(63, 30)][0], 255 - mid);
        g.feather = 10;
        apply(&mut im, &[g], Some(0)).unwrap();
        assert_eq!(im[(63, 30)][0], 0);
        assert!(apply(&mut im, &[g], Some(1)).is_err());
    }
}
