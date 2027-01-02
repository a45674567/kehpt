//! Local light and colour adjustments in the oriented image, after repairs
//! and before global grading. No full-frame mask buffers are needed.
mod colour;
mod point;
use super::subject::{Guide, MatteEdges, Selection, Solid};
use crate::matte::Matte;
use anyhow::{ensure, Result};
use image::{GrayImage, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Linear,
    Radial,
    Brush,
    Luminance,
    Colour,
    Subject,
    Matte,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stroke {
    // Radius in thousandths of the short edge. Coordinates are in ten-thousandths
    // of the oriented width and height, independent of preview size.
    radius: u16,
    erase: bool,
    points: Vec<[u16; 2]>,
}

struct Segment {
    start: [f32; 2],
    delta: [f32; 2],
    length2: f32,
    radius: f32,
    erase: bool,
}

impl Segment {
    fn compile(strokes: &[Stroke], w: u32, h: u32) -> Vec<Self> {
        let pos = |[x, y]: [u16; 2]| [x as f32 * w as f32 / 10000., y as f32 * h as f32 / 10000.];
        let mut segments = Vec::new();
        for stroke in strokes {
            let mut start = pos(stroke.points[0]);
            let radius = stroke.radius as f32 * w.min(h) as f32 / 1000.;
            for &point in stroke
                .points
                .iter()
                .skip(usize::from(stroke.points.len() > 1))
            {
                let end = pos(point);
                let delta = [end[0] - start[0], end[1] - start[1]];
                segments.push(Self {
                    start,
                    delta,
                    length2: delta[0] * delta[0] + delta[1] * delta[1],
                    radius,
                    erase: stroke.erase,
                });
                start = end;
            }
        }
        segments
    }

    // Visit only the strip of the capsule intersecting this scanline.
    // Max/min coverage keeps a dense set of pointer events from darkening
    // the edge more than a sparse set along the same line.
    fn paint(&self, offset: usize, y: f32, row: &mut [f32], feather: f32) {
        let [sx, sy] = self.start;
        let sx = sx - offset as f32;
        let [dx, dy] = self.delta;
        let r = self.radius;
        let v = y - sy;
        if v < dy.min(0.) - r || v > dy.max(0.) + r {
            return;
        }
        let [a, b] = if dy == 0. {
            [0., 1.]
        } else {
            [(v - r) / dy, (v + r) / dy].map(|t| t.clamp(0., 1.))
        };
        let lo = (sx + (a * dx).min(b * dx) - r).floor() as usize;
        let hi = ((sx + (a * dx).max(b * dx) + r).ceil() as usize).min(row.len());
        if lo >= hi {
            return;
        }
        for (i, coverage) in row[lo..hi].iter_mut().enumerate() {
            let u = (lo + i) as f32 + 0.5 - sx;
            let t = if self.length2 == 0. {
                0.
            } else {
                ((u * dx + v * dy) / self.length2).clamp(0., 1.)
            };
            let d2 = (u - t * dx).powi(2) + (v - t * dy).powi(2);
            if d2 >= r * r {
                continue;
            }
            let amount = smooth((1. - d2.sqrt() / r) * feather);
            *coverage = if self.erase {
                coverage.min(1. - amount)
            } else {
                coverage.max(amount)
            };
        }
    }
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gradient {
    shape: Shape,
    #[serde(skip_serializing_if = "Option::is_none")]
    luminance: Option<Luminance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colour: Option<colour::Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    point_colour: Option<point::Range>,
    #[serde(skip_serializing_if = "Option::is_none")]
    matte: Option<Matte>,
    #[serde(skip_serializing_if = "Option::is_none")]
    asset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    strokes: Vec<Stroke>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    refine: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pattern: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    solid: bool,
    invert: bool,
    feather: u8,
    exposure: f64,
    saturation: i16,
    #[serde(default, skip_serializing_if = "zero")]
    warmth: i16,
    #[serde(default, skip_serializing_if = "zero")]
    tint: i16,
    #[serde(default = "opaque", skip_serializing_if = "full")]
    opacity: u8,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
}
/// Full strength between two CIE L* values, with a smooth transition
/// outside each endpoint. The input is repaired sRGB, before local grading.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Luminance {
    low: u8,
    high: u8,
    fade: u8,
}

impl Luminance {
    fn weight(self, light: f32) -> f32 {
        let distance = (self.low as f32 - light).max(light - self.high as f32);
        if distance <= 0. {
            1.
        } else if self.fade == 0 {
            0.
        } else {
            smooth(1. - distance / self.fade as f32)
        }
    }
}

fn lightness([r, g, b]: [u8; 3]) -> f32 {
    let lut = &*LINEAR;
    let y = 0.2126 * lut[r as usize] + 0.7152 * lut[g as usize] + 0.0722 * lut[b as usize];
    if y <= 216. / 24389. {
        y * (24389. / 27.)
    } else {
        116. * y.cbrt() - 16.
    }
}

fn zero(v: &i16) -> bool {
    *v == 0
}
fn opaque() -> u8 {
    100
}
fn full(v: &u8) -> bool {
    *v == opaque()
}

pub fn read(record: &Value) -> Result<Vec<Gradient>> {
    parse(record, false)
}
/// Portable projects store compressed alpha once, outside undo history.
pub(crate) fn portable(record: &Value) -> Result<Vec<Gradient>> {
    parse(record, true)
}
impl Gradient {
    pub(crate) fn has_point_colour(&self) -> bool {
        self.point_colour.is_some()
    }

    pub(crate) fn load_asset(&mut self, load: impl FnOnce(&str) -> Result<Matte>) -> Result<()> {
        if let Some(id) = self.asset.as_deref() {
            self.matte = Some(load(id)?);
        }
        Ok(())
    }
}
fn parse(record: &Value, portable: bool) -> Result<Vec<Gradient>> {
    let Some(data) = record.get("gradients") else {
        return Ok(vec![]);
    };
    ensure!(
        data.as_array().is_some_and(|v| v.len() <= 8),
        "Expected up to 8 local masks"
    );
    let gradients: Vec<Gradient> = serde_json::from_value(data.clone())?;
    let mut points = 0;
    let mut strokes = 0;
    for g in &gradients {
        ensure!(
            if portable {
                g.matte.is_none()
            } else {
                g.asset.is_none()
            },
            "Invalid mask storage"
        );
        for s in &g.strokes {
            points += s.points.len();
            strokes += 1;
            ensure!(
                strokes <= 96
                    && points <= 1200
                    && !s.points.is_empty()
                    && (3..=150).contains(&s.radius)
                    && s.points.iter().flatten().all(|v| *v <= 10000),
                "Invalid brush stroke or mask limit exceeded"
            );
        }
        if let Some(range) = &g.point_colour {
            ensure!(
                portable && g.colour.is_none() && range.valid(),
                "Invalid Point Colour settings or unsupported version."
            );
        }
        if let Some(range) = &g.colour {
            ensure!(
                portable && range.valid(),
                "Choose one to five distinct colours and values between 0 and 100 in Develop."
            );
        }
        if let Some(range) = g.luminance {
            ensure!(
                portable && range.low < range.high && range.high <= 100 && range.fade <= 100,
                "Choose an increasing luminance range and fade between 0 and 100 in Develop."
            );
        }
        let valid = match (g.shape, g.start, g.end) {
            (Shape::Colour, None, None) => g.colour.is_some() || g.point_colour.is_some(),
            (Shape::Luminance, None, None) => g.luminance.is_some(),
            (Shape::Matte, None, None) if portable => g.asset.as_ref().is_some_and(|id| {
                id.len() == 64
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }),
            (Shape::Matte, None, None) => {
                let Some(matte) = &g.matte else {
                    anyhow::bail!("Missing subject mask");
                };
                matte.decode()?;
                true
            }
            (Shape::Brush, None, None) => !g.strokes.is_empty(),
            (Shape::Linear | Shape::Radial | Shape::Subject, Some(a), Some(b)) => {
                a.iter().chain(&b).all(|v| (0.0..=1.0).contains(v))
                    && (a[0] - b[0]).hypot(a[1] - b[1]) >= 0.005
            }
            _ => false,
        };
        ensure!(
            valid
                && (matches!(g.shape, Shape::Matte) == (g.matte.is_some() || g.asset.is_some()))
                && (!g.refine || matches!(g.shape, Shape::Subject | Shape::Matte))
                && (!g.pattern || (g.refine && matches!(g.shape, Shape::Subject)))
                && (!g.solid || (matches!(g.shape, Shape::Subject) && !g.refine))
                && (1..=100).contains(&g.feather)
                && (-4.0..=4.0).contains(&g.exposure)
                && (-100..=100).contains(&g.saturation)
                && (-100..=100).contains(&g.warmth)
                && (-100..=100).contains(&g.tint)
                && g.opacity <= 100
                && g.name.chars().count() <= 48
                && !g.name.chars().any(char::is_control),
            "Invalid local mask. Check the geometry and adjustments."
        );
    }
    Ok(gradients)
}

enum Subject<'a> {
    Guided(&'a Guide, Selection),
    Solid(Solid),
    Matte(GrayImage, [f32; 2], Option<MatteEdges<'a>>),
}

/// Shared by all active masks. Memory is bounded by one render strip.
struct Samples {
    light: Vec<f32>,
    lab: Vec<[f32; 3]>,
    hsl: Vec<point::Hsl>,
}

struct Mask<'a> {
    subject: Option<Subject<'a>>,
    segments: Vec<Segment>,
    shape: Shape,
    luminance: Option<Luminance>,
    colour: Option<colour::Selection>,
    point: Option<point::Selection>,
    origin: [f32; 2],
    delta: [f32; 2],
    norm: f32,
    width: f32,
    invert: bool,
    gain: f32,
    saturation: f32,
    balance: [f32; 3],
    opacity: f32,
}

// Relative warm/cool and green/magenta axes, normalized so neutral
// inputs retain their linear luminance before clipping.
fn balance(warmth: i16, tint: i16) -> [f32; 3] {
    let w = f32::from(warmth) / 100.;
    let t = f32::from(tint) / 100.;
    let rgb = [w + t * 0.5, -t * 0.5, -w + t * 0.5].map(f32::exp2);
    let y = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    rgb.map(|c| c / y - 1.)
}
impl<'a> Mask<'a> {
    fn new(g: &Gradient, w: u32, h: u32, guide: Option<&'a Guide>) -> Result<Self> {
        ensure!(
            !matches!(g.shape, Shape::Matte) || g.matte.is_some(),
            "Missing project mask"
        );
        let scale = |[x, y]: [f64; 2]| [x as f32 * w as f32, y as f32 * h as f32];
        let origin = scale(g.start.unwrap_or([0., 0.]));
        let [x, y] = scale(g.end.unwrap_or([1., 1.]));
        let delta = [x - origin[0], y - origin[1]];
        let subject = if let Some(matte) = &g.matte {
            let pixels = matte.decode()?;
            let scale = [
                pixels.width() as f32 / w as f32,
                pixels.height() as f32 / h as f32,
            ];
            let edges = guide
                .filter(|_| g.refine)
                .map(|guide| guide.matte_edges(&pixels));
            Some(Subject::Matte(pixels, scale, edges))
        } else {
            guide
                .filter(|_| matches!(g.shape, Shape::Subject))
                .map(|guide| {
                    if g.solid {
                        Subject::Solid(guide.solid(origin, [x, y], g.feather))
                    } else {
                        Subject::Guided(
                            guide,
                            guide.select(origin, [x, y], g.feather, g.refine, g.pattern),
                        )
                    }
                })
        };
        Ok(Self {
            subject,
            shape: g.shape,
            luminance: g.luminance,
            colour: g.colour.as_ref().map(colour::Selection::new),
            point: g.point_colour.as_ref().map(point::Selection::new),
            segments: Segment::compile(&g.strokes, w, h),
            origin,
            delta,
            norm: 1. / (delta[0] * delta[0] + delta[1] * delta[1]),
            width: 100. / g.feather as f32,
            invert: g.invert,
            gain: (g.exposure as f32).exp2() - 1.,
            saturation: g.saturation as f32 / 100.,
            balance: balance(g.warmth, g.tint),
            opacity: f32::from(g.opacity) / 100.,
        })
    }
    fn base(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x - self.origin[0], y - self.origin[1]);
        let t = match self.shape {
            Shape::Linear => 1. - (x * self.delta[0] + y * self.delta[1]) * self.norm,
            Shape::Radial => 1. - ((x * x + y * y) * self.norm).sqrt(),
            Shape::Brush | Shape::Subject | Shape::Matte | Shape::Luminance | Shape::Colour => 0.,
        };
        smooth(t * self.width)
    }
    fn scanline(&self, offset: usize, y: f32, pixels: &[[u8; 3]], samples: &Samples) -> Vec<f32> {
        if self.segments.is_empty()
            && self.subject.is_none()
            && !matches!(self.shape, Shape::Luminance | Shape::Colour)
        {
            return Vec::new();
        }
        let mut line: Vec<_> = pixels
            .iter()
            .enumerate()
            .map(|(x, p)| {
                if let (Shape::Luminance, Some(range)) = (self.shape, self.luminance) {
                    return range.weight(samples.light[x]);
                }
                if let (Shape::Colour, Some(range)) = (self.shape, &self.point) {
                    return range.weight(samples.hsl[x]);
                }
                if let (Shape::Colour, Some(range)) = (self.shape, &self.colour) {
                    return range.weight(samples.lab[x]);
                }
                let x = (offset + x) as f32 + 0.5;
                match &self.subject {
                    Some(Subject::Guided(guide, mask)) => guide.sample(mask, x, y, p),
                    Some(Subject::Solid(key)) => key.sample(p),
                    Some(Subject::Matte(plane, [sx, sy], edges)) => {
                        let (w, h) = plane.dimensions();
                        let u = (x * sx - 0.5).clamp(0., (w - 1) as f32);
                        let v = (y * sy - 0.5).clamp(0., (h - 1) as f32);
                        let (a, b) = (u as u32, v as u32);
                        let row = |j| {
                            let l = f32::from(plane[(a, j)][0]);
                            let r = f32::from(plane[((a + 1).min(w - 1), j)][0]);
                            l + (r - l) * u.fract()
                        };
                        let top = row(b);
                        let base = (top + (row((b + 1).min(h - 1)) - top) * v.fract()) / 255.;
                        edges
                            .as_ref()
                            .map_or(base, |edge| edge.sample(x, y, p, base))
                    }
                    None => self.base(x, y),
                }
            })
            .collect();
        for s in &self.segments {
            s.paint(offset, y, &mut line, self.width)
        }
        line
    }
    fn weight(&self, offset: usize, x: usize, y: f32, line: &[f32], samples: &Samples) -> f32 {
        let weight = line
            .get(x)
            .copied()
            .unwrap_or_else(|| self.base((offset + x) as f32 + 0.5, y));
        let oriented = if self.invert { 1. - weight } else { weight };
        // A standalone range can be extended with paint. On other layers
        // the range limits the final selection, including paint and inversion.
        let limited = match (self.shape, self.luminance) {
            (Shape::Luminance, _) | (_, None) => oriented,
            (_, Some(range)) => oriented * range.weight(samples.light[x]),
        };
        if let Some(range) = &self.point {
            let weight = if matches!(self.shape, Shape::Colour) {
                limited
            } else {
                limited * range.weight(samples.hsl[x])
            };
            // Tiny linear-light contributions can still lift a dark sRGB
            // channel. Black in the 8-bit selection must mean no edit.
            return if weight * 255. < 0.5 { 0. } else { weight };
        }
        match (self.shape, &self.colour) {
            (Shape::Colour, _) | (_, None) => limited,
            (_, Some(range)) => limited * range.weight(samples.lab[x]),
        }
    }
}

// Bake the selection including corrections, leaving inversion editable.
pub fn coverage(mut rgb: RgbImage, layer: &Gradient) -> Result<GrayImage> {
    ensure!(
        matches!(layer.shape, Shape::Matte | Shape::Subject | Shape::Brush),
        "Choose a subject or brush mask to refine."
    );
    let mut base = layer.clone();
    base.invert = false;
    // Project refinement carries the live tonal limit to the new matte.
    base.luminance = None;
    base.colour = None;
    base.point_colour = None;
    apply(&mut rgb, &[base], Some(0))?;
    Ok(GrayImage::from_fn(rgb.width(), rgb.height(), |x, y| {
        image::Luma([rgb[(x, y)][0]])
    }))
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
    render(photo, gradients, inspect, None)
}

/// Capture the selected layer during the same pass as the adjustments.
/// Like mask-only inspection this shows selection before adjustment opacity.
pub(crate) fn apply_with_selection(
    photo: &mut RgbImage,
    gradients: &[Gradient],
    index: usize,
) -> Result<GrayImage> {
    ensure!(index < gradients.len(), "Select an existing gradient");
    let mut selection = GrayImage::new(photo.width(), photo.height());
    render(photo, gradients, None, Some((index, &mut selection)))?;
    Ok(selection)
}

fn render(
    photo: &mut RgbImage,
    gradients: &[Gradient],
    inspect: Option<usize>,
    capture: Option<(usize, &mut GrayImage)>,
) -> Result<()> {
    ensure!(
        inspect.is_none_or(|i| i < gradients.len()),
        "Select an existing gradient"
    );
    if gradients.is_empty() {
        return Ok(());
    }
    let (w, h) = photo.dimensions();
    ensure!(w > 0 && h > 0, "Empty local adjustment image");
    let guide = gradients
        .iter()
        .any(|g| g.refine || matches!(g.shape, Shape::Subject))
        .then(|| Guide::new(photo));
    let masks: Vec<_> = gradients
        .iter()
        .map(|g| Mask::new(g, w, h, guide.as_ref()))
        .collect::<Result<_>>()?;
    let needs_light = masks
        .iter()
        .enumerate()
        .any(|(i, mask)| mask.luminance.is_some() && inspect.is_none_or(|target| i == target));
    let needs_colour = masks
        .iter()
        .enumerate()
        .any(|(i, mask)| mask.colour.is_some() && inspect.is_none_or(|target| i == target));
    let needs_point = masks
        .iter()
        .enumerate()
        .any(|(i, mask)| mask.point.is_some() && inspect.is_none_or(|target| i == target));
    let decode = &*LINEAR;
    let encode = &*SRGB;
    let selected = capture.as_ref().map(|(index, _)| *index);
    let render_row = |(y, row): (usize, &mut [u8]), mut selection: Option<&mut [u8]>| {
        let y = y as f32 + 0.5;
        // Bound scratch memory even when the source is a wide panorama.
        const STRIP: usize = 4096;
        for (chunk, strip) in row.as_chunks_mut::<3>().0.chunks_mut(STRIP).enumerate() {
            let offset = chunk * STRIP;
            let light: Vec<_> = if needs_light {
                strip.iter().copied().map(lightness).collect()
            } else {
                Vec::new()
            };
            let lab = if needs_colour {
                strip.iter().copied().map(colour::convert).collect()
            } else {
                Vec::new()
            };
            let hsl = if needs_point {
                strip.iter().copied().map(point::convert).collect()
            } else {
                Vec::new()
            };
            let samples = Samples { light, lab, hsl };
            let lines: [Vec<f32>; 8] = std::array::from_fn(|i| match masks.get(i) {
                Some(m) if inspect.is_none_or(|index| index == i) => {
                    m.scanline(offset, y, strip, &samples)
                }
                _ => Vec::new(),
            });
            for (x, p) in strip.iter_mut().enumerate() {
                if let Some(i) = inspect {
                    p.fill(
                        (masks[i].weight(offset, x, y, &lines[i], &samples) * 255.).round() as u8,
                    );
                    continue;
                }
                let mut rgb = p.map(|b| decode[b as usize]);
                for (i, (m, line)) in masks.iter().zip(&lines).enumerate() {
                    let weight = m.weight(offset, x, y, line, &samples);
                    if selected == Some(i) {
                        if let Some(out) = &mut selection {
                            out[offset + x] = (weight * 255.).round() as u8;
                        }
                    }
                    let a = weight * m.opacity;
                    if a == 0. {
                        continue;
                    }
                    if let Some(point) = &m.point {
                        rgb = point.adjust(rgb, a);
                    }
                    for (c, delta) in rgb.iter_mut().zip(m.balance) {
                        *c *= 1. + delta * a;
                    }
                    let gain = 1. + m.gain * a;
                    let luma = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
                    rgb = rgb.map(|c| (c + (c - luma) * m.saturation * a) * gain);
                }
                *p = rgb.map(|c| encode[(c.clamp(0., 1.) * 65535.).round() as usize]);
            }
        }
    };
    let rows = photo
        .as_mut()
        .par_chunks_exact_mut(3 * w as usize)
        .enumerate();
    if let Some((_, selection)) = capture {
        rows.zip_eq(selection.as_mut().par_chunks_exact_mut(w as usize))
            .for_each(|(row, out)| render_row(row, Some(out)));
    } else {
        rows.for_each(|row| render_row(row, None));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    use serde_json::json;
    fn range() -> Value {
        json!({"shape":"luminance","luminance":{"low":30,"high":70,"fade":10},
            "invert":false,"feather":55,"exposure":1.,"saturation":0})
    }

    #[test]
    fn luminance_tracks_perceptual_lightness_and_fades_smoothly() {
        for (rgb, expected) in [
            ([0; 3], 0.),
            ([255; 3], 100.),
            ([128; 3], 53.59),
            ([255, 0, 0], 53.23),
            ([0, 255, 0], 87.74),
            ([0, 0, 255], 32.30),
        ] {
            assert!((lightness(rgb) - expected).abs() < 0.05);
        }
        let mut band = Luminance {
            low: 30,
            high: 70,
            fade: 10,
        };
        for (l, expected) in [
            (20., 0.),
            (25., 0.5),
            (30., 1.),
            (70., 1.),
            (75., 0.5),
            (80., 0.),
        ] {
            assert_eq!(band.weight(l), expected);
        }
        band.fade = 0;
        assert_eq!(band.weight(29.99), 0.);
        assert_eq!(band.weight(30.), 1.);
    }

    #[test]
    fn range_validation_requires_ordered_endpoints_and_no_geometry() {
        let g = range();
        let data = json!({"gradients":[g]});
        assert_eq!(json!(portable(&data).unwrap()), data["gradients"]);
        assert!(read(&data).is_err());
        for bounds in [
            Value::Null,
            json!({"low":40,"high":40,"fade":0}),
            json!({"low":70,"high":30,"fade":1}),
            json!({"low":1,"high":101,"fade":1}),
            json!({"low":1,"high":100,"fade":101}),
            json!({"low":1,"high":100,"fade":2,"other":1}),
        ] {
            let mut bad = g.clone();
            bad["luminance"] = bounds;
            assert!(portable(&json!({"gradients":[bad]})).is_err());
        }
        let mut bad = g;
        bad["start"] = json!([0., 0.]);
        assert!(portable(&json!({"gradients":[bad]})).is_err());
    }

    #[test]
    fn range_intersection_follows_brush_and_invert_across_render_strips() {
        let mut g = brush();
        g["luminance"] = range()["luminance"].clone();
        let input = RgbImage::from_fn(9001, 101, |x, _| {
            Rgb([if x % 2 == 0 { 128 } else { 245 }; 3])
        });
        let inspect = |g: &Value| {
            let mut im = input.clone();
            apply(
                &mut im,
                &portable(&json!({"gradients":[g]})).unwrap(),
                Some(0),
            )
            .unwrap();
            im
        };
        let a = inspect(&g);
        assert_eq!(a[(4096, 50)][0], 255);
        assert_eq!(a[(4097, 50)][0], 0);
        assert_eq!(a[(4500, 50)][0], 0);
        g["invert"] = json!(true);
        let b = inspect(&g);
        assert_eq!(b[(4096, 50)][0], 0);
        assert_eq!(b[(4500, 50)][0], 255);
        assert_eq!(b[(4501, 50)][0], 0);
        // Refinement bakes brush geometry only, leaving the limit editable.
        let layers = portable(&json!({"gradients":[g]})).unwrap();
        let alpha = coverage(input.clone(), &layers[0]).unwrap();
        assert_eq!(alpha[(4097, 50)][0], 255);
        let mut standalone = range();
        standalone["strokes"] = g["strokes"].clone();
        let extended = inspect(&standalone);
        assert_eq!(extended[(4097, 50)][0], 255);
        assert_eq!(extended[(4500, 50)][0], 0);
    }

    fn brush() -> Value {
        json!({"shape":"brush","invert":false,"feather":60,"exposure":1.,"saturation":0,"strokes":[
            {"radius":100,"erase":false,"points":[[1000,5000],[9000,5000]]},
            {"radius":60,"erase":true,"points":[[5000,5000]]}
        ]})
    }

    fn mask(g: &Value, w: u32, h: u32) -> RgbImage {
        let layers = read(&json!({"gradients":[g]})).unwrap();
        let mut out = RgbImage::new(w, h);
        apply(&mut out, &layers, Some(0)).unwrap();
        out
    }

    #[test]
    fn brush_capsules_erase_repaint_and_keep_their_position_at_export_size() {
        let mut g = brush();
        let preview = mask(&g, 151, 101);
        let full = mask(&g, 453, 303);
        for (x, y, p) in preview.enumerate_pixels() {
            assert!(p[0].abs_diff(full[(3 * x + 1, 3 * y + 1)][0]) <= 1);
        }
        assert_eq!(preview[(25, 50)][0], 255);
        assert_eq!(preview[(75, 50)][0], 0);
        assert_eq!(preview[(25, 61)][0], 0);
        assert!((1..255).contains(&preview[(25, 58)][0]));
        g["strokes"][0]["points"] = json!([[9000, 5000], [5000, 5000], [1000, 5000]]);
        assert!(mask(&g, 151, 101) == preview);
        g["strokes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"radius":50,"erase":false,"points":[[5000,5000]]}));
        assert_eq!(mask(&g, 151, 101)[(75, 50)][0], 255);
        g["invert"] = json!(true);
        assert_eq!(mask(&g, 151, 101)[(75, 50)][0], 0);
    }

    #[test]
    fn brush_stays_continuous_across_render_strips() {
        let mut g = brush();
        g["strokes"] = json!([{"radius":100,"erase":false,"points":[[2000,5000],[8000,5000]]}]);
        let image = mask(&g, 11000, 21);
        assert!((2200..8800).all(|x| image[(x, 10)][0] == 255));
        assert_eq!(image[(10500, 10)][0], 0);
    }
    #[test]
    fn brush_clips_at_edges_and_diagonal_direction_does_not_change_the_result() {
        let mut g = brush();
        g["strokes"] = json!([{"radius":120,"erase":false,"points":[[0,10000],[10000,0]]}]);
        let first = mask(&g, 201, 101);
        assert_eq!(first[(0, 100)][0], 255);
        assert_eq!(first[(200, 0)][0], 255);
        assert_eq!(first[(100, 50)][0], 255);
        assert_eq!(first[(0, 0)][0], 0);
        g["strokes"][0]["points"] = json!([[10000, 0], [0, 10000]]);
        let second = mask(&g, 201, 101);
        assert!(first
            .pixels()
            .zip(second.pixels())
            .all(|(a, b)| a[0].abs_diff(b[0]) <= 1));
    }

    #[test]
    fn invalid_stroke_geometry_and_total_budgets_are_checked_before_rendering() {
        let g = brush();
        let s = &g["strokes"][0];
        for strokes in [
            json!([]),
            json!(vec![s; 97]),
            json!([{"radius":50,"erase":false,"points":[]}]),
            json!([{"radius":151,"erase":false,"points":[[1,1]]}]),
            json!([{"radius":40,"erase":true,"points":[[0,10001]]}]),
            json!([{"radius":40,"erase":false,"points":vec![[1,1];601]}]),
        ] {
            let mut invalid = g.clone();
            invalid["strokes"] = strokes;
            assert!(read(&json!({"gradients":[invalid,invalid]})).is_err())
        }
        let legacy = sample();
        let layers = read(&json!({"gradients":[legacy]})).unwrap();
        assert_eq!(json!(layers[0]), legacy);
    }

    fn sample() -> Value {
        json!({"shape":"linear","start":[0.25,0.5],"end":[0.75,0.5],"feather":100,"invert":false,"exposure":1.0,"saturation":0})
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
            ("tint", json!(-101)),
            ("warmth", json!(101)),
            ("opacity", json!(101)),
            ("name", json!("x".repeat(49))),
            ("name", json!("bad\nname")),
        ] {
            let mut g = sample();
            g[key] = value;
            assert!(read(&json!({"gradients":[g]})).is_err());
        }
        assert!(read(&json!({"gradients":vec![sample();9]})).is_err());
    }
    #[test]
    fn local_colour_preserves_legacy_records_and_unselected_pixels() {
        let mut g = read(&json!({"gradients":[sample()]})).unwrap().remove(0);
        assert_eq!(serde_json::to_value(&g).unwrap(), sample());
        let render = |g: &Gradient| {
            let mut image = RgbImage::from_pixel(101, 5, Rgb([112; 3]));
            apply(&mut image, std::slice::from_ref(g), None).unwrap();
            assert_eq!(image[(100, 0)].0, [112; 3]);
            image[(0, 0)].0
        };
        g.exposure = 0.;
        g.warmth = 75;
        g.name = "Window light".into();
        let warm = render(&g);
        assert!(warm[0] > warm[1] && warm[1] > warm[2]);
        g.opacity = 50;
        let half = render(&g);
        assert!(half[0] < warm[0] && half[0] > 112);
        g.opacity = 0;
        assert_eq!(render(&g), [112; 3]);
        g.opacity = 100;
        g.warmth = 0;
        g.tint = 85;
        let tint = render(&g);
        assert!(tint[0] == tint[2] && tint[0] > tint[1]);
        let saved = read(&json!({"gradients":[g]})).unwrap();
        assert_eq!(saved[0].name, "Window light");
        assert_eq!(render(&saved[0]), tint);
    }
    #[test]
    fn linear_light_and_overlaps_preserve_unaffected_pixels() {
        let mut g = read(&json!({"gradients":[sample()]})).unwrap().remove(0);
        let mut image = RgbImage::from_pixel(101, 25, Rgb([100, 120, 200]));
        apply(&mut image, std::slice::from_ref(&g), None).unwrap();
        assert_eq!(image[(0, 0)].0, [138, 165, 255]);
        assert_eq!(image[(100, 0)].0, [100, 120, 200]);
        assert!(image[(50, 0)][0] > 100 && image[(50, 0)][0] < 138);
        let original = RgbImage::from_fn(256, 1, |x, _| Rgb([x as u8; 3]));
        let mut im = original.clone();
        g.exposure = 0.;
        apply(&mut im, std::slice::from_ref(&g), None).unwrap();
        assert_eq!(original, im);
        let mut other = g.clone();
        g.exposure = 3.;
        other.exposure = -3.;
        g.invert = true;
        other.invert = true;
        apply(&mut im, &[g.clone(), other], None).unwrap();
        assert_eq!(im[(230, 0)], original[(230, 0)]);
        g.saturation = -100;
        g.exposure = 0.;
        apply(&mut image, std::slice::from_ref(&g), None).unwrap();
        let [r, b, c] = image[(100, 0)].0;
        assert!(r == b && b == c);
    }
    #[test]
    fn radial_masks_are_round_in_non_square_photos_and_invert() {
        let mut g = read(&json!({"gradients":[sample()]})).unwrap().remove(0);
        g.shape = Shape::Radial;
        g.start = Some([0.5, 0.5]);
        let mut im = RgbImage::new(101, 61);
        apply(&mut im, std::slice::from_ref(&g), Some(0)).unwrap();
        assert_eq!(im[(50, 30)].0, [255; 3]);
        assert_eq!(im[(50, 60)].0, [0; 3]);
        let mid = im[(63, 30)][0];
        assert_eq!(im[(50, 17)][0], mid);
        g.invert = true;
        apply(&mut im, std::slice::from_ref(&g), Some(0)).unwrap();
        assert_eq!(im[(63, 30)][0], 255 - mid);
        g.feather = 10;
        apply(&mut im, std::slice::from_ref(&g), Some(0)).unwrap();
        assert_eq!(im[(63, 30)][0], 0);
        assert!(apply(&mut im, std::slice::from_ref(&g), Some(1)).is_err());
    }
}
