//! Axis-aligned, normalised edges in the oriented original. Keep local tools
//! in original coordinates and crop only the finished pixels.
use super::*;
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

    pub(super) fn apply(self, image: image::RgbImage) -> image::RgbImage {
        let [left, top, right, bottom] = self.0;
        let interval = |lo: f64, hi: f64, size: u32| {
            let edge = |n: f64| (n * f64::from(size)).round() as u32;
            let start = edge(lo).min(size - 1);
            (start, edge(hi).max(start + 1) - start)
        };
        let (x, w) = interval(left, right, image.width());
        let (y, h) = interval(top, bottom, image.height());
        image::imageops::crop_imm(&image, x, y, w, h).to_image()
    }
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
