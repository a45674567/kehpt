#![forbid(unsafe_code)]
pub mod calibration;
pub mod colour;
pub mod dehaze;
pub mod focus;
pub mod frame_rate;
pub mod framing;
pub mod grading;
pub mod lightcraft;
pub mod linear;
pub mod noise;
pub mod panels;
pub mod playback;
pub mod points;
pub mod presence;
pub mod sharpen;

/// The desktop starts this deadline before sending its request. A second
/// decoder must not give up on sharing the same original sooner than that.
pub const PREVIEW_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

/// Linux preview transport. One request ID, two dimensions and packed RGB8.
/// Only the worker writes to this fixed-size, anonymous file.
#[cfg(target_os = "linux")]
pub const PREVIEW_SLOT_BYTES: u64 = 16 + 3 * 1600 * 1600;
