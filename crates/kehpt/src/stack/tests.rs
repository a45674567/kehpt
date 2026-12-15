use super::*;
use image::{imageops, Rgb};

fn solid(rgb: Pixel) -> Rgb32FImage {
    Rgb32FImage::from_pixel(32, 24, Rgb(rgb))
}

fn expose(scene: Pixel, factor: f32) -> Rgb<f32> {
    Rgb(scene.map(|v| (v * factor).min(1.)))
}

fn close(a: Pixel, b: Pixel) {
    for (left, right) in a.into_iter().zip(b) {
        assert!((left - right).abs() < 0.0001, "{left} != {right}");
    }
}

#[test]
fn radiance_is_linear_and_channel_clipping_is_independent() {
    let scene = [2.4, 0.7, 0.04];
    let frames = [0.25, 1., 4.].map(|v| solid(expose(scene, v).0));
    let merged = merge(&frames, "hdr", &[-2., 0., 2.]).unwrap();
    close(merged.get_pixel(10, 10).0, scene);
    // No middle exposure. EV 0 still describes the requested radiance scale.
    let extremes = [frames[0].clone(), frames[2].clone()];
    close(
        merge(&extremes, "hdr", &[-2., 2.])
            .unwrap()
            .get_pixel(0, 0)
            .0,
        scene,
    );
}

#[test]
fn black_and_fully_clipped_samples_have_stable_bounds() {
    let merged = merge(
        &[solid([1., 0., 0.]), solid([1., 0., 0.01])],
        "hdr",
        &[-1., 1.],
    )
    .unwrap();
    close(merged.get_pixel(1, 1).0, [2., 0., 0.005]);
}

#[test]
fn registration_recovers_an_odd_translation_and_retains_borders() {
    let scene = |x: u32, y: u32| {
        let value = ((x / 7 * 11 + y / 5 * 19 + x / 7 * (y / 5) * 13) % 53) as f32 / 64. + 0.05;
        [value * 1.6, value, 0.4 * value]
    };
    let a = Rgb32FImage::from_fn(193, 137, |x, y| expose(scene(x, y), 1.));
    let b = Rgb32FImage::from_fn(193, 137, |x, y| {
        expose(scene(x.saturating_sub(7), y + 5), 0.5)
    });
    assert_eq!(
        align::Pyramid::new(&a).offset(&align::Pyramid::new(&b)),
        (7, -5)
    );
    let merged = merge(&[b, a.clone()], "hdr", &[-1., 0.]).unwrap();
    for (x, y, p) in merged.enumerate_pixels() {
        if x >= 186 || y < 5 {
            close(p.0, a.get_pixel(x, y).0);
        } else {
            close(p.0, scene(x, y));
        }
    }
}

#[test]
fn moving_subjects_do_not_paint_a_second_copy() {
    let background = solid([0.2; 3]);
    let mut moving = background.clone();
    for x in 5..15 {
        for y in 8..16 {
            moving.put_pixel(x, y, Rgb([0.95, 0.8, 0.25]));
        }
    }
    let frames = [background, moving];
    for mode in ["focus", "fusion"] {
        let merged = merge(&frames, mode, &[]).unwrap();
        close(merged.get_pixel(6, 10).0, [0.2; 3]);
    }
    let brighter = Rgb32FImage::from_fn(32, 24, |x, y| expose(frames[1].get_pixel(x, y).0, 2.));
    let merged = merge(&[frames[0].clone(), brighter], "hdr", &[0., 1.]).unwrap();
    close(merged.get_pixel(6, 10).0, [0.2; 3]);
}

#[test]
fn focus_recovers_detail_on_both_sides() {
    let frame = |left: bool| {
        Rgb32FImage::from_fn(80, 48, |x, y| {
            let v = if (x < 40) == left {
                if (x + y).is_multiple_of(2) {
                    0.9
                } else {
                    0.1
                }
            } else {
                0.5
            };
            Rgb([v; 3])
        })
    };
    let merged = merge(&[frame(true), frame(false)], "focus", &[]).unwrap();
    for x in [10, 60] {
        close(merged.get_pixel(x, 10).0, [0.9; 3]);
        close(merged.get_pixel(x, 11).0, [0.1; 3]);
    }
}

#[test]
fn fusion_balances_shadow_and_highlight_without_ev_metadata() {
    let frames = [1., 4.].map(|factor| {
        Rgb32FImage::from_fn(165, 64, |x, _| {
            expose([if x < 80 { 0.03 } else { 0.4 }; 3], factor)
        })
    });
    let result = merge(&frames, "fusion", &[]).unwrap();
    assert!((0.08..0.12).contains(&result.get_pixel(35, 25)[0]));
    assert!((0.39..0.42).contains(&result.get_pixel(120, 25)[0]));
    assert!(result.as_raw().iter().all(|v| (0.0..=1.0).contains(v)));
}

#[test]
fn fusion_excludes_clipped_channels_from_exposure_estimation() {
    let frames = [solid([0.4, 0.1, 0.1]), solid([1., 0.4, 0.4])];
    let estimated = merge(&frames, "fusion", &[]).unwrap();
    let explicit = merge(&frames, "fusion", &[0., 2.]).unwrap();
    close(estimated.get_pixel(0, 0).0, explicit.get_pixel(0, 0).0);
}

#[test]
fn fusion_is_independent_of_tile_boundaries() {
    let frames = [1., 2.].map(|factor| {
        Rgb32FImage::from_fn(221, 159, |x, y| {
            let value = ((x * 19 + 17 * y + x * y) % 103) as f32 / 130. + 0.03;
            expose([value; 3], factor)
        })
    });
    let crop = frames
        .each_ref()
        .map(|im| imageops::crop_imm(im, 32, 16, 180, 140).to_image());
    let a = merge(&frames, "fusion", &[0., 1.]).unwrap();
    let b = merge(&crop, "fusion", &[0., 1.]).unwrap();
    for x in 110..168 {
        for y in 96..139 {
            close(a.get_pixel(x, y).0, b.get_pixel(x - 32, y - 16).0);
        }
    }
}

#[test]
fn invalid_stacks_and_incompatible_scenes_are_rejected() {
    let a = solid([0.2; 3]);
    let pair = [a.clone(), a.clone()];
    assert!(merge(&[], "hdr", &[]).is_err());
    assert!(merge(&pair, "unknown", &[]).is_err());
    assert!(merge(&pair, "hdr", &[]).is_err());
    assert!(merge(&pair, "hdr", &[0., 0.]).is_err());
    assert!(merge(&pair, "fusion", &[f32::NAN, 1.]).is_err());
    assert!(merge(&[a.clone(), Rgb32FImage::new(8, 6)], "focus", &[]).is_err());
    assert!(merge(&[a.clone(), solid([0., f32::INFINITY, 0.])], "fusion", &[]).is_err());
    assert!(merge(&[a, solid([0.8, 0.1, 0.])], "focus", &[]).is_err());
}
