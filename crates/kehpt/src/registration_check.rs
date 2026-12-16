//! Independent local checks in the overlap. These counts are diagnostic,
//! not a calibrated estimate of alignment accuracy or scene motion.
use anyhow::Result;
use image::Rgb32FImage;
use serde_json::{json, Value};

fn patch(im: &Rgb32FImage, x: i32, y: i32) -> Option<[f32; 49]> {
    if x < 3 || y < 3 || x + 3 >= im.width() as i32 || y + 3 >= im.height() as i32 {
        return None;
    }
    let mut p = std::array::from_fn(|i| {
        let [r, g, b] = im[((x + i as i32 % 7 - 3) as u32, (y + i as i32 / 7 - 3) as u32)].0;
        0.2126 * r + 0.7152 * g + 0.0722 * b
    });
    let mean = p.iter().sum::<f32>() / 49.;
    for v in &mut p {
        *v -= mean;
    }
    let norm = p.iter().map(|v| v * v).sum::<f32>().sqrt();
    (norm > 0.01).then(|| p.map(|v| v / norm))
}

pub(crate) fn inspect(
    a: &Rgb32FImage,
    b: &Rgb32FImage,
    (dx, dy): (i32, i32),
    frame: usize,
    map: impl Fn(u32, u32) -> Option<(i32, i32)>,
) -> Result<Value> {
    let centre = |n: u32, d: i32, i: i32| {
        (-d).max(0) + ((n as i64 - i64::from(d.abs())) * (2 * i + 1) as i64 / 16) as i32
    };
    let (mut aligned, mut shifted, mut weak) = (0, 0, 0);
    for j in 0..8 {
        crate::studio::check_cancel()?;
        for i in 0..8 {
            let x = centre(a.width(), dx, i);
            let y = centre(a.height(), dy, j);
            let Some(left) = patch(a, x, y) else { continue };
            let Some((u, v)) = map(x as u32, y as u32) else {
                continue;
            };
            let mut best = (-2., 0, 0);
            let mut zero = -2.;
            for oy in -2..=2 {
                for ox in -2..=2 {
                    let Some(right) = patch(b, u + ox, v + oy) else {
                        continue;
                    };
                    let score = left.iter().zip(right).map(|(l, r)| l * r).sum::<f32>();
                    if ox == 0 && oy == 0 {
                        zero = score;
                    }
                    if score > best.0 {
                        best = (score, ox, oy);
                    }
                }
            }
            if best.0 < 0.75 || zero < -1.5 {
                weak += 1;
            } else if best.0 - zero > 0.08 && (best.1 != 0 || best.2 != 0) {
                shifted += 1;
            } else {
                aligned += 1;
            }
        }
    }
    let warning = if aligned + shifted < 8 {
        Some("Too little shared detail to verify alignment")
    } else if shifted + weak > aligned / 2 {
        Some("Check alignment across the frame")
    } else if shifted + weak > 0 {
        Some("Check for local motion")
    } else {
        None
    };
    Ok(
        json!({"frame":frame,"offset":[dx,dy],"aligned":aligned,"shifted":shifted,"weak":weak,"warning":warning}),
    )
}

#[test]
fn detects_local_displacement_under_exposure_change() -> Result<()> {
    use image::Rgb;
    let a = Rgb32FImage::from_fn(160, 128, |x, y| {
        Rgb([((x * y + 29 * x + 37 * y) % 107) as f32 / 120.; 3])
    });
    let b = Rgb32FImage::from_fn(160, 128, |x, y| {
        Rgb([a[(x.saturating_sub(2), y)][0] * 0.5; 3])
    });
    for dx in [0, 2] {
        let v = inspect(&a, &b, (dx, 0), 2, |x, y| Some((x as i32 + dx, y as i32)))?;
        assert_eq!(v["warning"].is_null(), dx == 2);
    }
    Ok(())
}
