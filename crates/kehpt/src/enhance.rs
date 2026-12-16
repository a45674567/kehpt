//! Single-image restoration in the local engine process. Only one model tile
//! is live at once. The full-size buffers are the caller's image and the result.
//! Custom ONNX graphs are trusted code and must use RGB sRGB, float32 NCHW.
use crate::models;
use anyhow::{bail, ensure, Context, Result};
use image::{imageops, Rgb32FImage};
use ort::{
    session::Session,
    value::{TensorElementType, TensorRef},
};
use std::path::Path;

const MAX_OUTPUT_PIXELS: u64 = 192_000_000;
const DYNAMIC_SIDE: usize = 192;

#[derive(Clone, Copy)]
enum Task {
    Denoise,
    Upscale,
    Enhance,
}

impl Task {
    fn output_scale(self) -> usize {
        match self {
            Self::Upscale => 2,
            _ => 1,
        }
    }

    fn dimensions(self, width: u32, height: u32) -> Result<(u32, u32)> {
        let scale = self.output_scale() as u32;
        ensure!(
            width != 0
                && height != 0
                && u64::from(width) * u64::from(height)
                    <= MAX_OUTPUT_PIXELS / u64::from(scale * scale),
            "Choose a non-empty image up to {} MP for this operation",
            MAX_OUTPUT_PIXELS / u64::from(scale * scale) / 1_000_000
        );
        Ok((width * scale, height * scale))
    }

    fn model_scale(self, side: usize, shape: &[i64]) -> Result<usize> {
        let scales: &[usize] = match self {
            Self::Denoise => &[1],
            Self::Upscale => &[2, 4],
            Self::Enhance => &[1, 2, 4],
        };
        for &scale in scales {
            let n = (side * scale) as i64;
            if shape == [1, 3, n, n] {
                return Ok(scale);
            }
        }
        bail!("Expected RGB output at one of these scale factors {scales:?}, received {shape:?}")
    }

    fn progress(self, done: usize, total: usize) {
        let stage = match self {
            Self::Denoise => "Denoising tiles",
            Self::Upscale => "Upscaling tiles",
            Self::Enhance => "Enhancing tiles",
        };
        crate::transfer::progress(stage, done, total, 0);
    }
}

// Keep the transfer functions in floating point to avoid rounding 16-bit sources
// to 8-bit at the model boundary. The supported models are trained on SDR photos.
fn encode(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}

fn decode(x: f32) -> f32 {
    // Real-ESRGAN can overshoot near edges. Clamp before the inverse transfer.
    let x = x.clamp(0., 1.);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn reflect(index: i64, length: u32) -> u32 {
    if length == 1 {
        return 0;
    }
    let period = 2 * i64::from(length - 1);
    let at = index.rem_euclid(period);
    at.min(period - at) as u32
}

struct Tiles {
    side: usize,
    halo: usize,
    stride: usize,
}

impl Tiles {
    fn new(shape: &[i64]) -> Result<Self> {
        let side = match shape {
            [1 | -1, 3, -1, -1] => DYNAMIC_SIDE,
            [1 | -1, 3, h, w] if h == w && (64..=512).contains(h) => *h as usize,
            _ => bail!("Expected dynamic or 64–512 square [1, 3, H, W] tiles, got {shape:?}"),
        };
        // Discard a border on each side, then blend one more border's width
        // with the next tile. SwinIR's 128-pixel tiles advance 80 pixels,
        // preserving alignment with its eight-pixel attention windows.
        let halo = side / 8;
        Ok(Self {
            side,
            halo,
            stride: side - 3 * halo,
        })
    }

    fn span(&self) -> usize {
        self.side - 2 * self.halo
    }

    fn count(&self, length: u32) -> usize {
        1 + (length as usize)
            .saturating_sub(self.span())
            .div_ceil(self.stride)
    }

    // Only tiles contributing to this crop. Keep the full-frame lattice,
    // including the preceding tile when a crop begins in the overlap.
    fn indices(&self, start: u32, len: u32, full: u32) -> std::ops::Range<usize> {
        let first = (start as usize + 1)
            .saturating_sub(self.span())
            .div_ceil(self.stride);
        first
            ..self
                .count(full)
                .min(((start + len) as usize).div_ceil(self.stride))
    }

    fn pack(&self, image: &Rgb32FImage, x: usize, y: usize, data: &mut [f32]) {
        let plane = self.side * self.side;
        for j in 0..self.side {
            let row = reflect((y + j) as i64 - self.halo as i64, image.height());
            for i in 0..self.side {
                let col = reflect((x + i) as i64 - self.halo as i64, image.width());
                let pixel = image[(col, row)];
                for c in 0..3 {
                    data[c * plane + j * self.side + i] = encode(pixel[c]);
                }
            }
        }
    }

    // Complementary smoothstep ramps add to one, including at four-tile
    // intersections. The outer edges of the frame always have full coverage.
    fn weight(&self, local: usize, start: usize, length: usize, scale: usize) -> f32 {
        let fade = |offset: usize| {
            let t = (offset as f32 + 0.5) / (self.halo * scale) as f32;
            t * t * (3. - 2. * t)
        };
        if start > 0 && local < self.halo * scale {
            fade(local)
        } else if start + self.span() * scale < length && local >= self.stride * scale {
            1. - fade(local - self.stride * scale)
        } else {
            1.
        }
    }

    fn blend(
        &self,
        result: &mut Rgb32FImage,
        origin: (usize, usize),
        window: Window,
        native: usize,
        data: &[f32],
    ) -> Result<()> {
        let side = self.side * native;
        let plane = side * side;
        ensure!(
            data.len() == 3 * plane && data.iter().all(|v| (-2.0..=3.0).contains(v)),
            "Invalid restoration output. Choose an RGB model with finite samples near 0–1."
        );
        let Window {
            width,
            height,
            left,
            top,
            scale,
        } = window;
        let right = left + result.width() as usize;
        let bottom = top + result.height() as usize;
        let (x, y) = (origin.0 * scale, origin.1 * scale);
        let span = self.span() * scale;
        // Reduce 4× output directly in the tile, in linear light. Never allocate
        // a 4× intermediate frame or a full-frame blend-weight buffer.
        let step = native / scale;
        let border = self.halo * native;
        for j in top.saturating_sub(y)..span.min(bottom - y) {
            let wy = self.weight(j, y, height, scale);
            for i in left.saturating_sub(x)..span.min(right - x) {
                let weight = self.weight(i, x, width, scale) * wy / (step * step) as f32;
                let target = &mut result[((x + i - left) as u32, (y + j - top) as u32)];
                let offset = (border + j * step) * side + border + i * step;
                for c in 0..3 {
                    let mut sum = 0.;
                    for row in 0..step {
                        let a = c * plane + offset + row * side;
                        for &v in &data[a..a + step] {
                            sum += decode(v);
                        }
                    }
                    target[c] += weight * sum;
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Window {
    width: usize,
    height: usize,
    left: usize,
    top: usize,
    scale: usize,
}
impl Window {
    fn new(full: (u32, u32), left: u32, top: u32, scale: usize) -> Self {
        Self {
            width: full.0 as usize * scale,
            height: full.1 as usize * scale,
            left: left as usize * scale,
            top: top as usize * scale,
            scale,
        }
    }
}

fn session(path: &Path) -> Result<Session> {
    let meta = path
        .metadata()
        .context("Cannot read the restoration model")?;
    ensure!(
        meta.is_file() && (1..=256_000_000).contains(&meta.len()),
        "Choose a trusted ONNX model file up to 256 MB"
    );
    ort::init_from(models::runtime()?)?.commit();
    let err = |e: ort::Error<ort::session::builder::SessionBuilder>| anyhow::anyhow!("{e}");
    let model = Session::builder()?
        .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
        .map_err(err)?
        .with_memory_pattern(false)
        .map_err(err)?
        .with_intra_threads(2)
        .map_err(err)?
        .commit_from_file(path)
        .context("Could not load the ONNX restoration model")?;
    ensure!(
        model.inputs().len() == 1
            && model.outputs().len() == 1
            && model.inputs()[0].dtype().tensor_type() == Some(TensorElementType::Float32)
            && model.outputs()[0].dtype().tensor_type() == Some(TensorElementType::Float32),
        "Choose an ONNX model with one float32 RGB input and one float32 RGB output"
    );
    Ok(model)
}

/// Blend the restored and original photographs in linear light. At zero
/// strength no model or runtime is needed, even for 2× enlargement.
pub fn run_with_strength(
    image: &Rgb32FImage,
    mode: &str,
    model: Option<&Path>,
    strength: f32,
) -> Result<Rgb32FImage> {
    restore(image, mode, model, strength, None)
}

pub fn restore(
    image: &Rgb32FImage,
    mode: &str,
    model: Option<&Path>,
    strength: f32,
    region: Option<[u32; 4]>,
) -> Result<Rgb32FImage> {
    ensure!(
        (0.0..=1.0).contains(&strength),
        "Choose an AI strength between 0 and 1"
    );
    let task = match mode {
        "denoise" => Task::Denoise,
        "upscale" => Task::Upscale,
        "enhance" => Task::Enhance,
        _ => bail!("Choose denoise, upscale or enhance"),
    };
    task.dimensions(image.width(), image.height())?;
    let rect = region.unwrap_or([0, 0, image.width(), image.height()]);
    let [x, y, w, h] = rect;
    ensure!(
        w <= image.width()
            && h <= image.height()
            && x <= image.width() - w
            && y <= image.height() - h,
        "Invalid restoration crop"
    );
    let (width, height) = task.dimensions(w, h)?;
    ensure!(
        image
            .as_raw()
            .iter()
            .all(|x| (-0.0001..=1.0001).contains(x)),
        "Restoration requires SDR image data. Develop HDR highlights before enhancement."
    );
    crate::studio::check_cancel()?;
    let mut result = if strength == 0.0 {
        output(width, height)?
    } else {
        infer(image, task, model, rect)?
    };
    if strength < 1.0 {
        let crop = region.map(|_| imageops::crop_imm(image, x, y, w, h).to_image());
        mix_original(crop.as_ref().unwrap_or(image), &mut result, strength)?;
    }
    Ok(result)
}

fn output(width: u32, height: u32) -> Result<Rgb32FImage> {
    let samples = width as usize * height as usize * 3;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(samples)
        .context("Not enough memory for enhanced image")?;
    pixels.resize(samples, 0.);
    Rgb32FImage::from_raw(width, height, pixels).context("Bad output size")
}

fn mix_original(image: &Rgb32FImage, result: &mut Rgb32FImage, strength: f32) -> Result<()> {
    let mix = |dst: &mut [f32], src: &[f32]| {
        for (d, s) in dst.iter_mut().zip(src) {
            *d = *d * strength + s * (1.0 - strength);
        }
    };
    crate::transfer::progress("Blending original", 0, 0, 0);
    let (width, height) = image.dimensions();
    if result.dimensions() == (width, height) {
        const CHUNK: usize = 3 * 256 * 256;
        for (dst, src) in result.chunks_mut(CHUNK).zip(image.chunks(CHUNK)) {
            crate::studio::check_cancel()?;
            mix(dst, src);
        }
        return Ok(());
    }

    // Enlarge a bounded source region at a time, keeping three extra pixels
    // for Lanczos3's support. Integer 2× scaling aligns the sample centres
    // exactly with a whole-frame resize, including at partial edge tiles.
    debug_assert_eq!(result.dimensions(), (2 * width, 2 * height));
    const TILE: u32 = 192;
    const HALO: u32 = 3;
    let stride = 6 * width as usize;
    for y in (0..height).step_by(TILE as usize) {
        for x in (0..width).step_by(TILE as usize) {
            crate::studio::check_cancel()?;
            let (w, h) = (TILE.min(width - x), TILE.min(height - y));
            let (left, top) = (x.saturating_sub(HALO), y.saturating_sub(HALO));
            let cols = width.min(x + w + HALO) - left;
            let rows = height.min(y + h + HALO) - top;
            let crop = imageops::crop_imm(image, left, top, cols, rows);
            let tile = imageops::resize(&*crop, 2 * cols, 2 * rows, imageops::Lanczos3);
            let count = 6 * w as usize;
            for row in 0..2 * h {
                let dst = (2 * y + row) as usize * stride + 6 * x as usize;
                let src = ((2 * (y - top) + row) * cols + x - left) as usize * 6;
                mix(
                    &mut result.as_mut()[dst..dst + count],
                    &tile.as_raw()[src..src + count],
                );
            }
        }
    }
    Ok(())
}

fn infer(
    image: &Rgb32FImage,
    task: Task,
    model: Option<&Path>,
    rect: [u32; 4],
) -> Result<Rgb32FImage> {
    task.progress(0, 0);
    let mut net = match model {
        Some(path) => session(path)?,
        None => {
            let index = match task {
                Task::Denoise => models::DENOISE,
                Task::Upscale | Task::Enhance => models::UPSCALE,
            };
            session(&models::file(index, false)?)?
        }
    };
    let input_shape = net.inputs()[0]
        .dtype()
        .tensor_shape()
        .context("Missing model input shape")?;
    let grid = Tiles::new(input_shape)?;
    let declared = net.outputs()[0]
        .dtype()
        .tensor_shape()
        .context("Missing model output shape")?;
    match &declared[..] {
        [1 | -1, 3, -1, -1] => {}
        [1 | -1, 3, h, w] => {
            task.model_scale(grid.side, &[1, 3, *h, *w])?;
        }
        _ => bail!("Expected one RGB output in NCHW layout"),
    }
    render_tiles(image, task, &grid, rect, |input, result, origin, window| {
        let tensor = TensorRef::from_array_view(([1, 3, grid.side, grid.side], input))?;
        let out = net
            .run(ort::inputs![tensor])
            .context("ONNX restoration tile failed")?;
        let (shape, data) = out[0].try_extract_tensor::<f32>()?;
        let native = task.model_scale(grid.side, shape)?;
        grid.blend(result, origin, window, native, data)
    })
}

fn render_tiles(
    image: &Rgb32FImage,
    task: Task,
    grid: &Tiles,
    [left, top, w, h]: [u32; 4],
    mut run: impl FnMut(&[f32], &mut Rgb32FImage, (usize, usize), Window) -> Result<()>,
) -> Result<Rgb32FImage> {
    let cols = grid.indices(left, w, image.width());
    let rows = grid.indices(top, h, image.height());
    let window = Window::new(image.dimensions(), left, top, task.output_scale());
    let total = cols.len() * rows.len();
    task.progress(0, total);
    let mut input = vec![0.; 3 * grid.side * grid.side];
    let (width, height) = task.dimensions(w, h)?;
    let mut result = output(width, height)?;
    let mut last = 0;
    let mut done = 0;
    for row in rows {
        for col in cols.clone() {
            crate::studio::check_cancel()?;
            let origin = (col * grid.stride, row * grid.stride);
            grid.pack(image, origin.0, origin.1, &mut input);
            run(&input, &mut result, origin, window)?;
            done += 1;
            if done == total || done * 50 / total > last {
                last = done * 50 / total;
                task.progress(done, total);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
