//! An explicitly selected input-device ICC for linear camera RGB. Keep the
//! original 16-bit camera samples through the colour transform. The sRGB
//! editing pipeline starts only after conversion.
use anyhow::{ensure, Context, Result};
use image::RgbImage;
use moxcms::{ColorProfile, DataColorSpace, Layout, ProfileClass, Transform16BitExecutor};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path, sync::Arc};

pub struct CameraProfile {
    pub sha256: String,
    transform: Arc<Transform16BitExecutor>,
}

impl CameraProfile {
    pub fn load(path: &Path) -> Result<Self> {
        const MAX: u64 = 4 * 1024 * 1024;
        ensure!(
            path.is_file() && !path.is_symlink(),
            "Choose a regular camera ICC file"
        );
        let mut bytes = Vec::new();
        File::open(path)?.take(MAX + 1).read_to_end(&mut bytes)?;
        ensure!(
            (132..=MAX as usize).contains(&bytes.len())
                && &bytes[36..40] == b"acsp"
                && u32::from_be_bytes(bytes[..4].try_into()?) as usize == bytes.len(),
            "Expected a complete ICC profile up to 4 MiB"
        );
        ensure!(
            &bytes[12..20] == b"scnrRGB ",
            "Choose an RGB input-device ICC made for linear camera data"
        );
        let source = ColorProfile::new_from_slice(&bytes).context("Invalid camera ICC")?;
        ensure!(
            source.profile_class == ProfileClass::InputDevice
                && source.color_space == DataColorSpace::Rgb,
            "Unsupported ICC device or colour space"
        );
        let transform = source
            .create_transform_16bit(
                Layout::Rgb,
                &ColorProfile::new_srgb(),
                Layout::Rgb,
                Default::default(),
            )
            .context("Cannot convert this camera ICC to sRGB")?;
        Ok(Self {
            transform,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        })
    }

    pub(super) fn convert(&self, w: u32, h: u32, data: &[u8]) -> Result<RgbImage> {
        ensure!(
            data.len() == 6 * w as usize * h as usize,
            "Invalid camera RGB buffer"
        );
        const CHANNELS: usize = 4096 * 3;
        let mut input = vec![0u16; CHANNELS];
        let mut output = vec![0u16; CHANNELS];
        let mut rgb = RgbImage::new(w, h);
        for (raw, out) in data
            .chunks(CHANNELS * 2)
            .zip(rgb.as_mut().chunks_mut(CHANNELS))
        {
            for (pair, v) in raw.as_chunks::<2>().0.iter().zip(&mut input) {
                *v = u16::from_ne_bytes(*pair);
            }
            let n = out.len();
            self.transform.transform(&input[..n], &mut output[..n])?;
            for (v, s) in out.iter_mut().zip(&output) {
                *v = ((u32::from(*s) + 128) / 257) as u8;
            }
        }
        Ok(rgb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_rgb_icc_encodes_linear_samples_and_rejects_other_devices() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.icc");
        let mut p = ColorProfile::new_srgb();
        std::fs::write(&path, p.encode().unwrap()).unwrap();
        assert!(CameraProfile::load(&path).is_err());
        p.profile_class = ProfileClass::InputDevice;
        p.cicp = None; // Remove the sRGB transfer tag before setting a linear curve.
        p.red_trc = Some(moxcms::curve_from_gamma(1.));
        p.green_trc = p.red_trc.clone();
        p.blue_trc = p.red_trc.clone();
        let mut encoded = p.encode().unwrap();
        std::fs::write(&path, &encoded).unwrap();
        let profile = CameraProfile::load(&path).unwrap();
        let pixel = [0u16, 32768, 65535].map(u16::to_ne_bytes).concat();
        let image = profile.convert(4100, 1, &pixel.repeat(4100)).unwrap();
        for p in image.pixels() {
            assert!(p[0] < 3 && p[1].abs_diff(188) < 2 && p[2] > 253, "{p:?}");
        }
        encoded.pop();
        std::fs::write(&path, encoded).unwrap();
        assert!(CameraProfile::load(&path).is_err());
    }
}
