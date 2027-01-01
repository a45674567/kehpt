//! Per-photo Lightroom framing. Adobe records the two diagonal corners in
//! stored-image coordinates. Kehpt's decoder has already applied EXIF and
//! its crop is relative to the border-free, straightened image.
use super::*;
use image::ImageDecoder;
use std::{
    cell::OnceCell,
    collections::BTreeMap,
    io::{BufReader, Cursor},
};

#[derive(Clone, Copy)]
struct Stored {
    aspect: f64,
    turns: u8,
}

fn turns(code: u8) -> Option<u8> {
    match code {
        1 => Some(0),
        6 => Some(1),
        3 => Some(2),
        8 => Some(3),
        _ => None, // A reflection cannot be represented by a rotation.
    }
}

fn header(path: &Path) -> Option<Stored> {
    if !path.is_absolute() || path.is_symlink() || !path.is_file() {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    match photo::ext(path).as_str() {
        "jpg" | "jpeg" => {
            // The JPEG decoder buffers its entire input. Only give it the
            // header prefix and decline a crop if the header doesn't fit.
            let mut bytes = Vec::new();
            let mut limit = 16384;
            loop {
                let more = limit - bytes.len();
                let read = (&mut file).take(more as u64).read_to_end(&mut bytes).ok()?;
                if let Ok(jpeg) = image::codecs::jpeg::JpegDecoder::new(Cursor::new(&bytes)) {
                    return metadata(jpeg);
                }
                if read < more || limit >= 2 * 1024 * 1024 {
                    return None;
                }
                limit = (limit * 4).min(2 * 1024 * 1024);
            }
        }
        "tif" | "tiff" => {
            metadata(image::codecs::tiff::TiffDecoder::new(BufReader::new(file)).ok()?)
        }
        _ => None,
    }
}

fn metadata(mut decoder: impl ImageDecoder) -> Option<Stored> {
    let (w, h) = decoder.dimensions();
    let turns = turns(decoder.orientation().ok()?.to_exif())?;
    (w > 0 && h > 0).then_some(Stored {
        aspect: f64::from(w) / f64::from(h),
        turns,
    })
}

// Read the file header at most once, even for many virtual copies.
pub(crate) struct Source<'a> {
    path: &'a Path,
    stored: OnceCell<Option<Stored>>,
}
impl<'a> Source<'a> {
    pub fn new(path: &'a Path) -> Self {
        Self {
            path,
            stored: OnceCell::new(),
        }
    }
    pub fn frame(&self, orientation: &Value) -> Frame<'_> {
        let declared = match orientation.as_str().map(str::trim) {
            None if orientation.is_null() => None,
            Some("AB") => Some(1),
            Some("BC") => Some(6),
            Some("CD") => Some(3),
            Some("DA") => Some(8),
            Some(s) => Some(s.parse().unwrap_or_default()),
            None => Some(
                orientation
                    .as_u64()
                    .and_then(|v| v.try_into().ok())
                    .unwrap_or_default(),
            ),
        };
        Frame {
            source: self,
            declared,
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Frame<'a> {
    source: &'a Source<'a>,
    // Zero is a malformed, conflicting or unsupported declaration.
    declared: Option<u8>,
}
impl Frame<'_> {
    pub fn declare(&mut self, value: &str) {
        let code = value.trim().parse::<u8>().unwrap_or_default();
        self.declared = Some(if self.declared.is_none_or(|v| v == code) {
            code
        } else {
            0
        });
    }

    pub fn import(self, fields: &mut BTreeMap<&str, &str>) -> Imported {
        let mut result = Imported::default();
        if self.declared.is_none() && !fields.contains_key("CropLeft") {
            return result;
        }
        let raw = photo::raw_photo(self.source.path);
        let stored = if raw && self.declared.is_none_or(|v| v == 1) {
            // Keep support for simple RAW crops. Never infer LibRaw's
            // active area or rotation from a JPEG preview in a RAW file.
            Some(Stored {
                aspect: 1.,
                turns: 0,
            })
        } else if raw {
            None
        } else {
            *self.source.stored.get_or_init(|| header(self.source.path))
        };
        let Some(stored) = stored else {
            result.unresolved = self.declared.is_some();
            return result;
        };
        let Some(target) = self.declared.map_or(Some(stored.turns), turns) else {
            result.unresolved = true;
            return result;
        };
        let delta = (target + 4 - stored.turns) % 4;
        if delta != 0 {
            result.rotation = Some(json!([delta, 0]));
        }
        if let Some((edges, angle)) = rectangle(fields, stored.aspect, target, raw) {
            for k in [
                "CropLeft",
                "CropTop",
                "CropRight",
                "CropBottom",
                "CropAngle",
            ] {
                fields.remove(k);
            }
            result.edges = Some(json!(edges));
            if angle != 0 {
                result.rotation = Some(json!([delta, angle]));
            }
        }
        result
    }
}

#[derive(Default)]
pub(crate) struct Imported {
    pub edges: Option<Value>,
    pub rotation: Option<Value>,
    pub unresolved: bool,
}

fn rectangle(
    fields: &BTreeMap<&str, &str>,
    aspect: f64,
    target: u8,
    raw: bool,
) -> Option<([f64; 4], i16)> {
    if fields
        .get("HasCrop")
        .is_some_and(|x| !matches!(*x, "true" | "True" | "1"))
        || fields.iter().any(|(&k, &value)| match k {
            "PerspectiveScale" => value.parse::<f64>() != Ok(100.),
            "StraightenAngle"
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
    let n = |key: &str| fields.get(key)?.parse::<f64>().ok();
    let bounds = [
        n("CropLeft")?,
        n("CropTop")?,
        n("CropRight")?,
        n("CropBottom")?,
    ];
    let degrees = fields
        .get("CropAngle")
        .unwrap_or(&"0")
        .parse::<f64>()
        .ok()?;
    if !(-45.0..=45.).contains(&degrees) || (raw && degrees != 0.) || !Crop::valid(bounds) {
        return None;
    }
    if degrees == 0. && target == 0 {
        return Some((bounds, 0));
    }
    // Camera Raw measures the tilt of the frame. Rotate the photo in
    // the opposite direction, then account for the automatic edge trim.
    let angle = (-100. * degrees).round() as i16;
    let rotation = Rotation {
        turns: target,
        angle,
    };
    let map = rotation.mapping(if rotation.swaps_axes() {
        1. / aspect
    } else {
        aspect
    });
    let [l, t, r, b] = bounds;
    let [x, y] = map.display([l, t]);
    let [u, v] = map.display([r, b]);
    // A diagonal that crosses over on either axis describes an
    // inverted frame, not a crop we can safely mirror into existence.
    if (x < u) != matches!(target, 0 | 3) || (y < v) != matches!(target, 0 | 1) {
        return None;
    }
    let edges = [x.min(u), y.min(v), x.max(u), y.max(v)];
    // Never clamp a frame that needs pixels outside the supported area.
    Crop::valid(edges).then_some((edges, angle))
}
