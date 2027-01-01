//! Read the same active raster and orientation as the full RAW decoder.
//! Opening a header does not unpack or demosaic the sensor pixels.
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

pub(crate) fn raw_frame(path: &Path) -> Option<RawFrame> {
    type Handle = *mut c_void;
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
    // integers. Close on either outcome before inspecting the result.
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
        close(h);
        if !ok {
            return None;
        }
        frame(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
