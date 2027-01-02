//! Read the same active raster and orientation as the full RAW decoder.
//! Opening a header does not unpack or demosaic the sensor pixels.
mod flash;
use super::*;
use std::ffi::{c_int, c_void};

pub(crate) struct RawFrame {
    pub aspect: f64,
    pub exif: u8,
    pub area: [f64; 4],
}

fn frame(fields: [u32; 9]) -> Option<RawFrame> {
    let [w, h, flip, left, top, x, y, cw, ch] = fields;
    // LibRaw flips the source axes before transposing them. These are
    // its internal bit flags, not EXIF orientation numbers.
    let exif = *[1, 2, 4, 3, 5, 8, 6, 7].get(flip as usize)?;
    let x = x.checked_sub(left)?;
    let y = y.checked_sub(top)?;
    let right = x.checked_add(cw)?;
    let bottom = y.checked_add(ch)?;
    if cw == 0 || ch == 0 || right > w || bottom > h {
        return None;
    }
    let (w, h) = (f64::from(w), f64::from(h));
    Some(RawFrame {
        aspect: w / h,
        exif,
        area: [
            f64::from(x) / w,
            f64::from(y) / h,
            f64::from(right) / w,
            f64::from(bottom) / h,
        ],
    })
}

type Handle = *mut c_void;

pub(crate) fn raw_frame(path: &Path) -> Option<RawFrame> {
    with_frame(path, |info, _, _| Some(info))
}

fn with_frame<T>(
    path: &Path,
    inspect: impl FnOnce(RawFrame, &libloading::Library, Handle) -> Option<T>,
) -> Option<T> {
    if path.metadata().ok()?.len() > 1024 * 1024 * 1024 {
        return None;
    }
    let lib = decoder_library().ok()?;
    #[cfg(windows)]
    let (symbol, name) = {
        use std::os::windows::ffi::OsStrExt;
        let mut units: Vec<_> = path.as_os_str().encode_wide().collect();
        if units.contains(&0) {
            return None;
        }
        units.push(0);
        (b"libraw_open_wfile", units)
    };
    #[cfg(not(windows))]
    let (symbol, name) = (
        b"libraw_open_file",
        std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).ok()?,
    );

    // SAFETY: Resolve all symbols before allocating. The live C library
    // owns the handle, and its v1 extension writes exactly nine unsigned
    // integers. The inspection cannot retain the handle or its buffers.
    unsafe {
        let query = lib
            .get::<unsafe extern "C" fn(Handle, *mut u32) -> c_int>(b"kehpt_libraw_frame_v1")
            .ok()?;
        let init = lib
            .get::<unsafe extern "C" fn(u32) -> Handle>(b"libraw_init")
            .ok()?;
        let close = lib
            .get::<unsafe extern "C" fn(Handle)>(b"libraw_close")
            .ok()?;
        let open = lib
            .get::<unsafe extern "C" fn(Handle, *const c_void) -> c_int>(symbol)
            .ok()?;
        let mut fields = [0; 9];
        let h = init(0);
        if h.is_null() {
            return None;
        }
        let ok = open(h, name.as_ptr().cast()) == 0 && query(h, fields.as_mut_ptr()) == 1;
        let result = if ok {
            frame(fields).and_then(|info| inspect(info, lib, h))
        } else {
            None
        };
        close(h);
        result
    }
}

// Only the worker may request this provisional view. Prefer a camera
// JPEG, even when the experimental sensor preview is enabled. Neither
// result belongs in the linear cache, editing tools or output pipeline.
pub(crate) fn camera_preview(path: &Path) -> Option<RgbImage> {
    if !raw_photo(path) || path.is_symlink() || !path.is_file() {
        return None;
    }
    let (info, jpeg) = with_frame(path, |info, lib, h| {
        if info.area != [0., 0., 1., 1.] {
            return None;
        }
        let jpeg = (|| {
            // SAFETY: The open LibRaw processor owns the thumbnail until make
            // returns a caller-owned copy. Only read the declared JPEG payload
            // and release that copy once, even for an unsupported bitmap.
            unsafe {
                let unpack = lib
                    .get::<unsafe extern "C" fn(Handle) -> c_int>(b"libraw_unpack_thumb")
                    .ok()?;
                let make = lib
                    .get::<unsafe extern "C" fn(Handle, *mut c_int) -> *mut Bitmap>(
                        b"libraw_dcraw_make_mem_thumb",
                    )
                    .ok()?;
                let clear = lib
                    .get::<unsafe extern "C" fn(*mut Bitmap)>(b"libraw_dcraw_clear_mem")
                    .ok()?;
                if unpack(h) != 0 {
                    return None;
                }
                let mut status = 0;
                let ptr = make(h, &mut status);
                if ptr.is_null() {
                    return None;
                }
                let size = (*ptr).size as usize;
                let bytes = (status == 0 && (*ptr).kind == 1 && (4..=8 << 20).contains(&size))
                    .then(|| std::slice::from_raw_parts((*ptr).data.as_ptr(), size).to_vec());
                clear(ptr);
                bytes
            }
        })();
        Some((info, jpeg))
    })?;
    if let Some(image) = jpeg.and_then(|data| thumbnail(&info, &data)) {
        return Some(image);
    }
    if std::env::var("KEHPT_FLASHRAW_PREVIEW").as_deref() != Ok("1") {
        return None;
    }
    let start = std::time::Instant::now();
    let result = flash::preview(path, &info);
    if std::env::var_os("KEHPT_PREVIEW_TRACE").is_some() {
        eprintln!(
            "flashraw preview={} elapsed_us={}",
            result.is_some(),
            start.elapsed().as_micros()
        );
    }
    result
}

fn thumbnail(info: &RawFrame, jpeg: &[u8]) -> Option<RgbImage> {
    let decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg)).ok()?;
    let (w, h) = decoder.dimensions();
    // A portrait JPEG already rotated by the camera can have the inverse
    // aspect. Skip ambiguous framing instead of rotating it a second time.
    if w.max(h) < 256
        || w.max(h) > 16_000
        || u64::from(w) * u64::from(h) > 50_000_000
        || (f64::from(w) / f64::from(h) / info.aspect - 1.).abs() > 0.02
    {
        return None;
    }
    let mut image = if w * h > 12_000_000 {
        // Full-size camera JPEGs can exceed our normal decode budget.
        // Reduce during inverse DCT or skip them. Never retry at full size.
        drop(decoder);
        DynamicImage::ImageRgb8(reduced_jpeg(jpeg, w, h)?)
    } else {
        DynamicImage::from_decoder(decoder).ok()?
    };
    image.apply_orientation(image::metadata::Orientation::from_exif(info.exif)?);
    if w.max(h) > 800 {
        image = image.thumbnail(800, 800);
    }
    Some(image.into_rgb8())
}

fn reduced_jpeg(jpeg: &[u8], width: u32, height: u32) -> Option<RgbImage> {
    use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};

    let mut decoder = Decoder::new(jpeg);
    decoder.read_info().ok()?;
    let info = decoder.info()?;
    // Progressive scans can allocate coefficients for the entire source.
    if info.coding_process != CodingProcess::DctSequential
        || info.pixel_format != PixelFormat::RGB24
        || (u32::from(info.width), u32::from(info.height)) != (width, height)
    {
        return None;
    }
    let (w, h) = decoder.scale(800, 800).ok()?;
    if w.max(h) > 1600 || w.min(h) == 0 {
        return None;
    }
    decoder.set_max_decoding_buffer_size(1600 * 1600 * 3);
    RgbImage::from_raw(w.into(), h.into(), decoder.decode().ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provisional_jpeg_rejects_bad_framing_and_limits_the_long_edge() {
        let info = || frame([1600, 1200, 6, 0, 0, 0, 0, 1600, 1200]).unwrap();
        for (w, h) in [(160, 120), (300, 400), (640, 360)] {
            let bytes = jpeg(&RgbImage::new(w, h), 80).unwrap();
            assert!(thumbnail(&info(), &bytes).is_none());
        }
        assert!(thumbnail(&info(), b"not a JPEG").is_none());
        let bytes = jpeg(&RgbImage::new(960, 720), 80).unwrap();
        assert_eq!(thumbnail(&info(), &bytes).unwrap().dimensions(), (600, 800));
    }

    #[test]
    fn large_camera_jpeg_reduces_during_decode_before_rotation() {
        // Nikon D3S embedded preview dimensions, just above 12 MP.
        let (w, h) = (4256, 2832);
        let info = frame([4284, 2844, 6, 2, 0, 2, 0, 4284, 2844]).unwrap();
        let bytes = jpeg(&RgbImage::from_pixel(w, h, image::Rgb([40, 120, 220])), 80).unwrap();
        assert_eq!(
            reduced_jpeg(&bytes, w, h).unwrap().dimensions(),
            (1064, 708)
        );
        let image = thumbnail(&info, &bytes).unwrap();
        assert_eq!(image.dimensions(), (532, 800));
        assert!(image[(100, 100)][2] > 200);
        assert!(reduced_jpeg(&bytes, h, w).is_none());
        assert!(thumbnail(&info, &bytes[..bytes.len() / 2]).is_none());
    }

    #[test]
    fn dng_inset_is_relative_to_the_active_raster_and_must_fit() {
        let fields = [200, 100, 6, 10, 12, 30, 22, 160, 70];
        let info = frame(fields).unwrap();
        assert_eq!(info.area, [0.1, 0.1, 0.9, 0.8]);
        assert_eq!(info.exif, 6);
        assert_eq!(info.aspect, 2.);
        for (index, value) in [
            (0, 0),
            (2, 8),
            (5, 9),
            (6, 10),
            (7, 181),
            (8, 91),
            (7, 0),
            (8, u32::MAX),
        ] {
            let mut bad = fields;
            bad[index] = value;
            assert!(frame(bad).is_none());
        }
    }
}
