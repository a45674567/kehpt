mod camera;
pub use camera::CameraProfile;
mod preview;
mod project_cache;
pub(crate) use project_cache::{preview_rgb, project_preview, timed_preview};
mod raw_exif;
mod x3f;
use crate::storage::*;
use anyhow::{bail, ensure, Context, Result};
use image::{
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    DynamicImage, ImageDecoder, ImageReader, RgbImage,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::BufReader,
    path::{Path, PathBuf},
};

/// Convert display sRGB to CIELAB under D65 for colour comparisons.
pub(crate) fn lab(rgb: [u8; 3]) -> [f64; 3] {
    static LINEAR: std::sync::LazyLock<[f64; 256]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|i| crate::edit::linear(i as u8)));
    let [r, g, b] = rgb.map(|v| LINEAR[v as usize]);
    let f = |v: f64| {
        if v > 216. / 24389. {
            v.cbrt()
        } else {
            v * (841. / 108.) + 4. / 29.
        }
    };
    let x = f((0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047);
    let y = f(0.2126729 * r + 0.7151522 * g + 0.0721750 * b);
    let z = f((0.0193339 * r + 0.1191920 * g + 0.9503041 * b) / 1.08883);
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}

pub fn ext(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub fn photo(p: &Path) -> bool {
    matches!(
        ext(p).as_str(),
        "jpg"
            | "jpeg"
            | "tif"
            | "tiff"
            | "cr2"
            | "cr3"
            | "nef"
            | "nrw"
            | "arw"
            | "srf"
            | "sr2"
            | "raf"
            | "orf"
            | "rw2"
            | "pef"
            | "ptx"
            | "dng"
            | "3fr"
            | "iiq"
            | "erf"
            | "mrw"
            | "x3f"
    )
}

// Anchor the decoder to the installed executable, even when launched through
// a symlink. A standalone CLI must never search the shoot or working folder.
fn packaged_raw(executable: &Path) -> Option<PathBuf> {
    let dir = executable.parent()?;
    if cfg!(windows) {
        return Some(dir.join("libraw.dll"));
    }
    if !dir.join("kehpt-desktop").is_file() {
        return None;
    }
    if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
        let contents = dir.parent()?;
        if contents.join("Info.plist").is_file() {
            return Some(contents.join("Frameworks/libraw_r.dylib"));
        }
    }
    if cfg!(target_os = "linux") && dir.ends_with("usr/lib/kehpt") {
        return Some(dir.join("libraw_r.so"));
    }
    None
}

pub(crate) fn raw_library_path() -> Result<PathBuf> {
    let mut candidates = vec![];
    if let Some(v) = std::env::var_os("KEHPT_LIBRAW") {
        let p = PathBuf::from(v);
        ensure!(p.is_absolute(), "KEHPT_LIBRAW must be absolute");
        candidates.push(p)
    } else if let Some(path) = packaged_raw(&std::env::current_exe()?) {
        ensure!(
            path.is_file(),
            "Missing LibRaw at {}. Reinstall the package or set KEHPT_LIBRAW.",
            path.display()
        );
        candidates.push(path);
    } else {
        for dir in [
            "/opt/homebrew/lib",
            "/usr/local/lib",
            "/usr/lib/x86_64-linux-gnu",
            "/usr/lib/aarch64-linux-gnu",
            "/usr/lib64",
            "/usr/lib",
        ] {
            for name in [
                "libraw_r.so.24",
                "libraw.so.24",
                "libraw_r.so.23",
                "libraw.so.23",
                "libraw_r.so.20",
                "libraw.so.20",
                "libraw.dylib",
                "libraw_r.dylib",
            ] {
                candidates.push(Path::new(dir).join(name));
            }
        }
    }
    for p in candidates {
        if p.is_absolute() && p.is_file() {
            // Only the explicit override, the installed package or known system locations.
            return Ok(p);
        }
    }
    bail!("Install LibRaw or set KEHPT_LIBRAW to its absolute shared library path")
}

fn raw_library() -> Result<libloading::Library> {
    let path = raw_library_path()?;
    Ok(unsafe { libloading::Library::new(path) }?)
}

mod raw_frame;
pub(crate) use raw_frame::{camera_preview, raw_frame};

fn decoder_library() -> Result<&'static libloading::Library> {
    // System builds can start OpenMP workers that outlive a decode. Unloading
    // LibRaw between frames can unmap code those workers are still executing.
    // Share the library for this process only. Each image gets a fresh handle.
    static LIBRARY: std::sync::LazyLock<Result<libloading::Library>> =
        std::sync::LazyLock::new(raw_library);
    LIBRARY.as_ref().map_err(|err| anyhow::anyhow!("{err:#}"))
}

// LibRaw_errors values are part of the C interface. Keep the code for
// troubleshooting without treating every failure as a damaged original.
fn raw_error(path: &Path, stage: &str, code: i32) -> anyhow::Error {
    let format = ext(path).to_ascii_uppercase();
    let advice = match code {
        -2 | -8 if format == "X3F" => "Check the original and use a decoder with Sigma X3F support, such as the one in Kehpt’s desktop package.",
        -2 | -8 => "Check the original and whether this decoder supports the camera and recording mode.",
        -100007 | -100013 => "Free some memory and try again.",
        -100008 | -100009 => "Check that the copy is complete and compare it with the original.",
        -100012 => "This image exceeds the decoder’s size limit.",
        _ => "Check the original and the installed RAW decoder.",
    };
    anyhow::anyhow!("Could not {stage} this {format} file. {advice} (LibRaw {code})")
}

#[test]
fn raw_errors_distinguish_unsupported_formats_from_read_failures() {
    let file = Path::new("test.x3f");
    let unsupported = raw_error(file, "open", -2).to_string();
    assert!(unsupported.contains("open this X3F") && unsupported.contains("X3F support"));
    assert!(unsupported.contains("LibRaw -2"));
    let incomplete = raw_error(file, "unpack", -100009).to_string();
    assert!(incomplete.contains("unpack") && incomplete.contains("copy is complete"));
    assert!(!incomplete.contains("X3F support"));
    let other = raw_error(Path::new("photo.nef"), "develop", -8).to_string();
    assert!(other.contains("NEF") && other.contains("recording mode"));
    assert!(!other.contains("X3F"));
}

#[repr(C)]
struct Bitmap {
    kind: std::ffi::c_int,
    height: u16,
    width: u16,
    colors: u16,
    bits: u16,
    size: u32,
    data: [u8; 0],
}

enum RawOutput {
    Display,
    Camera,
    Linear,
}

struct OwnedBitmap {
    ptr: *mut Bitmap,
    clear: unsafe extern "C" fn(*mut Bitmap),
}

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        // SAFETY: This is the sole owner of make_mem_image's allocation.
        // The decoder library stays loaded for the life of the process.
        unsafe { (self.clear)(self.ptr) }
    }
}

fn with_raw_bitmap<T>(
    path: &Path,
    output: RawOutput,
    consume: impl FnOnce(u32, u32, &[u8]) -> Result<T>,
) -> Result<T> {
    let linear = matches!(output, RawOutput::Linear);
    use std::ffi::{c_int, c_void};
    type Handle = *mut c_void;
    let lib = decoder_library()?;
    ensure!(
        path.metadata()?.len() <= 1024 * 1024 * 1024,
        "RAW file too large"
    );
    let mut data = fs::read(path)?;
    // SAFETY: LibRaw's public C ABI. Keep the library and opened buffer alive until
    // the processor closes. Borrow validated bytes only while the bitmap lives.
    unsafe {
        let init = lib.get::<unsafe extern "C" fn(u32) -> Handle>(b"libraw_init")?;
        let close = lib.get::<unsafe extern "C" fn(Handle)>(b"libraw_close")?;
        let open = lib.get::<unsafe extern "C" fn(Handle, *mut c_void, usize) -> c_int>(
            b"libraw_open_buffer",
        )?;
        let unpack = lib.get::<unsafe extern "C" fn(Handle) -> c_int>(b"libraw_unpack")?;
        let process = lib.get::<unsafe extern "C" fn(Handle) -> c_int>(b"libraw_dcraw_process")?;
        let make = lib.get::<unsafe extern "C" fn(Handle, *mut c_int) -> *mut Bitmap>(
            b"libraw_dcraw_make_mem_image",
        )?;
        let clear = lib.get::<unsafe extern "C" fn(*mut Bitmap)>(b"libraw_dcraw_clear_mem")?;
        let get = lib.get::<unsafe extern "C" fn(Handle, c_int) -> f32>(b"libraw_get_cam_mul")?;
        let set = lib.get::<unsafe extern "C" fn(Handle, c_int, f32)>(b"libraw_set_user_mul")?;
        // Resolve the optional controls before allocating a decoder handle.
        type SetInt = unsafe extern "C" fn(Handle, c_int);
        type Gamma = unsafe extern "C" fn(Handle, c_int, f32);
        let custom = if !matches!(output, RawOutput::Display) {
            Some((
                lib.get::<SetInt>(b"libraw_set_output_color")?,
                lib.get::<SetInt>(b"libraw_set_output_bps")?,
                lib.get::<SetInt>(b"libraw_set_no_auto_bright")?,
                lib.get::<Gamma>(b"libraw_set_gamma")?,
            ))
        } else {
            None
        };
        let h = init(0);
        ensure!(!h.is_null(), "LibRaw allocation failed");
        let bitmap = (|| -> Result<*mut Bitmap> {
            let check = |stage, status| {
                ensure!(status == 0, raw_error(path, stage, status));
                Ok::<_, anyhow::Error>(())
            };
            check("open", open(h, data.as_mut_ptr().cast(), data.len()))?;
            check("unpack", unpack(h))?;
            // LibRaw's camera mode also handles missing multipliers, camera
            // white samples and files with white balance already applied.
            // The desktop build exposes the flag without depending on offsets
            // in the version-specific libraw_data_t. Keep stock ABI support.
            if let Ok(camera_wb) =
                lib.get::<unsafe extern "C" fn(Handle)>(b"kehpt_libraw_camera_wb")
            {
                camera_wb(h);
            } else if get(h, 0) > 0. && get(h, 1) > 0. && get(h, 2) > 0. {
                for i in 0..4 {
                    let m = get(h, i);
                    set(h, i, if m > 0. { m } else { get(h, 1) });
                }
            } else if !matches!(output, RawOutput::Display) {
                bail!("Camera white balance unavailable. Use the desktop package for automatic fallback.");
            }
            if let Some((colour, bits, brightness, gamma)) = &custom {
                colour(h, i32::from(linear)); // sRGB primaries for Studio, camera RGB for ICC
                bits(h, 16);
                brightness(h, 1); // disable automatic histogram brightening
                gamma(h, 0, 1.);
                gamma(h, 1, 1.);
            }
            check("develop", process(h))?;
            let mut status = 0;
            let ptr = make(h, &mut status);
            ensure!(!ptr.is_null(), raw_error(path, "render", status));
            Ok(ptr)
        })();
        // make_mem_image returns a separate caller-owned allocation. Release
        // the processor and its borrowed input before expanding 16-bit pixels
        // to floats. Keep the library loaded through dcraw_clear_mem.
        close(h);
        drop(data);
        let bitmap = OwnedBitmap {
            ptr: bitmap?,
            clear: *clear,
        };
        let b = &*bitmap.ptr;
        let n = b.width as usize * b.height as usize;
        let expected = if custom.is_some() { 16 } else { 8 };
        ensure!(
            b.kind == 2
                && b.colors == 3
                && b.bits == expected
                && n > 0
                && n <= 250_000_000
                && n * 3 * (expected as usize / 8) == b.size as usize,
            "Invalid RAW bitmap or unsupported channel layout"
        );
        let bytes = std::slice::from_raw_parts(b.data.as_ptr(), b.size as usize);
        consume(b.width.into(), b.height.into(), bytes)
    }
}

// Native-endian RGB16. Borrow bytes without assuming the C buffer is aligned.
pub(crate) type LinearPixel = [[u8; 2]; 3];

pub(crate) fn with_linear_raw<T>(
    path: &Path,
    remaining: u64,
    consume: impl FnOnce(u32, u32, &[LinearPixel]) -> Result<T>,
) -> Result<T> {
    ensure!(
        path.is_file() && !path.is_symlink() && raw_photo(path),
        "Choose a supported RAW original"
    );
    with_raw_bitmap(path, RawOutput::Linear, |w, h, bytes| {
        ensure!(
            u64::from(w) * u64::from(h) <= remaining,
            "Reduce the number of RAW frames in this operation"
        );
        consume(w, h, bytes.as_chunks::<2>().0.as_chunks::<3>().0)
    })
}

#[inline]
pub(crate) fn linear_sample(bytes: [u8; 2]) -> f32 {
    f32::from(u16::from_ne_bytes(bytes)) / 65535.
}

// ImageReader narrows the TIFF decoding buffer to the raster byte count.
// For small thumbnails the ICC tag alone can exceed that budget. Read it
// under the TIFF library's metadata limits first, then limit the raster.
type ProfiledDecoder = (Box<dyn ImageDecoder>, Option<Vec<u8>>);
fn decoder_with_profile(path: &Path) -> Result<ProfiledDecoder> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    if reader.format() == Some(image::ImageFormat::Tiff) {
        let mut decoder = image::codecs::tiff::TiffDecoder::new(reader.into_inner())?;
        let profile = decoder.icc_profile()?;
        decoder.set_limits(image::Limits::default())?;
        Ok((Box::new(decoder), profile))
    } else {
        let mut decoder = reader.into_decoder()?;
        let profile = decoder.icc_profile()?;
        Ok((Box::new(decoder), profile))
    }
}

pub fn decode(path: &Path) -> Result<RgbImage> {
    decode_with_profile(path, None)
}
/// Culling must reject ambiguous groups to protect manual decisions.
/// Import keeps the entire group whenever the match is uncertain.
pub fn raw_jpeg_pairs(files: &[PathBuf], reject_ambiguous: bool) -> Result<Vec<(usize, usize)>> {
    let mut stems = std::collections::BTreeMap::new();
    for (idx, file) in files.iter().enumerate() {
        let key = (
            file.parent(),
            file.file_stem()
                .context("Missing filename stem")?
                .to_string_lossy()
                .to_lowercase(),
        );
        stems.entry(key).or_insert_with(Vec::new).push(idx);
    }
    let mut pairs = Vec::new();
    for indices in stems.values() {
        let raw = indices.iter().find(|&&i| raw_photo(&files[i]));
        let jpeg = indices
            .iter()
            .find(|&&i| matches!(ext(&files[i]).as_str(), "jpg" | "jpeg"));
        if let (Some(&r), Some(&j)) = (raw, jpeg) {
            let exact = indices.len() == 2 && files[r].file_stem() == files[j].file_stem();
            if !exact && !reject_ambiguous {
                continue;
            }
            ensure!(
                exact,
                "Ambiguous RAW+JPEG filenames near {}. Use one RAW and one JPEG with matching case per stem, or disable pairing.",
                files[r].display()
            );
            pairs.push((r, j));
        }
    }
    Ok(pairs)
}

pub fn raw_photo(path: &Path) -> bool {
    photo(path) && !matches!(ext(path).as_str(), "jpg" | "jpeg" | "tif" | "tiff")
}
pub fn decode_with_profile(path: &Path, profile: Option<&CameraProfile>) -> Result<RgbImage> {
    ensure!(
        path.is_file() && !path.is_symlink() && photo(path),
        "Unsupported or missing original"
    );
    if raw_photo(path) {
        let output = if profile.is_some() {
            RawOutput::Camera
        } else {
            RawOutput::Display
        };
        return with_raw_bitmap(path, output, |w, h, bytes| match profile {
            Some(input) => input.convert(w, h, bytes),
            None => RgbImage::from_raw(w, h, bytes.to_vec()).context("Invalid RGB data"),
        })
        .with_context(|| format!("Reading {}", path.display()));
    }
    ensure!(profile.is_none(), "A camera ICC requires a RAW original");
    let (mut decoder, icc) = decoder_with_profile(path)?;
    let (w, h) = decoder.dimensions();
    ensure!(
        u64::from(w) * u64::from(h) <= 250_000_000,
        "Image exceeds 250 MP"
    );
    let orientation = decoder.orientation()?;
    let mut im = DynamicImage::from_decoder(decoder)?;
    im.apply_orientation(orientation);
    if let Some(bytes) = icc {
        let (width, height) = (im.width(), im.height());
        use moxcms::{ColorProfile, DataColorSpace, Layout};
        let profile = ColorProfile::new_from_slice(&bytes)?;
        let (source, layout) = match profile.color_space {
            DataColorSpace::Gray => (im.into_luma8().into_raw(), Layout::Gray),
            DataColorSpace::Rgb => (im.into_rgb8().into_raw(), Layout::Rgb),
            _ => bail!("Unsupported embedded colour space"),
        };
        let transform = profile.create_transform_8bit(
            layout,
            &ColorProfile::new_srgb(),
            Layout::Rgb,
            Default::default(),
        )?;
        let mut result = RgbImage::new(width, height);
        transform.transform(&source, result.as_mut())?;
        return Ok(result);
    }
    Ok(im.into_rgb8())
}
/// Full-size editor downloads and the batch pipeline must use identical encoding.
pub fn delivery_jpeg(im: &RgbImage) -> Result<Vec<u8>> {
    jpeg(im, 93)
}
pub fn jpeg(im: &RgbImage, q: u8) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    JpegEncoder::new_with_quality(&mut data, q).encode_image(im)?;
    Ok(data)
}
fn reduced_size(im: &RgbImage, edge: u32) -> Option<(u32, u32)> {
    let longest = im.width().max(im.height());
    if longest <= edge {
        return None;
    }
    let scale = edge as f64 / longest as f64;
    let scaled = |n: u32| (n as f64 * scale).round().max(1.) as u32;
    Some((scaled(im.width()), scaled(im.height())))
}
pub fn resize(im: RgbImage, size: u32) -> RgbImage {
    let Some((w, h)) = reduced_size(&im, size) else {
        return im;
    };
    imageops::resize(&im, w, h, FilterType::Lanczos3)
}

fn preview_name(
    path: &Path,
    edge: u32,
    (len, mtime): (u64, i64),
    hash: Option<&str>,
) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(match hash {
            Some(h) => format!("rust3:{}:{h}:{edge}", utf(path)?),
            None => format!(
                "rust4:{}:{mtime}:{len}:{edge}:{:?}",
                utf(path)?,
                crate::storage::preview_identity(path)?
            ),
        })
    ))
}

pub fn thumbnail(path: &Path, cache: &Path, edge: u32, hash: Option<&str>) -> Result<PathBuf> {
    let (len, mtime) = stamp(path)?;
    ensure!(!cache.is_symlink(), "Unsafe preview cache");
    fs::create_dir_all(cache)?;
    let key = preview_name(path, edge, (len, mtime), hash)?;
    let dest = within(cache, &cache.join(format!("{key}.jpg")))?;
    if !dest.is_file() {
        let bytes = jpeg(&resize(decode(path)?, edge), 85)?;
        ensure!(
            stamp(path)? == (len, mtime),
            "Original changed during preview"
        );
        // Two versions of the same photo can request one cached thumbnail
        // concurrently. Accept only an identical result from the other writer.
        if let Err(e) = atomic(&dest, &bytes, false) {
            if dest.is_symlink() || !fs::read(&dest).is_ok_and(|existing| existing == bytes) {
                return Err(e);
            }
        }
    }
    Ok(dest)
}
pub fn exif(path: &Path) -> Value {
    read_exif(path, false)
}

pub fn read_exif(path: &Path, places: bool) -> Value {
    use exif::{In, Tag};
    let mut out = json!({});
    let Ok(file) = fs::File::open(path) else {
        return out;
    };
    if ext(path) == "x3f" {
        return x3f::read(BufReader::new(file)).unwrap_or(out);
    }
    let Some(parts) = raw_exif::read(file, &ext(path), places) else {
        return out;
    };
    if places {
        if let Some((lat, lon)) = parts.iter().find_map(crate::places::coordinates) {
            out["latitude"] = json!(lat);
            out["longitude"] = json!(lon);
        }
    }
    let field = |tag| {
        parts
            .iter()
            .find_map(|meta| meta.get_field(tag, In::PRIMARY))
    };
    for (tag, key) in [
        (Tag::Model, "camera"),
        (Tag::LensModel, "lens"),
        (Tag::DateTimeOriginal, "date"),
        (Tag::SubSecTimeOriginal, "subsecond"),
        (Tag::OffsetTimeOriginal, "offset"),
    ] {
        if let Some(f) = field(tag) {
            out[key] = json!(f.display_value().to_string().trim_matches('"').trim());
        }
    }
    if let Some(f) = field(Tag::ExposureMode) {
        out["exposure_mode"] = json!(f.value.get_uint(0));
    }
    let sensitivity = |tag| field(tag).and_then(|f| f.value.get_uint(0));
    let mut iso = sensitivity(Tag::PhotographicSensitivity);
    if ext(path) == "rw2" {
        // Panasonic's RAW directory may carry sensitivity instead of Exif.
        let raw = |id| sensitivity(Tag(exif::Context::Tiff, id));
        iso = iso
            .filter(|n| *n > 0 && *n != 65535)
            .or_else(|| raw(0x17).filter(|n| *n > 0 && *n != 65535))
            .or_else(|| raw(0x37).filter(|n| *n > 0 && *n != 65535));
    }
    if let Some(n) = iso {
        out["iso"] = json!(n);
    }
    for (tag, key) in [
        (Tag::FNumber, "aperture"),
        (Tag::FocalLength, "focal_mm"),
        (Tag::ExposureTime, "shutter"),
    ] {
        if let Some(exif::Value::Rational(v)) = field(tag).map(|f| &f.value) {
            if let Some(x) = v.first() {
                out[key] = json!(x.to_f64());
            }
        }
    }
    if let Ok(t) = chrono::NaiveDateTime::parse_from_str(text(&out["date"]), "%Y-%m-%d %H:%M:%S")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(text(&out["date"]), "%Y:%m:%d %H:%M:%S"))
    {
        if let Some(local) = t.and_local_timezone(chrono::Local).earliest() {
            out["capture_ts"] = json!(local.timestamp());
        }
    }
    out
}

pub fn signature(im: &RgbImage) -> (String, String) {
    let means = [0, 1, 2]
        .map(|i| im.pixels().map(|p| p[i] as f64).sum::<f64>() / (im.width() * im.height()) as f64);
    (format!("{:016x}", phash(im)), json!(means).to_string())
}

pub fn phash(im: &RgbImage) -> u64 {
    let scaled = imageops::resize(im, 32, 32, FilterType::Lanczos3);
    let mut cos = [[0.; 32]; 8];
    for (k, c) in cos.iter_mut().enumerate() {
        for (i, v) in c.iter_mut().enumerate() {
            *v = (std::f64::consts::PI * k as f64 * (i as f64 + 0.5) / 32.).cos()
        }
    }
    let mut coeff = [0.; 64];
    for (x, y, p) in scaled.enumerate_pixels() {
        let val = (299. * p[0] as f64 + 587. * p[1] as f64 + 114. * p[2] as f64) / 1000.;
        for j in 0..8 {
            for i in 0..8 {
                coeff[j * 8 + i] += val * cos[j][y as usize] * cos[i][x as usize];
            }
        }
    }
    for x in &mut coeff {
        if x.abs() < 1e-7 {
            *x = 0.;
        }
    }
    let mut sorted = coeff;
    sorted.sort_by(f64::total_cmp);
    let median = (sorted[31] + sorted[32]) / 2.;
    coeff
        .iter()
        .fold(0, |v, c| (v << 1) | u64::from(*c > median))
}

/// Studio keeps scene values in linear sRGB. No 8-bit preview enters a merge.
pub fn linear_profile() -> moxcms::ColorProfile {
    let mut profile = moxcms::ColorProfile::new_srgb();
    profile.cicp = None;
    profile.red_trc = Some(moxcms::curve_from_gamma(1.));
    profile.green_trc = profile.red_trc.clone();
    profile.blue_trc = profile.red_trc.clone();
    profile
}

// moxcms stamps each encoding with the current UTC time. Only the ICC
// dateTimeNumber at header bytes 24..36 may differ for a Studio round trip.
// Compare every colour tag, including curves and any embedded LUTs.
fn same_studio_profile(source: &[u8], target: &[u8]) -> bool {
    source.len() >= 128
        && source.len() == target.len()
        && source[..24] == target[..24]
        && source[36..] == target[36..]
}

pub fn linear(path: &Path, remaining: u64) -> Result<image::Rgb32FImage> {
    use moxcms::{ColorProfile, DataColorSpace, Layout};
    ensure!(
        path.is_file() && !path.is_symlink() && photo(path),
        "Choose a JPEG, TIFF or supported RAW original"
    );
    if raw_photo(path) {
        return with_linear_raw(path, remaining, |w, h, pixels| {
            let values = pixels
                .as_flattened()
                .iter()
                .copied()
                .map(linear_sample)
                .collect();
            image::Rgb32FImage::from_raw(w, h, values).context("Invalid linear RGB data")
        });
    }
    let (mut decoder, icc) = decoder_with_profile(path)?;
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= remaining,
        "Image set exceeds Studio memory budget"
    );
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let (w, h) = (image.width(), image.height());
    let Some(bytes) = icc else {
        let mut linear = image.into_rgb32f();
        for v in linear.as_mut() {
            *v = if *v <= 0.04045 {
                *v / 12.92
            } else {
                ((*v + 0.055) / 1.055).powf(2.4)
            };
        }
        return Ok(linear);
    };
    let profile = ColorProfile::new_from_slice(&bytes)?;
    let target = linear_profile();
    let (source, layout) = match profile.color_space {
        DataColorSpace::Gray => (image.to_luma32f().into_raw(), Layout::Gray),
        DataColorSpace::Rgb => (image.into_rgb32f().into_raw(), Layout::Rgb),
        _ => bail!("Unsupported embedded colour space"),
    };
    // A colour-managed round trip through a bounded transform would clip HDR values.
    if layout == Layout::Rgb && same_studio_profile(&bytes, &target.encode()?) {
        return image::Rgb32FImage::from_raw(w, h, source).context("Invalid linear image");
    }
    let transform =
        profile.create_transform_f32(layout, &target, Layout::Rgb, Default::default())?;
    let mut out = image::Rgb32FImage::new(w, h);
    transform.transform(&source, out.as_mut())?;
    Ok(out)
}
