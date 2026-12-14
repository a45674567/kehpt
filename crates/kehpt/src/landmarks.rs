//! Optional MediaPipe Tasks 1.4.0 C ABI. The task, its buffer, the library and
//! the result owners remain on the creating thread. No pointers escape detection.
use anyhow::{ensure, Context, Result};
use libloading::Library;
use std::{
    ffi::{c_char, c_void, CStr},
    path::PathBuf,
    ptr,
};
type Handle = *mut c_void;
type ErrPtr = *mut *mut c_char;
type Create = unsafe extern "C" fn(*const Options, *mut Handle, ErrPtr) -> i32;
type Image = unsafe extern "C" fn(i32, i32, i32, *const u8, i32, *mut Handle, ErrPtr) -> i32;
type Detect = unsafe extern "C" fn(Handle, Handle, Handle, *mut Detection, ErrPtr) -> i32;
type Close = unsafe extern "C" fn(Handle, ErrPtr) -> i32;
type Release = unsafe extern "C" fn(Handle);
type FreeResult = unsafe extern "C" fn(*mut Detection);
type FreeError = unsafe extern "C" fn(*mut c_char);

#[repr(C)]
struct Base {
    model: *const u8,
    size: u32,
    path: *const c_char,
    fd: i32,
    delegate: i32,
    env: i32,
    system: i32,
    host_version: *const c_char,
    ca_bundle: *const c_char,
    app_id: *const c_char,
    app_version: *const c_char,
    npu_dir: *const c_char,
    threads: i32,
    xnnpack: u8,
    kernel: *const c_char,
    gpu_dir: *const c_char,
    token: *const c_char,
    backend: i32,
    runtime: usize,
    accelerator: usize,
    context: Handle,
}
#[repr(C)]
struct Options {
    base: Base,
    mode: i32,
    faces: i32,
    detection: f32,
    presence: f32,
    tracking: f32,
    shapes: u8,
    matrices: u8,
    callback: Handle,
    user: Handle,
}
#[repr(C)]
struct List<T> {
    data: *const T,
    n: u32,
}
#[repr(C)]
struct Point {
    x: f32,
    y: f32,
    z: f32,
    has_visibility: u8,
    visibility: f32,
    has_presence: u8,
    presence: f32,
    name: *const c_char,
}
#[repr(C)]
struct Category {
    index: i32,
    score: f32,
    name: *const c_char,
    display: *const c_char,
}
#[repr(C)]
struct Detection {
    faces: List<List<Point>>,
    shapes: List<List<Category>>,
    matrices: List<c_void>,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<Base>() == 144);
    assert!(std::mem::size_of::<Options>() == 184);
    assert!(std::mem::size_of::<Detection>() == 48);
};

pub struct Detector {
    _lib: Library,
    _model: Vec<u8>,
    handle: Handle,
    image: Image,
    detect: Detect,
    free_image: Release,
    free_result: FreeResult,
    close: Close,
    free_error: FreeError,
}
fn check(status: i32, error: *mut c_char, free: FreeError) -> Result<()> {
    if !error.is_null() {
        // SAFETY: each error is an owned C string from the same Tasks ABI.
        let message = unsafe {
            let s = CStr::from_ptr(error).to_string_lossy().into_owned();
            free(error);
            s
        };
        ensure!(status == 0, "MediaPipe failed: {message}");
    }
    ensure!(status == 0, "MediaPipe status {status}");
    Ok(())
}
impl Detector {
    pub fn configured() -> Result<Option<Self>> {
        let mode = std::env::var("KEHPT_FACE_BACKEND").unwrap_or_default();
        let configured = std::env::var_os("KEHPT_MEDIAPIPE_1_4");
        if mode == "opencv" || mode == "haar" || (configured.is_none() && mode != "mediapipe") {
            return Ok(None);
        }
        let path = PathBuf::from(
            configured.context("Set KEHPT_MEDIAPIPE_1_4 to the MediaPipe Tasks 1.4.0 library")?,
        );
        ensure!(
            path.is_absolute() && path.is_file(),
            "Use an absolute path for MediaPipe Tasks 1.4.0"
        );
        let model = std::fs::read(crate::models::file(4, false)?)?;
        // SAFETY: versioned, user-selected C library. Resolve every function before
        // creating any resources. Options with zero-valued optional fields use CPU.
        unsafe {
            let lib = Library::new(path)?;
            let create = *lib.get::<Create>(b"MpFaceLandmarkerCreate")?;
            let mut instance = Self {
                image: *lib.get(b"MpImageCreateFromUint8Data")?,
                detect: *lib.get(b"MpFaceLandmarkerDetectImage")?,
                free_image: *lib.get(b"MpImageFree")?,
                free_result: *lib.get(b"MpFaceLandmarkerCloseResult")?,
                close: *lib.get(b"MpFaceLandmarkerClose")?,
                free_error: *lib.get(b"MpErrorFree")?,
                handle: ptr::null_mut(),
                _lib: lib,
                _model: model,
            };
            let mut options: Options = std::mem::zeroed();
            options.base.model = instance._model.as_ptr();
            options.base.size = instance._model.len().try_into()?;
            options.base.fd = -1;
            options.base.delegate = 1;
            options.base.threads = 2;
            options.mode = 1;
            options.faces = 10;
            options.detection = 0.5;
            options.presence = 0.5;
            options.tracking = 0.5;
            options.shapes = 1;
            let mut err = ptr::null_mut();
            let status = create(&options, &mut instance.handle, &mut err);
            check(status, err, instance.free_error)?;
            ensure!(!instance.handle.is_null(), "Invalid task handle");
            Ok(Some(instance))
        }
    }
    pub fn score(&mut self, im: &image::RgbImage) -> Result<[f64; 4]> {
        let mut frame = ptr::null_mut();
        let mut err = ptr::null_mut();
        // SAFETY: RGB8 is contiguous and lives through the synchronous image call.
        // Free the frame and all result arrays exactly once, including parse failures.
        unsafe {
            let status = (self.image)(
                1,
                im.width().try_into()?,
                im.height().try_into()?,
                im.as_ptr(),
                im.len().try_into()?,
                &mut frame,
                &mut err,
            );
            check(status, err, self.free_error)?;
            ensure!(!frame.is_null(), "Invalid MediaPipe frame");
            let mut out: Detection = std::mem::zeroed();
            err = ptr::null_mut();
            let status = (self.detect)(self.handle, frame, ptr::null_mut(), &mut out, &mut err);
            (self.free_image)(frame);
            check(status, err, self.free_error)?;
            let summary = summarize(&out, im.width() as f64, im.height() as f64);
            (self.free_result)(&mut out);
            summary
        }
    }
}
impl Drop for Detector {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let mut err = ptr::null_mut();
            // SAFETY: handle produced by create, closed before dropping the library.
            let status = unsafe { (self.close)(self.handle, &mut err) };
            let _ = check(status, err, self.free_error);
        }
    }
}
unsafe fn items<T>(list: &List<T>, max: u32) -> Result<&[T]> {
    if list.n == 0 {
        return Ok(&[]);
    }
    ensure!(
        !list.data.is_null() && list.n <= max,
        "Invalid MediaPipe array"
    );
    // SAFETY: list contents are borrowed only while the parent result exists.
    Ok(unsafe { std::slice::from_raw_parts(list.data, list.n as usize) })
}
unsafe fn summarize(out: &Detection, w: f64, h: f64) -> Result<[f64; 4]> {
    let faces = unsafe { items(&out.faces, 10)? };
    let shapes = unsafe { items(&out.shapes, 10)? };
    let mut blink = false;
    let mut smile = 0.;
    let mut minimum = f64::INFINITY;
    for (i, face) in faces.iter().enumerate() {
        let points = unsafe { items(face, 1024)? };
        ensure!(points.len() >= 388, "Incomplete face mesh");
        let dist = |a: usize, b: usize| {
            ((points[a].x - points[b].x) as f64 * w).hypot((points[a].y - points[b].y) as f64 * h)
        };
        let ear = |[a, b, c, d, e, f]: [usize; 6]| {
            (dist(b, f) + dist(c, e)) / (2. * dist(a, d).max(1e-8))
        };
        let ratio = ear([33, 160, 158, 133, 153, 144]).min(ear([362, 385, 387, 263, 373, 380]));
        minimum = minimum.min(ratio);
        if let Some(values) = shapes.get(i) {
            for s in unsafe { items(values, 256)? } {
                if s.name.is_null() {
                    continue;
                }
                match unsafe { CStr::from_ptr(s.name) }.to_bytes() {
                    b"eyeBlinkLeft" | b"eyeBlinkRight" => blink |= s.score > 0.5,
                    b"mouthSmileLeft" | b"mouthSmileRight" => smile += s.score as f64 / 2.,
                    _ => {}
                }
            }
        } else {
            blink |= ratio < 0.2;
        }
    }
    Ok([
        faces.len() as f64,
        blink as u8 as f64,
        smile / faces.len().max(1) as f64,
        if minimum.is_finite() { minimum } else { -1. },
    ])
}
