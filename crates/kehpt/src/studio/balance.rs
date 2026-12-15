//! Estimate a neutral correction in the oriented linear source. Sampling before
//! preview resizing and cropping keeps the white point fixed across renders.
use anyhow::{ensure, Result};
use image::Rgb32FImage;

pub(super) fn sample(image: &Rgb32FImage, x: f32, y: f32) -> Result<[f32; 3]> {
    let bounds = |percent: f32, length: u32| {
        let centre = ((percent * 0.01 * length as f32) as u32).min(length - 1);
        centre.saturating_sub(4)..(centre + 5).min(length)
    };
    let mut channels = [[0_f32; 81]; 3];
    let mut total = 0;
    let mut valid = 0;
    for row in bounds(y, image.height()) {
        for col in bounds(x, image.width()) {
            total += 1;
            let pixel = image.get_pixel(col, row).0;
            if pixel.iter().all(|v| (0.005..0.98).contains(v)) {
                for k in 0..3 {
                    channels[k][valid] = pixel[k];
                }
                valid += 1;
            }
        }
    }
    ensure!(
        valid * 2 > total && valid >= 9,
        "Choose a midtone grey area away from shadows and clipped highlights."
    );
    let median = channels.map(|mut values| {
        values[..valid].sort_unstable_by(f32::total_cmp);
        values[valid / 2]
    });
    // Keep the sampled patch's linear sRGB luminance unchanged.
    let luminance = median[0] * 0.2126 + median[1] * 0.7152 + median[2] * 0.0722;
    let gains = median.map(|v| luminance / v);
    ensure!(
        gains.iter().all(|v| (0.25..=4.).contains(v)),
        "This area has a strong colour. Choose a neutral grey surface."
    );
    Ok(gains)
}
