//! Normalised crop edges after turning and straightening. Keep local tools
//! in original coordinates and crop only the finished pixels.
use super::*;
use kehpt_render::framing::Rotation;
use rayon::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Crop([f64; 4]);

impl Crop {
    fn valid([l, t, r, b]: [f64; 4]) -> bool {
        [l, t, r, b].iter().all(|x| (0.0..=1.0).contains(x))
            && r - l >= 0.01 - 1e-9
            && b - t >= 0.01 - 1e-9
    }

    pub(super) fn read(settings: &Value) -> Result<Option<Self>> {
        let Some(edges) = settings.get("crop") else {
            return Ok(None);
        };
        let v: [f64; 4] = serde_json::from_value(edges.clone()).context("Invalid crop edges")?;
        ensure!(
            Self::valid(v),
            "Keep at least 1% of each dimension inside the original"
        );
        Ok((v != [0., 0., 1., 1.]).then_some(Self(v)))
    }

    pub(super) fn edges(&self) -> Value {
        json!(self.0)
    }

    fn bounds(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let [left, top, right, bottom] = self.0;
        let interval = |lo: f64, hi: f64, size: u32| {
            let edge = |n: f64| (n * f64::from(size)).round() as u32;
            let start = edge(lo).min(size - 1);
            (start, edge(hi).max(start + 1) - start)
        };
        let (x, w) = interval(left, right, width);
        let (y, h) = interval(top, bottom, height);
        (x, y, w, h)
    }
}

pub(super) fn rotation(settings: &Value) -> Result<Rotation> {
    let Some(raw) = settings.get("rotation") else {
        return Ok(Rotation::default());
    };
    let (turns, angle): (u8, i16) =
        serde_json::from_value(raw.clone()).context("Invalid photo rotation")?;
    Rotation::checked(turns, angle)
        .context("Use 0 to 3 quarter turns and an angle within 45 degrees")
}

pub(super) fn finish(
    image: image::RgbImage,
    crop: Option<Crop>,
    rotation: Rotation,
) -> image::RgbImage {
    if rotation == Rotation::default() {
        let Some(crop) = crop else {
            return image;
        };
        let (x, y, w, h) = crop.bounds(image.width(), image.height());
        return image::imageops::crop_imm(&image, x, y, w, h).to_image();
    }
    let (sw, sh) = image.dimensions();
    let (width, height) = if rotation.swaps_axes() {
        (sh, sw)
    } else {
        (sw, sh)
    };
    let map = rotation.mapping(f64::from(width) / f64::from(height));
    let dim = |size| (f64::from(size) * map.fit()).round().max(1.) as u32;
    let (width, height) = (dim(width), dim(height));
    let (x, y, w, h) = crop.unwrap_or(Crop([0., 0., 1., 1.])).bounds(width, height);
    let mut output = image::RgbImage::new(w, h);
    // Sample directly into the final crop. Exact quarter turns are a
    // permutation of the original bytes, including for odd dimensions.
    output
        .as_mut()
        .par_chunks_mut(3 * w as usize)
        .enumerate()
        .for_each(|(j, row)| {
            let v = (f64::from(y) + j as f64 + 0.5) / f64::from(height);
            for (i, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let u = (f64::from(x) + i as f64 + 0.5) / f64::from(width);
                let [a, b] = map.source([u, v]);
                let px = a * f64::from(sw);
                let py = b * f64::from(sh);
                let rgb = if rotation.angle == 0 {
                    image[((px as u32).min(sw - 1), (py as u32).min(sh - 1))].0
                } else {
                    interpolate(&image, px - 0.5, py - 0.5)
                };
                *pixel = rgb;
            }
        });
    output
}

fn interpolate(image: &image::RgbImage, x: f64, y: f64) -> [u8; 3] {
    // Interpolate in linear light so high contrast edges do not acquire
    // a dark fringe. Pixel centres are half a pixel inside the image.
    static LINEAR: std::sync::OnceLock<[f64; 256]> = std::sync::OnceLock::new();
    let linear = LINEAR.get_or_init(|| std::array::from_fn(|i| edit::linear(i as u8)));
    let axis = |p: f64, n: u32| {
        let p = p.clamp(0., f64::from(n - 1));
        (p as u32, (p as u32 + 1).min(n - 1), p.fract())
    };
    let (x0, x1, dx) = axis(x, image.width());
    let (y0, y1, dy) = axis(y, image.height());
    let (a, b, c, d) = (
        image[(x0, y0)],
        image[(x1, y0)],
        image[(x0, y1)],
        image[(x1, y1)],
    );
    std::array::from_fn(|i| {
        let mix = |p: u8, q: u8| linear[p as usize] * (1. - dx) + linear[q as usize] * dx;
        edit::srgb(mix(a[i], b[i]) * (1. - dy) + mix(c[i], d[i]) * dy)
    })
}

// Only per-photo settings may carry framing. Do not silently straighten,
// mirror or clamp an Adobe crop, or apply it as part of a shared preset.
pub(crate) fn import(fields: &mut BTreeMap<&str, &str>) -> Option<Value> {
    if fields
        .get("HasCrop")
        .is_some_and(|x| !matches!(*x, "true" | "True" | "1"))
    {
        return None;
    }
    let edges = ["CropLeft", "CropTop", "CropRight", "CropBottom"];
    let number = |k: &str| fields.get(k)?.parse::<f64>().ok();
    let v = [
        number(edges[0])?,
        number(edges[1])?,
        number(edges[2])?,
        number(edges[3])?,
    ];
    if !Crop::valid(v)
        || fields.iter().any(|(&k, &value)| match k {
            "PerspectiveScale" => value.parse::<f64>() != Ok(100.),
            "CropAngle"
            | "StraightenAngle"
            | "Rotate"
            | "FlipHorizontal"
            | "FlipVertical"
            | "CropConstrainToWarp"
            | "UprightTransformCount" => {
                !matches!(value, "false" | "False" | "Off") && value.parse::<f64>() != Ok(0.)
            }
            _ => k.starts_with("Perspective") && value.parse::<f64>() != Ok(0.),
        })
    {
        return None;
    }
    for k in edges {
        fields.remove(k);
    }
    fields.remove("CropAngle");
    Some(json!(v))
}
