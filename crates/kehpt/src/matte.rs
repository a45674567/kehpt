//! Optional local subject selection. Only the worker loads ONNX Runtime.
//! Saved masks contain a bounded opacity grid, so all renders work offline.
use crate::{
    models,
    retouch::gradient::{self, Gradient},
};
use anyhow::{ensure, Context, Result};
use image::{
    imageops::{resize, FilterType::Triangle},
    GrayImage, Luma, RgbImage,
};
use ort::{session::Session, value::Tensor};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    process::Command,
};

const SIDE: u32 = 512;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matte {
    width: u32,
    height: u32,
    zlib: String,
}

fn check_size(w: u32, h: u32) -> Result<usize> {
    ensure!(
        w > 0 && h > 0 && w.max(h) == SIDE && w.is_multiple_of(32) && h.is_multiple_of(32),
        "Invalid subject mask dimensions"
    );
    Ok((w * h) as usize)
}

impl Matte {
    fn pack(width: u32, height: u32, alpha: &[u8]) -> Result<Self> {
        ensure!(alpha.len() == check_size(width, height)?, "Incomplete mask");
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(alpha)?;
        Ok(Self {
            width,
            height,
            zlib: base64::encode(encoder.finish()?),
        })
    }
    pub fn decode(&self) -> Result<GrayImage> {
        let size = check_size(self.width, self.height)?;
        ensure!(
            self.zlib.len() <= (size + 4096) * 4 / 3,
            "Subject mask too large"
        );
        let bytes = base64::decode(&self.zlib)?;
        let mut pixels = vec![0; size + 1];
        let mut decoder = flate2::Decompress::new(true);
        let status = decoder.decompress(&bytes, &mut pixels, flate2::FlushDecompress::Finish)?;
        ensure!(
            status == flate2::Status::StreamEnd
                && decoder.total_in() == bytes.len() as u64
                && decoder.total_out() == size as u64,
            "Damaged subject mask"
        );
        pixels.truncate(size);
        GrayImage::from_raw(self.width, self.height, pixels).context("Incomplete subject mask")
    }
}

// Mark only confident, uniform neighbourhoods as known. The matting
// model can change the uncertain band but cannot overwrite known regions.
fn trimap(alpha: &GrayImage) -> GrayImage {
    // Try the original six-pixel band first. A narrow subject may have no
    // known interior at that width. Retain a minimum 5x5 region of evidence.
    let (w, h) = alpha.dimensions();
    let mut hint = GrayImage::new(w, h);
    for radius in [6, 3, 2] {
        // Separable min/max classification, identical to the square filter.
        let row = GrayImage::from_fn(w, h, |x, y| {
            classify((x.saturating_sub(radius)..(x + radius + 1).min(w)).map(|i| alpha[(i, y)][0]))
        });
        for (x, y, p) in hint.enumerate_pixels_mut() {
            *p = classify(
                (y.saturating_sub(radius)..(y + radius + 1).min(h)).map(|j| row[(x, j)][0]),
            );
        }
        if hint.as_raw().contains(&0) && hint.as_raw().contains(&255) {
            break;
        }
    }
    hint
}

fn classify(values: impl Iterator<Item = u8>) -> Luma<u8> {
    let (lo, hi) = values.fold((255u8, 0u8), |(lo, hi), v| (lo.min(v), hi.max(v)));
    Luma([if lo >= 240 {
        255
    } else if hi <= 15 {
        0
    } else {
        128
    }])
}

pub fn generate(photo: &RgbImage, selected: Option<&Gradient>, fine_edges: bool) -> Result<Matte> {
    let (w, h) = photo.dimensions();
    ensure!(w > 0 && h > 0, "Empty photo");
    let fit = |s: u32| 32 * ((s as f32 / w.max(h) as f32 * 16.).round() as u32).max(1);
    let (w, h) = (fit(w), fit(h));
    check_size(w, h)?;
    let rgb = resize(photo, w, h, Triangle);
    let mask = if let Some(layer) = selected {
        gradient::coverage(rgb.clone(), layer)?
    } else {
        // The BiRefNet process exits before ViTMatte allocates its weights.
        run_worker(&rgb, None)?
    };
    let output = if selected.is_some() || fine_edges {
        let hint = trimap(&mask);
        ensure!(
            hint.as_raw().contains(&0) && hint.as_raw().contains(&255),
            "Mark larger areas inside and outside the subject before refining."
        );
        run_worker(&rgb, Some(hint))?
    } else {
        mask
    };
    Matte::pack(w, h, output.as_raw())
}

fn run_worker(rgb: &RgbImage, hint: Option<GrayImage>) -> Result<GrayImage> {
    let (w, h) = rgb.dimensions();
    let size = check_size(w, h)?;
    let mut input = Vec::with_capacity(8 + size * 4);
    input.extend(w.to_le_bytes());
    input.extend(h.to_le_bytes());
    input.extend(rgb.as_raw());
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("mask-worker");
    let name = if let Some(hint) = hint {
        input.extend(hint.into_raw());
        cmd.arg("--refine");
        "ViTMatte"
    } else {
        "BiRefNet"
    };
    let error = format!("{name} failed. Check the ONNX Runtime library and available memory. Your edits are unchanged.");
    let alpha = crate::bounded::exchange(&mut cmd, Some(input), size as u64, name, &error)?;
    ensure!(
        alpha.iter().any(|a| *a >= 128) && alpha.iter().any(|a| *a < 128),
        "No distinct subject found. Try a guided subject mask."
    );
    GrayImage::from_raw(w, h, alpha).context("Incomplete subject mask")
}

pub fn preflight(refine: bool) -> Result<()> {
    models::file(
        if refine {
            models::MATTING
        } else {
            models::SUBJECT
        },
        false,
    )?;
    models::runtime().context("Choose a trusted ONNX Runtime library before starting Review, or configure ORT_DYLIB_PATH.")?;
    Ok(())
}

pub fn worker(refine: bool) -> Result<()> {
    let mut source = std::io::stdin().lock();
    let mut word = [0; 4];
    source.read_exact(&mut word)?;
    let w = u32::from_le_bytes(word);
    source.read_exact(&mut word)?;
    let h = u32::from_le_bytes(word);
    let size = check_size(w, h)?;
    let mut rgb = RgbImage::new(w, h);
    source.read_exact(rgb.as_mut())?;
    let hint = if refine {
        let mut t = GrayImage::new(w, h);
        source.read_exact(t.as_mut())?;
        Some(t)
    } else {
        None
    };
    let path = models::file(
        if refine {
            models::MATTING
        } else {
            models::SUBJECT
        },
        false,
    )?;
    ort::init_from(models::runtime()?)?.commit();
    let err = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow::anyhow!("{e}");
    let mut model = Session::builder()?
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
        .map_err(err)?
        .with_memory_pattern(false)
        .map_err(err)?
        .with_intra_threads(2)
        .map_err(err)?
        .commit_from_file(path)?;
    let alpha = if let Some(t) = hint {
        let mut result = infer(&mut model, &rgb, Some(&t))?;
        for (pixel, &known) in result.as_mut().iter_mut().zip(t.as_raw()) {
            if known != 128 {
                *pixel = known;
            }
        }
        result
    } else {
        let square = resize(&rgb, SIDE, SIDE, Triangle);
        resize(&infer(&mut model, &square, None)?, w, h, Triangle)
    };
    ensure!(alpha.as_raw().len() == size, "Bad mask dimensions");
    std::io::stdout().lock().write_all(alpha.as_raw())?;
    Ok(())
}

fn infer(model: &mut Session, rgb: &RgbImage, hint: Option<&GrayImage>) -> Result<GrayImage> {
    let (w, h) = rgb.dimensions();
    let (mean, std) = if hint.is_some() {
        ([0.5; 3], [0.5; 3])
    } else {
        ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225])
    };
    let mut data = Vec::<f32>::with_capacity(4 * (w * h) as usize);
    for c in 0..3 {
        data.extend(
            rgb.pixels()
                .map(|v| (f32::from(v[c]) / 255. - mean[c]) / std[c]),
        );
    }
    if let Some(t) = hint {
        data.extend(t.as_raw().iter().map(|v| *v as f32 / 255.));
    }
    let input = Tensor::from_array((
        [
            1,
            if hint.is_some() { 4 } else { 3 },
            h as usize,
            w as usize,
        ],
        data,
    ))?;
    let out = model.run(ort::inputs![input])?;
    ensure!(out.len() == 1, "Unexpected mask outputs");
    let (shape, raw) = out[0].try_extract_tensor::<f32>()?;
    ensure!(
        shape[..] == [1, 1, h as i64, w as i64] && raw.iter().all(|x| x.is_finite()),
        "Invalid mask output"
    );
    let alpha = raw
        .iter()
        .map(|v| {
            let value = if hint.is_some() {
                *v
            } else {
                1. / (1. + (-v).exp())
            };
            (value * 255.).round() as u8
        })
        .collect();
    GrayImage::from_raw(w, h, alpha).context("Incomplete subject mask")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bounded_matte_rejects_corruption_trailing_data_and_decompression_overflow() {
        let raw = vec![170; 512 * 64];
        let packed = Matte::pack(512, 64, &raw).unwrap();
        assert_eq!(packed.decode().unwrap().as_raw(), &raw);
        for (w, h) in [(0, 512), (512, 1), (512, 513), (u32::MAX, 1), (32, 64)] {
            assert!(check_size(w, h).is_err());
        }
        let mut invalid = packed.clone();
        invalid.height = 32;
        assert!(invalid.decode().is_err());
        invalid.height = 96;
        assert!(invalid.decode().is_err());
        let mut bytes = base64::decode(&packed.zlib).unwrap();
        bytes.push(0);
        let mut invalid = packed.clone();
        invalid.zlib = base64::encode(&bytes);
        assert!(invalid.decode().is_err());
        invalid.zlib = base64::encode(&bytes[..bytes.len() - 4]);
        assert!(invalid.decode().is_err());
        invalid.zlib = "A".repeat(128 * 1024);
        assert!(invalid.decode().is_err());
    }

    #[test]
    fn trimap_uses_confident_interiors_and_marks_translucency_unknown() {
        let mut mask = GrayImage::from_fn(64, 32, |x, _| Luma([if x < 32 { 255 } else { 0 }]));
        mask[(10, 10)] = Luma([192]);
        let hint = trimap(&mask);
        for (x, y, v) in [
            (0, 0, 255),
            (22, 20, 255),
            (25, 10, 255),
            (26, 10, 128),
            (37, 10, 128),
            (38, 10, 0),
            (63, 31, 0),
            (4, 4, 128),
            (16, 16, 128),
        ] {
            assert_eq!(hint[(x, y)][0], v);
        }
    }

    #[test]
    fn narrow_subjects_keep_known_cores_without_promoting_translucent_pixels() {
        for width in [5, 8, 12] {
            let mask = GrayImage::from_fn(64, 32, |x, _| {
                Luma([if (20..20 + width).contains(&x) {
                    255
                } else {
                    0
                }])
            });
            let hint = trimap(&mask);
            assert_eq!(hint[(20 + width / 2, 10)][0], 255);
            assert_eq!(hint[(20, 10)][0], 128);
            assert_eq!(hint[(8, 10)][0], 0);
        }
        let soft = GrayImage::from_pixel(32, 32, Luma([190]));
        assert!(trimap(&soft).as_raw().iter().all(|&p| p == 128));
    }

    #[test]
    fn opt_in_colour_edges_preserve_linear_transparency_and_brush_priority() {
        let rgb = RgbImage::from_fn(2048, 128, |x, _| {
            image::Rgb(
                [match x {
                    0..=1023 | 1033 => 45,
                    1025 => 164,
                    _ => 220,
                }; 3],
            )
        });
        let mask = |plane: GrayImage, refine: bool, paint: bool| {
            let matte = Matte::pack(512, 32, plane.as_raw()).unwrap();
            let mut v = json!({"gradients":[{"shape":"matte","matte":matte,"refine":refine,
                "invert":false,"feather":60,"exposure":1,"saturation":0}]});
            if paint {
                v["gradients"][0]["strokes"] =
                    json!([{"points":[[5000,5000]],"radius":100,"erase":true}]);
            }
            let layers = gradient::read(&v).unwrap();
            gradient::coverage(rgb.clone(), &layers[0]).unwrap()
        };
        let plane = GrayImage::from_fn(512, 32, |x, _| {
            Luma([match x {
                0..256 => 255,
                256 => 32,
                258 => 64,
                _ => 0,
            }])
        });
        let old = mask(plane.clone(), false, false);
        let new = mask(plane.clone(), true, false);
        assert!(old[(1033, 64)][0] < 100 && new[(1033, 64)][0] > 245);
        assert!(new[(1025, 64)][0].abs_diff(128) < 10);
        for x in [0, 990, 1050, 2047] {
            assert_eq!(old[(x, 64)], new[(x, 64)]);
        }
        assert_eq!(mask(plane, true, true)[(1024, 64)][0], 0);
        let glass = GrayImage::from_pixel(512, 32, Luma([128]));
        assert_eq!(mask(glass.clone(), true, false), mask(glass, false, false));
    }

    #[test]
    fn saved_alpha_scales_and_refines_with_brush_before_inversion() {
        let plane = GrayImage::from_fn(512, 256, |x, _| Luma([if x < 256 { 255 } else { 0 }]));
        let matte = Matte::pack(512, 256, plane.as_raw()).unwrap();
        let mut record = json!({"gradients":[{"shape":"matte","matte":matte,
            "invert":true,"feather":60,"exposure":1,"saturation":5,
            "strokes":[{"points":[[2500,5000]],"radius":100,"erase":true}]}]});
        let masks = gradient::read(&record).unwrap();
        for width in [129, 8193] {
            let mut image = RgbImage::new(width, 96);
            let base = gradient::coverage(image.clone(), &masks[0]).unwrap();
            assert_eq!(base[(0, 12)][0], 255);
            assert_eq!(base[(width / 4, 48)][0], 0);
            assert_eq!(base[(width - 1, 12)][0], 0);
            assert!(base[(width / 2, 10)][0].abs_diff(128) <= 1);
            gradient::apply(&mut image, &masks, Some(0)).unwrap();
            assert_eq!(image[(0, 12)][0], 0);
            assert_eq!(image[(width / 4, 48)][0], 255);
            assert_eq!(image[(width - 1, 12)][0], 255);
        }
        record["gradients"][0]["shape"] = json!("brush");
        assert!(gradient::read(&record).is_err());
        record["gradients"][0]["shape"] = json!("matte");
        record["gradients"][0]["matte"] = json!(null);
        assert!(gradient::read(&record).is_err());
    }
}
