use super::*;
use image::{imageops, Rgb};

fn merge(images: &[Rgb32FImage], mode: &str, ev: &[f32]) -> anyhow::Result<Rgb32FImage> {
    super::merge(images, mode, ev, false, &mut vec![])
}
fn tripod(images: &[Rgb32FImage], mode: &str, ev: &[f32]) -> anyhow::Result<Rgb32FImage> {
    super::merge(images, mode, ev, true, &mut vec![])
}
#[test]
fn no_texture_is_not_confirmed_zero() {
    let a = solid([0.5; 3]);
    let p = align::Pyramid::new(&a);
    assert_eq!(p.offset(&p), None);
    assert!(merge(&[a.clone(), a], "fusion", &[]).is_err());
    let b = focus_chart((0., 0.), 1., None);
    let p = align::Pyramid::new(&b);
    assert_eq!(p.offset(&p), Some((0, 0)));
}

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
    let merged = tripod(&frames, "hdr", &[-2., 0., 2.]).unwrap();
    close(merged.get_pixel(10, 10).0, scene);
    // No middle exposure. EV 0 still describes the requested radiance scale.
    let extremes = [frames[0].clone(), frames[2].clone()];
    close(
        tripod(&extremes, "hdr", &[-2., 2.])
            .unwrap()
            .get_pixel(0, 0)
            .0,
        scene,
    );
}

#[test]
fn black_and_fully_clipped_samples_have_stable_bounds() {
    let merged = tripod(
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
        Some((7, -5))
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
        let merged = tripod(&frames, mode, &[]).unwrap();
        close(merged.get_pixel(6, 10).0, [0.2; 3]);
    }
    let brighter = Rgb32FImage::from_fn(32, 24, |x, y| expose(frames[1].get_pixel(x, y).0, 2.));
    let merged = tripod(&[frames[0].clone(), brighter], "hdr", &[0., 1.]).unwrap();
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
    let merged = tripod(&[frame(true), frame(false)], "focus", &[]).unwrap();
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
    let estimated = tripod(&frames, "fusion", &[]).unwrap();
    let explicit = tripod(&frames, "fusion", &[0., 2.]).unwrap();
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

// Sample an analytic texture in two focus planes. A Gaussian point spread
// attenuates each spatial frequency by exp(-variance * frequency² / 2).
fn focus_chart(shift: (f32, f32), magnification: f32, soft_left: Option<bool>) -> Rgb32FImage {
    Rgb32FImage::from_fn(321, 241, |x, y| {
        let x = (x as f32 - 160. - shift.0) / magnification + 160.;
        let y = (y as f32 - 120. - shift.1) / magnification + 120.;
        let variance = if soft_left == Some(x < 160.) {
            3.0_f32
        } else {
            0.
        };
        let attenuation = |a: f32, b: f32| (-0.5 * variance * (a * a + b * b)).exp();
        let value = 0.5
            + 0.12 * (0.257 * x + 0.14 * y).sin() * attenuation(0.257, 0.14)
            + 0.135 * (0.11 * x - 0.39 * y).cos() * attenuation(0.11, 0.39)
            + 0.11 * (0.51 * x + 0.091 * y).sin() * attenuation(0.51, 0.091)
            + 0.085 * (0.27 * x + 0.31 * y).cos() * attenuation(0.27, 0.31);
        Rgb([value; 3])
    })
}

fn breathing(a: &Rgb32FImage, b: &Rgb32FImage) -> Option<align::Warp> {
    let reference = align::Pyramid::new(a);
    let target = align::Pyramid::new(b);
    reference
        .breathing(&target, reference.offset(&target).unwrap_or_default())
        .unwrap()
}

#[test]
fn focus_fits_translation_and_both_directions_of_breathing() {
    let a = focus_chart((0., 0.), 1., Some(true));
    for (shift, scale) in [((6.4, -2.1), 1.023), ((-4., 3.), 0.975)] {
        let b = focus_chart(shift, scale, Some(false));
        let fit = breathing(&a, &b).expect("supported by both focus planes");
        for (x, y) in [(24, 24), (160, 120), (296, 216)] {
            let (u, v) = fit.map(&a, x, y).unwrap();
            let tx = (x as f32 - 160.) * scale + 160. + shift.0;
            let ty = (y as f32 - 120.) * scale + 120. + shift.1;
            assert!((u - tx).hypot(v - ty) < 0.25, "{fit:?} at {x}, {y}");
        }
    }
}

#[test]
fn breathing_compensated_stack_recovers_detail_without_warping_borders() {
    let a = focus_chart((0., 0.), 1., Some(true));
    let b = focus_chart((5., -3.), 1.021, Some(false));
    let truth = focus_chart((0., 0.), 1., None);
    let mut checks = vec![];
    let merged = super::merge(&[a.clone(), b], "focus", &[], false, &mut checks).unwrap();
    let warp = &checks[0]["breathing"];
    assert_eq!(checks[0]["reference_frame"], 1);
    assert!((warp["delta"].as_f64().unwrap() - 0.021).abs() < 0.003);
    assert!((warp["dx"].as_f64().unwrap() - 5.).abs() < 0.5);
    assert!((warp["dy"].as_f64().unwrap() + 3.).abs() < 0.5);
    let error = |image: &Rgb32FImage| {
        image
            .enumerate_pixels()
            .filter(|(x, y, _)| (20..140).contains(x) && (20..220).contains(y))
            .map(|(x, y, p)| (p[0] - truth.get_pixel(x, y)[0]).abs())
            .sum::<f32>()
    };
    assert!(error(&merged) < 0.65 * error(&a));
    for (x, y) in [(0, 0), (319, 100), (320, 240)] {
        assert_eq!(merged.get_pixel(x, y), a.get_pixel(x, y));
    }
}

#[test]
fn focus_avoids_resampling_identity_plain_translation_and_uncertain_scale() {
    let a = focus_chart((0., 0.), 1., None);
    assert!(breathing(&a, &a).is_none());
    assert_eq!(merge(&[a.clone(), a.clone()], "focus", &[]).unwrap(), a);
    for b in [
        focus_chart((8., 0.), 1., None),
        focus_chart((5., -3.), 1.05, None),
    ] {
        assert!(breathing(&a, &b).is_none());
    }
    let mut flat = Rgb32FImage::from_pixel(321, 241, Rgb([0.4; 3]));
    let mut other = flat.clone();
    let scaled = focus_chart((0., 0.), 1.025, None);
    // A moving, detailed subject in one corner is not a lens scale change.
    for y in 0..120 {
        for x in 0..160 {
            flat.put_pixel(x, y, *a.get_pixel(x, y));
            other.put_pixel(x, y, *scaled.get_pixel(x, y));
        }
    }
    assert!(breathing(&flat, &other).is_none());
}

#[test]
fn faint_motion_fringes_at_tile_seams_follow_the_reference() {
    let still = Rgb32FImage::from_pixel(260, 32, Rgb([0.2; 3]));
    let mut moving = Rgb32FImage::from_pixel(260, 32, Rgb([0.4; 3]));
    // Points at 127 and 129 pass the ordinary sensor-noise threshold.
    // Their shared neighbour is a clearly moving object.
    for x in [127, 129] {
        moving.put_pixel(x, 12, Rgb([0.45; 3]));
    }
    moving.put_pixel(128, 12, Rgb([0.95; 3]));
    let frames = [still, moving];
    for mode in ["hdr", "fusion"] {
        let result = tripod(&frames, mode, &[0., 1.]).unwrap();
        for x in 127..=129 {
            close(result.get_pixel(x, 12).0, [0.2; 3]);
        }
    }
}
