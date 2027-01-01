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
    orientation: Rotation,
    area: [f64; 4],
}

fn orientation(code: u8) -> Option<Rotation> {
    // EXIF 5 and 7 describe a turn followed by a horizontal flip.
    // Our renderer flips first, so the equivalent turn is reversed.
    let (turns, mirrored) = match code {
        1 => (0, false),
        2 => (0, true),
        3 => (2, false),
        4 => (2, true),
        5 => (3, true),
        6 => (1, false),
        7 => (1, true),
        8 => (3, false),
        _ => return None,
    };
    Some(Rotation {
        turns,
        mirrored,
        angle: 0,
    })
}

fn relative_orientation(stored: Rotation, target: Rotation) -> Rotation {
    // The decoder already applied the file orientation. Compose the
    // requested orientation with its inverse. A flip reverses a turn.
    let mirrored = stored.mirrored != target.mirrored;
    let turns = if mirrored {
        target.turns + stored.turns
    } else {
        target.turns + 4 - stored.turns
    };
    Rotation {
        turns: turns % 4,
        mirrored,
        angle: 0,
    }
}

fn header(path: &Path) -> Option<Stored> {
    if !path.is_absolute() || path.is_symlink() || !path.is_file() {
        return None;
    }
    if photo::raw_photo(path) {
        let raw = photo::raw_frame(path)?;
        return Some(Stored {
            aspect: raw.aspect,
            orientation: orientation(raw.exif)?,
            area: raw.area,
        });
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
    let orientation = orientation(decoder.orientation().ok()?.to_exif())?;
    (w > 0 && h > 0).then_some(Stored {
        aspect: f64::from(w) / f64::from(h),
        orientation,
        area: [0., 0., 1., 1.],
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
            // The positions of the stored top-left and top-right
            // corners, with A through D clockwise from the top left.
            Some("AB") => Some(1),
            Some("BA") => Some(2),
            Some("DC") => Some(4),
            Some("AD") => Some(5),
            Some("CB") => Some(7),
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
        let Some(stored) = *self.source.stored.get_or_init(|| header(self.source.path)) else {
            result.unresolved = Some(if photo::raw_photo(self.source.path) {
                RAW_UNVERIFIED
            } else {
                "Orientation"
            });
            return result;
        };
        let Some(target) = self.declared.map_or(Some(stored.orientation), orientation) else {
            result.unresolved = Some("Orientation");
            return result;
        };
        let mut delta = relative_orientation(stored.orientation, target);
        if let Some((edges, angle)) = rectangle(fields, stored, target) {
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
            delta.angle = angle;
        }
        if delta != Rotation::default() {
            result.rotation = Some(encoded(delta));
        }
        result
    }
}

pub(crate) const RAW_UNVERIFIED: &str =
    "RAW framing unavailable. Check the original and packaged LibRaw decoder.";

#[derive(Default)]
pub(crate) struct Imported {
    pub edges: Option<Value>,
    pub rotation: Option<Value>,
    pub unresolved: Option<&'static str>,
}

fn rectangle(
    fields: &BTreeMap<&str, &str>,
    stored: Stored,
    target: Rotation,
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
    if !(-45.0..=45.).contains(&degrees) || !Crop::valid(bounds) {
        return None;
    }
    // Adobe's crop is relative to the default image area. LibRaw can
    // expose additional pixels at its edges for demosaicing.
    let [x, y, right, bottom] = stored.area;
    let [l, t, r, b] = bounds;
    let bounds = [
        x + l * (right - x),
        y + t * (bottom - y),
        x + r * (right - x),
        y + b * (bottom - y),
    ];
    if !Crop::valid(bounds) {
        return None;
    }
    let aspect = stored.aspect;
    if degrees == 0. && target == Rotation::default() {
        return Some((bounds, 0));
    }
    // Camera Raw measures the tilt of the frame. Rotate the photo in
    // the opposite direction, then account for the automatic edge trim.
    let angle = (degrees * if target.mirrored { 100. } else { -100. }).round() as i16;
    let rotation = Rotation { angle, ..target };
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
    let [left, top] = target.mapping(1.).display([0., 0.]);
    if (x < u) != (left == 0.) || (y < v) != (top == 0.) {
        return None;
    }
    let edges = [x.min(u), y.min(v), x.max(u), y.max(v)];
    // Never clamp a frame that needs pixels outside the supported area.
    Crop::valid(edges).then_some((edges, angle))
}
