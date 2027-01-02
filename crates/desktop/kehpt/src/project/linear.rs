//! Scene-referred adjustments for portable versions. Keep the default path
//! unchanged so a proof made before this pipeline still refers to the same edit.
mod coordination;
mod draft;
mod encoding;
mod negative;
use super::*;
use crate::preview_time::Stages;
use image::{Rgb32FImage, RgbImage};
use negative::Negative;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Linear {
    #[serde(default = "unity")]
    gains: [f32; 3],
    #[serde(default)]
    warmth: i16,
    #[serde(default)]
    tint: i16,
    #[serde(default)]
    rolloff: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    negative: Option<Negative>,
}
// Each pixel of a reduced Fit image is an average over a rectangle
// in the original. Retain the dimensions needed to recover that rectangle.
pub(super) struct Base {
    pub(super) pixels: Rgb32FImage,
    original: (u32, u32),
}

fn unity() -> [f32; 3] {
    [1.; 3]
}
impl Linear {
    pub(super) fn read(settings: &Value) -> Result<Option<Self>> {
        let Some(raw) = settings.get("linear") else {
            return Ok(None);
        };
        ensure!(raw.is_object(), "Expected linear adjustments");
        ensure!(
            raw.get("negative").is_none_or(Value::is_object),
            "Expected film negative settings"
        );
        let mut v: Self = serde_json::from_value(raw.clone())?;
        if let Some(negative) = &v.negative {
            negative.validate()?;
        }
        // Fingerprints describe the rendered result. A disabled conversion
        // keeps its controls in the sidecar and leaves old proofs unchanged.
        v.negative = v.negative.filter(|n| n.enabled);
        ensure!(
            v.gains.iter().all(|n| (0.25..=4.).contains(n))
                && (-100..=100).contains(&v.warmth)
                && (-100..=100).contains(&v.tint)
                && v.rolloff <= 100,
            "Invalid white balance or highlight roll-off"
        );
        Ok(Some(v))
    }

    fn gain(&self, stops: f32) -> [f32; 3] {
        // Relative channel trims in stops, normalised to preserve grey
        // luminance. These are not camera-specific Kelvin calibrations.
        let w = f32::from(self.warmth) / 100.;
        let t = f32::from(self.tint) / 100.;
        let trim = [w.exp2(), (-t).exp2(), (-w).exp2()];
        let scale = stops.exp2() / (trim[0] * 0.2126 + trim[1] * 0.7152 + trim[2] * 0.0722);
        std::array::from_fn(|i| self.gains[i] * trim[i] * scale)
    }

    pub(super) fn base_key(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.negative)?)
    }

    pub(super) fn load(&self, path: &Path, edge: Option<u32>) -> Result<Rgb32FImage> {
        Ok(self
            .load_timed(path, edge, &mut Stages::default(), || Ok(()))?
            .pixels)
    }

    pub(super) fn load_timed(
        &self,
        path: &Path,
        edge: Option<u32>,
        stages: &mut Stages,
        on_miss: impl FnOnce() -> Result<()>,
    ) -> Result<Base> {
        match edge {
            Some(edge) => preview(path, edge, self.negative.as_ref(), stages, on_miss),
            None => {
                let pixels = input_image(path, self.negative.as_ref())?;
                Ok(Base {
                    original: pixels.dimensions(),
                    pixels,
                })
            }
        }
    }

    pub(super) fn render(&self, source: &Rgb32FImage, stops: f32) -> RgbImage {
        use rayon::prelude::*;
        let adjust = self.transform(stops);
        let encoder = &*encoding::SRGB;
        let mut output = RgbImage::new(source.width(), source.height());
        output
            .as_mut()
            .par_chunks_mut(3 * 4096)
            .zip(source.as_raw().par_chunks(3 * 4096))
            .for_each(|(dest, src)| {
                for (out, pixel) in dest
                    .as_chunks_mut::<3>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<3>().0)
                {
                    *out = adjust(*pixel).map(|v| encoder.encode(v));
                }
            });
        output
    }

    fn transform(&self, stops: f32) -> impl Fn([f32; 3]) -> [f32; 3] + '_ {
        let gain = self.gain(stops);
        let knee = 1. - 0.008 * f32::from(self.rolloff);
        move |rgb| {
            let adjusted: [f32; 3] = std::array::from_fn(|i| rgb[i] * gain[i]);
            let peak = adjusted.into_iter().fold(0., f32::max);
            // Compress the brightest component asymptotically and apply
            // its scale to all channels to keep ratios through the shoulder.
            if self.rolloff > 0 && peak > knee {
                let room = 1. - knee;
                let ratio = (knee + room * (peak - knee) / (room + peak - knee)) / peak;
                adjusted.map(|v| v * ratio)
            } else {
                adjusted
            }
        }
    }

    pub(super) fn full_precision(&self, path: &Path, stops: f32) -> Result<Rgb32FImage> {
        use rayon::prelude::*;
        let mut image = input_image(path, self.negative.as_ref())?;
        let adjust = self.transform(stops);
        image.as_mut().par_chunks_mut(3 * 4096).for_each(|chunk| {
            for pixel in chunk.as_chunks_mut::<3>().0 {
                *pixel = adjust(*pixel);
            }
        });
        Ok(image)
    }
}
pub(super) fn read(path: &Path) -> Result<Rgb32FImage> {
    let rgb = photo::linear(path, 240_000_000)?;
    ensure!(valid(&rgb), "Invalid linear image");
    Ok(rgb)
}
fn valid(image: &Rgb32FImage) -> bool {
    image.as_raw().iter().all(|v| (0.0..=65535.).contains(v))
}

// Invert at source resolution. Averaging a negative first would change
// bright detail and make the fit preview disagree with the exported image.
fn input_image(path: &Path, negative: Option<&Negative>) -> Result<Rgb32FImage> {
    let mut image = read(path)?;
    if let Some(n) = negative {
        n.convert(&mut image);
    }
    Ok(image)
}

pub(super) enum Sample {
    Grey,
    FilmBase,
}

pub(super) fn sample(dir: &Path, row: &Value, x: f32, y: f32, sample: Sample) -> Result<Value> {
    ensure!(
        [x, y].iter().all(|v| (0.0..=1.).contains(v)),
        "Choose a point on the photo"
    );
    let path = original(dir, row)?;
    let before = stamp(&path)?;
    ensure!(
        row["legacy"] != true && row["stamp"] == json!(before),
        "Reopen the photo before sampling"
    );
    transfer::progress("Sampling original", 0, 1, 0);
    let result = match sample {
        Sample::FilmBase => json!({"base":negative::sample(&read(&path)?, x, y)?}),
        Sample::Grey => {
            let linear = Linear::read(&row["settings"])?;
            let rgb = input_image(&path, linear.as_ref().and_then(|l| l.negative.as_ref()))?;
            json!({"gains":crate::studio::neutral(&rgb, x * 100., y * 100.)?})
        }
    };
    ensure!(
        (row["source"].is_null() || row["source"] == digest(&path)?) && before == stamp(&path)?,
        "Original changed. Reopen the project."
    );
    Ok(result)
}

// A small, direct-mapped local cache avoids repeating a full demosaic on
// every slider movement. A collision or corrupt entry is simply a miss.
// Never use it to sample neutrals, generate models or deliver photographs.
type Slot = (PathBuf, [u8; 32]);
fn slot(path: &Path, edge: u32, negative: Option<&Negative>) -> Result<Slot> {
    let dir = home()?.join("linear-previews");
    ensure!(!dir.is_symlink(), "Unsafe preview cache");
    fs::create_dir_all(&dir)?;
    let key: [u8; 32] = Sha256::digest(serde_json::to_vec(&(
        // Only Fit needs the full source dimensions. Keep existing grid
        // entries readable and use the same bounded slots for upgraded Fit.
        if edge == 1600 {
            "linear-fit-v4"
        } else {
            "linear-v3"
        },
        preview_identity(path)?,
        negative,
        utf(path)?,
        stamp(path)?,
        edge,
    ))?)
    .into();
    let name = if edge <= 400 {
        format!("grid-{}", key[0] % 16)
    } else {
        format!("view-{}", key[0] % 8)
    };
    Ok((within(&dir, &dir.join(name))?, key))
}
fn cached(path: &Path, key: &[u8; 32], edge: u32) -> Option<Base> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0; 72];
    file.read_exact(&mut header).ok()?;
    let original = (
        u32::from_le_bytes(header[32..36].try_into().ok()?),
        u32::from_le_bytes(header[36..40].try_into().ok()?),
    );
    if header[..32] != key[..]
        || original.0.min(original.1) == 0
        || u64::from(original.0) * u64::from(original.1) > 240_000_000
        || (edge != 1600 && original.0.max(original.1) > edge)
    {
        return None;
    }
    let (w, h) = dimensions(original, edge);
    if file.metadata().ok()?.len() != 72 + 12 * u64::from(w) * u64::from(h) {
        return None;
    }
    let mut image = Rgb32FImage::new(w, h);
    let pixels: &mut [u8] = bytemuck::cast_slice_mut(image.as_mut());
    file.read_exact(pixels).ok()?;
    let digest = Sha256::new()
        .chain_update(&header[..40])
        .chain_update(pixels)
        .finalize();
    (digest[..] == header[40..] && valid(&image)).then_some(Base {
        pixels: image,
        original,
    })
}
fn dimensions((w, h): (u32, u32), edge: u32) -> (u32, u32) {
    if w.max(h) <= edge {
        return (w, h);
    }
    let scale = f64::from(edge) / f64::from(w.max(h));
    let dim = |v| (f64::from(v) * scale).round().max(1.) as u32;
    (dim(w), dim(h))
}

fn boundary(i: u32, size: u32, out: u32) -> u32 {
    ((u64::from(i) * u64::from(size) + u64::from(out) / 2) / u64::from(out)) as u32
}

// Average linear samples without clipping floating TIFF headroom.
fn reduced(source: &Rgb32FImage, edge: u32) -> Option<Rgb32FImage> {
    let (w, h) = source.dimensions();
    if w.max(h) <= edge {
        return None;
    }
    let (dw, dh) = dimensions((w, h), edge);
    Some(Rgb32FImage::from_fn(dw, dh, |x, y| {
        let left = boundary(x, w, dw);
        let right = boundary(x + 1, w, dw);
        let top = boundary(y, h, dh);
        let bottom = boundary(y + 1, h, dh);
        let mut sum = [0.0_f64; 3];
        for row in top..bottom {
            for col in left..right {
                let pixel = source[(col, row)];
                for i in 0..3 {
                    sum[i] += f64::from(pixel[i]);
                }
            }
        }
        let n = f64::from((right - left) * (bottom - top));
        image::Rgb(sum.map(|v| (v / n) as f32))
    }))
}

fn store((dest, key): &Slot, edge: u32, original: (u32, u32), image: &Rgb32FImage) {
    let mut bytes = key.to_vec();
    let (w, h) = if edge == 1600 {
        original
    } else {
        image.dimensions()
    };
    bytes.extend(w.to_le_bytes());
    bytes.extend(h.to_le_bytes());
    let pixels: &[u8] = bytemuck::cast_slice(image.as_raw());
    let digest = Sha256::new()
        .chain_update(&bytes)
        .chain_update(pixels)
        .finalize();
    bytes.extend(digest);
    bytes.extend_from_slice(pixels);
    let _ = atomic(dest, &bytes, true);
}

fn join_decode(
    path: &Path,
    edge: u32,
    negative: Option<&Negative>,
    cache: &Slot,
) -> Option<(coordination::Lease, u32, Slot)> {
    let other = match edge {
        300 => 1600,
        1600 => 300,
        _ => return None,
    };
    if !photo::raw_photo(path) && !matches!(photo::ext(path).as_str(), "tif" | "tiff") {
        return None;
    }
    let peer = slot(path, other, negative).ok()?;
    let key = if edge == 1600 { &cache.1 } else { &peer.1 };
    let lease = coordination::acquire(
        home().ok()?.join("preview-jobs"),
        key,
        edge,
        kehpt_render::PREVIEW_REQUEST_TIMEOUT,
    )
    .ok()?;
    Some((lease, other, peer))
}

fn preview(
    path: &Path,
    edge: u32,
    negative: Option<&Negative>,
    stages: &mut Stages,
    on_miss: impl FnOnce() -> Result<()>,
) -> Result<Base> {
    let cache = (edge <= 1600)
        .then(|| slot(path, edge, negative).ok())
        .flatten();
    let mut hit = cache
        .as_ref()
        .and_then(|(dest, key)| cached(dest, key, edge));
    let mut job = None;
    if hit.is_none() {
        // Show the camera JPEG before waiting for a filmstrip decode.
        if negative.is_none() {
            on_miss()?;
        }
        if let Some(slot_info @ (dest, key)) = &cache {
            // Coordination is optional, including on filesystems without locks.
            job = join_decode(path, edge, negative, slot_info);
            if job.is_some() {
                if let Ok(current) = slot(path, edge, negative) {
                    ensure!(&current == slot_info, "Original changed during preview");
                    hit = cached(dest, key, edge);
                } else {
                    job = None;
                }
            }
        }
    }
    stages.lookup_us += stages.lap();
    if let Some(rgb) = hit {
        stages.disk_hit = true;
        return Ok(rgb);
    }
    let source = input_image(path, negative)?;
    stages.decoded = true;
    stages.decode_us = stages.lap();
    let original = source.dimensions();
    let primary = reduced(&source, edge);
    stages.resize_us = stages.lap();
    if let Some((lease, other, peer)) = &job {
        // Each grid needs its own exact averages from the unadjusted source.
        // A thumbnail alone must never pay for a speculative Fit reduction.
        if lease.requested(*other) && slot(path, *other, negative).ok().as_ref() == Some(peer) {
            let second = reduced(&source, *other);
            stages.resize_us += stages.lap();
            store(peer, *other, original, second.as_ref().unwrap_or(&source));
            stages.store_us += stages.lap();
        }
    }
    let image = primary.unwrap_or(source);
    if let Some(entry) = &cache {
        store(entry, edge, original, &image);
        stages.store_us += stages.lap();
    }
    drop(job);
    Ok(Base {
        pixels: image,
        original,
    })
}
