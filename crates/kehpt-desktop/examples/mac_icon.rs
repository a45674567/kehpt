//! Packaging tool. Keep the brand artwork full bleed on Linux and Windows.
//! AppKit expects the rounded square inset on a transparent 1024-point grid.
use image::{imageops, RgbaImage};
use std::{error::Error, path::PathBuf};

fn tile(source: &RgbaImage, size: u32) -> RgbaImage {
    // Round symmetric insets to physical pixels, even for the 16 px Finder icon.
    let inset = (size * 100 + 512) / 1024;
    let side = size - 2 * inset;
    let art = imageops::resize(source, side, side, imageops::FilterType::Lanczos3);
    let mut canvas = RgbaImage::new(size, size);
    imageops::replace(&mut canvas, &art, inset.into(), inset.into());
    canvas
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(std::env::args_os().nth(1).ok_or("Missing iconset path")?);
    let resources = PathBuf::from(std::env::args_os().nth(2).ok_or("Missing resources path")?);
    let mark = image::open("tools/desktop/icons/Mark-Black.png")?.into_rgba8();
    for (size, suffix) in [(18, ""), (36, "@2x")] {
        let icon = imageops::resize(&mark, size, size, imageops::FilterType::Lanczos3);
        icon.save(resources.join(format!("KehptMenuTemplate{suffix}.png")))?;
    }
    let art = image::open("tools/desktop/icons/App-Primary-1024.png")?.into_rgba8();
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let image = tile(&art, size * scale);
            image.save(dir.join(format!("icon_{size}x{size}{suffix}.png")))?;
        }
    }
    Ok(())
}

#[test]
fn mac_tile_has_standard_safe_area() {
    let art = RgbaImage::from_pixel(16, 16, image::Rgba([255, 229, 105, 255]));
    let icon = tile(&art, 1024);
    for x in 0..1024 {
        let expected = if (100..924).contains(&x) { 255 } else { 0 };
        assert_eq!(icon[(x, 512)][3], expected);
        assert_eq!(icon[(512, x)][3], expected);
    }
}
