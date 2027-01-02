//! A transient preview when the camera supplied no usable JPEG. LibRaw
//! remains authoritative for framing, editing, cached pixels and export.
use super::RawFrame;
use flashraw::{
    CorruptionPolicy, DecodeOptions, Demosaic, FlashRaw, FrameSource, Limits, OutputFormat,
    RawPixelData,
};
use image::{DynamicImage, RgbImage, RgbaImage};
use std::{fs::File, io::Read, path::Path};

const FILE_LIMIT: u64 = 192 << 20;

pub(super) fn preview(path: &Path, reference: &RawFrame) -> Option<RgbImage> {
    // Avoid mappings of originals that could be truncated or disconnected.
    let file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if !(1..=FILE_LIMIT).contains(&len) {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(len as usize).ok()?;
    file.take(len).read_to_end(&mut data).ok()?;
    if data.len() as u64 != len {
        return None;
    }
    decode(data, reference)
}

fn decode(data: Vec<u8>, reference: &RawFrame) -> Option<RgbImage> {
    let limits = Limits::default()
        .with_max_samples(80_000_000)
        .with_max_dimension(16_000);
    let raw = FlashRaw::open_with(data, limits).ok()?;
    let info = raw.frame_info();
    let area = info.active_area;
    // Reject uncertain framing before touching the sensor payload. Never
    // expose masked sensor borders, an inset crop or a different orientation.
    if reference.area != [0., 0., 1., 1.]
        || info.crop != area
        || info.orientation.exif() != u32::from(reference.exif)
        || info.pixel_aspect != 1.
        || info.cpp != 1
        || !info.cfa.as_ref()?.is_bayer()
        || area.width.min(area.height) == 0
        || area.width.max(area.height) < 512
        || (f64::from(area.width) / f64::from(area.height) / reference.aspect - 1.).abs() > 0.002
    {
        return None;
    }
    limits.check_dims(info.width, info.height, 1).ok()?;
    let image = raw
        .decode(DecodeOptions {
            output: OutputFormat::Rgba8,
            demosaic: Demosaic::HalfSize,
            corruption_policy: CorruptionPolicy::Strict,
            preview_fallback: false,
            crop: true,
            limits,
            ..Default::default()
        })
        .ok()?;
    let (w, h) = (image.width(), image.height());
    let (x, y) = if info.orientation.swaps_dimensions() {
        (area.height, area.width)
    } else {
        (area.width, area.height)
    };
    if image.source != FrameSource::Sensor
        || !image.warnings().is_empty()
        || (w * 2).abs_diff(x) > 1
        || (h * 2).abs_diff(y) > 1
    {
        return None;
    }
    let RawPixelData::U8(bytes) = image.data else {
        return None;
    };
    let mut display = DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, bytes)?);
    if w.max(h) > 800 {
        display = display.thumbnail(800, 800);
    }
    Some(display.into_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;
    mod dng {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../test_data/image/dng.rs"
        ));
    }

    #[test]
    fn only_complete_sensor_data_with_matching_orientation_and_framing_is_shown() {
        let make = |exif| RawFrame {
            aspect: 4. / 3.,
            exif,
            area: [0., 0., 1., 1.],
        };
        let data = dng::bayer::<640, 480>(6, false, |x, y| (x * 4 + y) as u16);
        let result = decode(data.clone(), &make(6)).unwrap();
        assert_eq!(result.dimensions(), (240, 320));
        assert!(decode(data.clone(), &make(8)).is_none());
        let mut wrong = make(6);
        wrong.aspect = 1.;
        assert!(decode(data.clone(), &wrong).is_none());
        let mut inset = make(6);
        inset.area[0] = 0.2;
        assert!(decode(data.clone(), &inset).is_none());
        assert!(decode(data[..data.len() / 2].to_vec(), &make(6)).is_none());
        assert!(decode(dng::test_negative(), &make(1)).is_none());
        assert!(decode(dng::framed_negative(1, true), &make(1)).is_none());
        assert!(decode(vec![0; 1024], &make(1)).is_none());
    }

    #[test]
    fn preview_is_bounded_and_large_files_are_skipped_before_reading() {
        let info = RawFrame {
            aspect: 4. / 3.,
            exif: 1,
            area: [0., 0., 1., 1.],
        };
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(FILE_LIMIT + 1).unwrap();
        assert!(preview(file.path(), &info).is_none());
        let data = dng::bayer::<1728, 1296>(1, false, |x, y| (x + y) as u16);
        assert_eq!(decode(data, &info).unwrap().dimensions(), (800, 600));
    }
}
