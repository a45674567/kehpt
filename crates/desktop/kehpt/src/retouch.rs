//! Per-frame repairs in oriented image coordinates. Each operation samples
//! the result of earlier ones, before colour and grain are applied.
pub mod backdrop;
pub mod gradient;
mod subject;
pub mod tracking;
use anyhow::{ensure, Result};
use image::{imageops, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    mode: Mode,
    x: f64,
    y: f64,
    source_x: f64,
    source_y: f64,
    radius: f64,
    opacity: f64,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Heal,
    Clone,
}

pub fn read(record: &Value) -> Result<Vec<Spot>> {
    let Some(items) = record.get("spots") else {
        return Ok(vec![]);
    };
    ensure!(
        items.as_array().is_some_and(|a| a.len() <= 96),
        "Use at most 96 repairs per photo"
    );
    let spots: Vec<Spot> = serde_json::from_value(items.clone())?;
    for s in &spots {
        ensure!(
            [s.x, s.y, s.source_x, s.source_y]
                .into_iter()
                .all(|n| (0.0..=1.0).contains(&n))
                && (0.002..=0.08).contains(&s.radius)
                && (0.01..=1.0).contains(&s.opacity),
            "Invalid repair coordinates or brush settings"
        );
    }
    Ok(spots)
}

pub fn apply(image: &mut RgbImage, spots: &[Spot]) {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let pixel = |n: f64, size: u32| (n * f64::from(size)).floor().min(f64::from(size - 1)) as i64;
    for spot in spots {
        let radius = (spot.radius * f64::from(w.min(h))).max(1.);
        let r = radius.ceil() as i64;
        let x = pixel(spot.x, w);
        let y = pixel(spot.y, h);
        let sx = pixel(spot.source_x, w);
        let sy = pixel(spot.source_y, h);
        // Clip both rectangles together. Snapshot only the source patch so
        // overlapping strokes cannot smear or require a second full image.
        let left = -r.min(x).min(sx);
        let top = -r.min(y).min(sy);
        let right = r.min(i64::from(w) - 1 - x.max(sx));
        let bottom = r.min(i64::from(h) - 1 - y.max(sy));
        let patch = imageops::crop_imm(
            image,
            (sx + left) as u32,
            (sy + top) as u32,
            (right - left + 1) as u32,
            (bottom - top + 1) as u32,
        )
        .to_image();
        let coords = |i: u32, j: u32| {
            let dx = left + i64::from(i);
            let dy = top + i64::from(j);
            (
                (x + dx) as u32,
                (y + dy) as u32,
                (dx * dx + dy * dy) as f64 / (radius * radius),
            )
        };
        let mut offset = [0.; 3];
        if matches!(spot.mode, Mode::Heal) {
            // Match mean colour at the seam, excluding the blemish itself.
            let mut n = 0u64;
            for (i, j, source) in patch.enumerate_pixels() {
                let (u, v, d) = coords(i, j);
                if (0.64..=1.).contains(&d) {
                    let target = image.get_pixel(u, v);
                    n += 1;
                    for (c, delta) in offset.iter_mut().enumerate() {
                        *delta += f64::from(target[c]) - f64::from(source[c]);
                    }
                }
            }
            offset = offset.map(|d| d / n.max(1) as f64);
        }
        for (i, j, source) in patch.enumerate_pixels() {
            let (u, v, d) = coords(i, j);
            if d >= 1. {
                continue;
            }
            let t = ((1. - d) / 0.60).min(1.);
            let amount = spot.opacity * t * t * (3. - 2. * t);
            let target = image.get_pixel_mut(u, v);
            for c in 0..3 {
                let old = f64::from(target[c]);
                let replacement = (f64::from(source[c]) + offset[c]).clamp(0., 255.);
                target[c] = (old + (replacement - old) * amount).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use serde_json::json;
    #[test]
    fn healing_matches_surroundings_and_cloning_preserves_texture() {
        for (w, h) in [(200, 100), (100, 200), (400, 200)] {
            let mut original =
                RgbImage::from_fn(w, h, |x, _| Rgb([if x < w / 2 { 60 } else { 150 }; 3]));
            original.put_pixel(w / 4, h / 2, Rgb([80; 3]));
            original.put_pixel(3 * w / 4, h / 2, Rgb([0; 3]));
            for (mode, amount, expected) in
                [("heal", 1., 170), ("clone", 1., 80), ("clone", 0.5, 40)]
            {
                let mut photo = original.clone();
                let repairs=read(&json!({"spots":[{"mode":mode,"x":0.75,"y":0.5,"source_x":0.25,"source_y":0.5,"radius":0.05,"opacity":amount}]})).unwrap();
                apply(&mut photo, &repairs);
                assert_eq!(photo.get_pixel(3 * w / 4, h / 2).0, [expected; 3]);
                assert_eq!(photo.get_pixel(w / 4, h / 2).0, [80; 3]);
                assert_eq!(photo.get_pixel(w - 1, h - 1).0, [150; 3]);
            }
        }
    }
    #[test]
    fn bounded_and_safe_at_edges() {
        let spot = json!({"mode":"clone","x":0.,"y":1.,"source_x":1.,"source_y":0.,"radius":0.08,"opacity":1.});
        let mut im = RgbImage::new(1, 1);
        apply(&mut im, &read(&json!({"spots":[spot]})).unwrap());
        assert!(read(&json!({"spots":vec![spot.clone();97]})).is_err());
        for (key, value) in [
            ("radius", json!(10)),
            ("mode", json!("blur")),
            ("x", json!(-0.01)),
            ("extra", json!(0)),
        ] {
            let mut invalid = spot.clone();
            invalid[key] = value;
            assert!(read(&json!({"spots":[invalid]})).is_err());
        }
    }
}
