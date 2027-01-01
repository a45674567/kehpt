use super::*;
use image::Rgb;

// A reproducible, non-repeating field. Adjacent crops have independent
// exposure, and no landmarks or offsets are passed to the registration code.
fn scene(x: u32, y: u32) -> [f32; 3] {
    let mut n = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
    let [a, b, c, _] = (n ^ (n >> 16)).to_le_bytes();
    [a, b, c].map(|v| 0.08 + f32::from(v) / 500.0)
}

fn crop(w: u32, h: u32, left: u32, top: u32, exposure: f32) -> Rgb32FImage {
    Rgb32FImage::from_fn(w, h, |x, y| {
        Rgb(scene(left + x, top + y).map(|c| c * exposure))
    })
}

fn check_render(image: &Rgb32FImage, left: u32, top: u32) {
    for (x, y, p) in image.enumerate_pixels() {
        for (actual, expected) in p.0.iter().zip(scene(left + x, top + y)) {
            assert!((actual - expected).abs() < 0.00001, "Mismatch at {x}, {y}");
        }
    }
}

#[test]
fn registers_odd_offsets_matches_exposure_and_crops_vertical_drift() -> Result<()> {
    let inputs = [
        crop(321, 149, 0, 3, 1.0),
        crop(321, 149, 177, 8, 0.5),
        crop(321, 149, 365, 0, 1.5),
    ];
    let result = stitch(&inputs)?;
    assert_eq!(result.dimensions(), (686, 141));
    check_render(&result, 0, 8);
    Ok(())
}

#[test]
fn reverse_sweep_preserves_orientation_and_normalises_triple_overlap() -> Result<()> {
    let inputs = [
        crop(92, 45, 51, 1, 1.0),
        crop(92, 45, 26, 0, 1.5),
        crop(92, 45, 0, 3, 0.75),
    ];
    let result = stitch(&inputs)?;
    assert_eq!(result.dimensions(), (143, 42));
    check_render(&result, 0, 3);
    Ok(())
}

#[test]
fn motion_marks_land_in_the_last_overlap_of_a_reverse_sweep() -> Result<()> {
    let mut last = crop(160, 112, 0, 5, 1.);
    // Only the last pair sees this object, moving two pixels horizontally.
    for y in 28..74 {
        for x in 109..140 {
            last.put_pixel(x, y, Rgb(scene(x + 2, y + 5)));
        }
    }
    let frames = [crop(160, 112, 160, 8, 1.), crop(160, 112, 80, 0, 1.), last];
    let mut checks = Vec::new();
    let output = super::stitch(&frames, &mut checks)?;
    assert_eq!(output.dimensions(), (320, 104));
    crate::registration_check::project(&mut checks, output.dimensions(), true);
    assert_eq!(checks[0]["marks"], serde_json::json!([]));
    let marks = checks[1]["marks"].as_array().unwrap();
    assert!(marks.iter().any(|m| m["kind"] == "shifted"));
    for mark in marks {
        let x = mark["x"].as_f64().unwrap() * 320.;
        let y = mark["y"].as_f64().unwrap() * 104.;
        // The crop removes eight rows from the scene. Allow the 7×7
        // matching patch to straddle an edge of the moving area.
        assert!(
            (104.0..145.).contains(&x) && (20.0..76.).contains(&y),
            "{mark}"
        );
    }
    Ok(())
}

#[test]
fn feathering_blends_a_residual_colour_difference_over_the_overlap() -> Result<()> {
    let a = crop(80, 40, 0, 0, 1.0);
    let mut b = crop(80, 40, 40, 0, 1.0);
    // Constant luminance, different chromaticity after exposure matching.
    for p in b.pixels_mut() {
        p[1] -= 0.03 * 0.0722 / 0.7152;
        p[2] += 0.03;
    }
    let image = stitch(&[a, b])?;
    let residual = |x| image.get_pixel(x, 10)[2] - scene(x, 10)[2];
    assert!(residual(40).abs() < 0.0001);
    assert!((residual(60) - 0.015).abs() < 0.001);
    assert!((residual(79) - 0.03).abs() < 0.0001);
    for x in 41..80 {
        assert!(residual(x) > residual(x - 1));
    }
    Ok(())
}

#[test]
fn rejects_flat_repetitive_unrelated_and_duplicate_frames() {
    let flat = Rgb32FImage::from_pixel(64, 32, Rgb([0.5; 3]));
    assert!(stitch(&[flat.clone(), flat]).is_err());
    let tiled = |offset: u32| Rgb32FImage::from_fn(64, 32, |x, y| Rgb(scene((offset + x) % 8, y)));
    assert!(stitch(&[tiled(0), tiled(3)]).is_err());
    let a = crop(64, 32, 0, 0, 1.0);
    assert!(stitch(&[a.clone(), a.clone()]).is_err());
    assert!(stitch(&[a, crop(64, 32, 100, 0, 1.0)]).is_err());
}

#[test]
fn rejects_changed_direction_mismatched_size_and_bad_samples() {
    let a = crop(64, 32, 0, 0, 1.0);
    let mut b = crop(64, 32, 32, 0, 1.0);
    assert!(stitch(&[]).is_err());
    assert!(stitch(std::slice::from_ref(&a)).is_err());
    assert!(stitch(&[a.clone(), crop(64, 33, 32, 0, 1.0)]).is_err());
    let error = stitch(&[a.clone(), b.clone(), a.clone()]).unwrap_err();
    assert!(error.to_string().contains("direction"));
    b.get_pixel_mut(2, 2)[0] = f32::NAN;
    assert!(stitch(&[a, b]).is_err());
}

#[test]
fn small_local_outliers_do_not_change_the_gain_or_clip_highlights() -> Result<()> {
    let a = crop(80, 40, 0, 0, 1.0);
    let mut b = crop(80, 40, 50, 0, 0.5);
    for y in 10..15 {
        for x in 10..15 {
            b.put_pixel(x, y, Rgb([0.3; 3]));
        }
    }
    b.put_pixel(79, 39, Rgb([0.75; 3]));
    let image = stitch(&[a, b])?;
    assert_eq!(image.dimensions(), (130, 40));
    assert_eq!(image.get_pixel(129, 39).0, [1.5; 3]);
    Ok(())
}

#[test]
fn exact_overlaps_need_no_exposure_correction_even_without_midtones() -> Result<()> {
    let binary = |offset: u32| {
        Rgb32FImage::from_fn(64, 32, |x, y| {
            let level = if scene(x + offset, y)[0] > 0.3 {
                1.0
            } else {
                0.0
            };
            Rgb([level; 3])
        })
    };
    let image = stitch(&[binary(0), binary(40)])?;
    assert_eq!(image.dimensions(), (104, 32));
    Ok(())
}

#[test]
fn downward_sweep_matches_exposures_and_crops_to_common_columns() -> Result<()> {
    let inputs = [
        crop(97, 201, 4, 0, 1.0),
        crop(97, 201, 10, 111, 0.75),
        crop(97, 201, 0, 237, 1.5),
    ];
    let result = stitch(&inputs)?;
    assert_eq!(result.dimensions(), (87, 438));
    check_render(&result, 10, 0);
    Ok(())
}

#[test]
fn upward_sweep_keeps_orientation_and_normalises_triple_overlap() -> Result<()> {
    let inputs = [
        crop(45, 92, 1, 51, 1.0),
        crop(45, 92, 0, 26, 1.5),
        crop(45, 92, 3, 0, 0.75),
    ];
    let mut checks = vec![];
    let result = super::stitch(&inputs, &mut checks)?;
    assert_eq!(checks[0]["axis"], "vertical");
    assert_eq!(checks[0]["reference_origin"], serde_json::json!([-2, 51]));
    assert_eq!(checks[0]["output_origin"], serde_json::json!([-3, 26]));
    assert_eq!(checks[1]["reference_frame"], 2);
    assert_eq!(checks[1]["reference_origin"], checks[0]["output_origin"]);
    assert_eq!(checks[1]["output_origin"], serde_json::json!([0, 0]));
    assert!((checks[1]["gain"].as_f64().unwrap() - 1. / 0.75).abs() < 0.0001);
    assert_eq!(result.dimensions(), (42, 143));
    check_render(&result, 3, 0);
    Ok(())
}

#[test]
fn vertical_blend_feathers_across_rows_at_minimum_overlap() -> Result<()> {
    let a = crop(64, 60, 0, 0, 1.0);
    let mut b = crop(64, 60, 0, 48, 1.0);
    for p in b.pixels_mut() {
        p[1] -= 0.03 * 0.0722 / 0.7152;
        p[2] += 0.03;
    }
    let result = stitch(&[a, b])?;
    assert_eq!(result.dimensions(), (64, 108));
    let residual = |y| result.get_pixel(10, y)[2] - scene(10, y)[2];
    assert!(residual(48) < 0.001);
    assert!(residual(59) > 0.029);
    for y in 49..60 {
        assert!(residual(y) > residual(y - 1));
    }
    Ok(())
}

#[test]
fn rejects_reversals_axis_changes_and_ambiguous_diagonals() {
    let frame = |x, y| crop(40, 40, x, y, 1.0);
    for inputs in [
        [frame(0, 0), frame(0, 24), frame(0, 12)],
        [frame(0, 0), frame(0, 24), frame(24, 24)],
        [frame(0, 0), frame(24, 0), frame(24, 24)],
    ] {
        let error = stitch(&inputs).unwrap_err();
        assert!(error.to_string().contains("direction"), "{error:#}");
    }
    let error = stitch(&[frame(0, 0), frame(5, 5)]).unwrap_err();
    assert!(error.to_string().contains("direction"), "{error:#}");
}

#[test]
fn rejects_excessive_lateral_drift_over_a_long_vertical_sequence() {
    let inputs: Vec<_> = (0..5).map(|i| crop(40, 32, i * 6, i * 16, 1.0)).collect();
    let error = stitch(&inputs).unwrap_err();
    assert!(error.to_string().contains("drift"), "{error:#}");
}

fn stitch(images: &[Rgb32FImage]) -> anyhow::Result<Rgb32FImage> {
    super::stitch(images, &mut vec![])
}
