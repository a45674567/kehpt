//! Assemble the macOS icon set from the same peregrine used in the Linux and
//! Windows packages. The menu uses a separate monochrome AppKit template.
use image::{imageops, RgbaImage};
use std::{
    error::Error,
    path::{Path, PathBuf},
};

fn assets() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/app-icon"))
}

fn artwork() -> image::ImageResult<RgbaImage> {
    let png = include_bytes!("../assets/app-icon/kehpt-1024.png");
    // The desktop tile already runs to its edges. Only AppKit gets an inset.
    Ok(image::load_from_memory(png)?.into_rgba8())
}

fn tile(source: &RgbaImage, size: u32) -> RgbaImage {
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
    for (size, suffix) in [(18, ""), (36, "@2x")] {
        std::fs::copy(
            assets().join(format!("kehpt-symbolic-{size}.png")),
            resources.join(format!("KehptMenuTemplate{suffix}.png")),
        )?;
    }
    let art = artwork()?;
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let edge = size * scale;
            let small;
            let source = if edge <= 32 {
                small = image::open(assets().join(format!("kehpt-{edge}.png")))?.into_rgba8();
                &small
            } else {
                &art
            };
            let image = tile(source, edge);
            image.save(dir.join(format!("icon_{size}x{size}{suffix}.png")))?;
        }
    }
    Ok(())
}

#[test]
fn mac_tile_has_standard_safe_area() {
    let art = artwork().unwrap();
    let icon = tile(&art, 1024);
    for x in 0..1024 {
        let expected = if (100..924).contains(&x) { 255 } else { 0 };
        assert_eq!(icon[(x, 512)][3], expected);
    }
}

#[test]
fn windows_icon_contains_the_same_png_renditions_as_linux() {
    let ico = include_bytes!("../assets/app-icon/kehpt.ico");
    assert_eq!(&ico[..6], &[0, 0, 1, 0, 7, 0]);
    for (index, size) in [16, 24, 32, 48, 64, 128, 256].into_iter().enumerate() {
        let pos = 6 + 16 * index;
        let field = |offset: usize| {
            u32::from_le_bytes(ico[pos + offset..pos + offset + 4].try_into().unwrap()) as usize
        };
        let png = std::fs::read(assets().join(format!("kehpt-{size}.png"))).unwrap();
        assert_eq!(ico[pos] as usize, size % 256);
        assert_eq!(&ico[field(12)..field(12) + field(8)], png);
    }
}

#[test]
fn menu_template_uses_transparency_and_one_ink() {
    for size in [18, 36] {
        let png = image::open(assets().join(format!("kehpt-symbolic-{size}.png")))
            .unwrap()
            .into_rgba8();
        assert_eq!(png.dimensions(), (size, size));
        assert!(png.pixels().any(|p| p[3] == 0));
        assert!(png.pixels().any(|p| p[3] == 255));
        assert!(png.pixels().all(|p| p[3] == 0 || p.0[..3] == [0, 0, 0]));
    }
}

#[test]
fn launcher_tiles_have_the_expected_size_and_transparency() {
    for size in [16, 24, 32, 48, 64, 128, 256, 512, 1024] {
        let tile = image::open(assets().join(format!("kehpt-{size}.png")))
            .unwrap()
            .into_rgba8();
        assert_eq!(tile.dimensions(), (size, size));
        assert_eq!(tile[(size / 2, size / 2)][3], 255);
        assert!(tile[(0, 0)][3] < 32);
    }
}
