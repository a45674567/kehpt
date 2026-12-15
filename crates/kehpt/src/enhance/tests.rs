use super::*;
use image::Rgb;

#[test]
fn geometry_and_model_contract_precede_allocation() -> Result<()> {
    assert_eq!(Task::Upscale.dimensions(8000, 6000)?, (16000, 12000));
    assert!(Task::Upscale.dimensions(8000, 6001).is_err());
    assert!(Task::Enhance.dimensions(0, 1).is_err());
    assert!(Task::Denoise.dimensions(u32::MAX, u32::MAX).is_err());
    for shape in [
        [1, 128, 128, 3],
        [1, 3, 0, 0],
        [1, 3, 128, 256],
        [1, 3, 1024, 1024],
        [2, 3, 128, 128],
    ] {
        assert!(Tiles::new(&shape).is_err());
    }
    assert_eq!(Tiles::new(&[-1, 3, -1, -1])?.side, DYNAMIC_SIDE);
    let fixed = Tiles::new(&[-1, 3, 128, 128])?;
    assert_eq!(fixed.stride, 80);
    assert_eq!(Task::Denoise.model_scale(128, &[1, 3, 128, 128])?, 1);
    assert_eq!(Task::Enhance.model_scale(128, &[1, 3, 512, 512])?, 4);
    assert_eq!(Task::Upscale.model_scale(128, &[1, 3, 256, 256])?, 2);
    assert!(Task::Denoise.model_scale(128, &[1, 3, 256, 256]).is_err());
    assert!(Task::Upscale.model_scale(128, &[1, 3, 128, 128]).is_err());
    assert!(Task::Enhance.model_scale(128, &[1, 3, 128, 127]).is_err());
    Ok(())
}

#[test]
fn reject_wrong_scale_corruption_and_non_finite_samples() -> Result<()> {
    for value in [f32::NAN, 2.0] {
        let bad = Rgb32FImage::from_pixel(1, 1, Rgb([value, 0., 1.]));
        let err = run(&bad, "enhance", None).unwrap_err();
        assert!(err.to_string().contains("SDR"));
    }
    let grid = Tiles::new(&[1, 3, 64, 64])?;
    let mut output = Rgb32FImage::new(1, 1);
    let mut tile = vec![0.5; 3 * 64 * 64];
    assert!(grid.blend(&mut output, (0, 0), 1, 2, &tile).is_err());
    for bad in [f32::NAN, f32::INFINITY, 255.] {
        tile[0] = bad;
        assert!(grid.blend(&mut output, (0, 0), 1, 1, &tile).is_err());
    }
    Ok(())
}

// Model-independent test double for a nearest-neighbour RGB model. Red and
// green vary separately so axis swaps, shifts and channel swaps are visible.
fn round_trip(width: u32, height: u32, native: usize, scale: u32) -> Result<()> {
    let source = Rgb32FImage::from_fn(width, height, |x, y| {
        Rgb([x as f32 / width as f32, y as f32 / height as f32, 0.87234])
    });
    let grid = Tiles::new(&[1, 3, 64, 64])?;
    let mut input = vec![0.; 3 * grid.side * grid.side];
    let side = grid.side * native;
    let mut tile = vec![0.; 3 * side * side];
    let mut output = Rgb32FImage::new(width * scale, height * scale);
    for row in 0..grid.count(height) {
        for col in 0..grid.count(width) {
            let origin = (col * grid.stride, row * grid.stride);
            grid.pack(&source, origin.0, origin.1, &mut input);
            for (i, value) in tile.iter_mut().enumerate() {
                *value = input[(i / side / native) * grid.side + i % side / native];
            }
            grid.blend(&mut output, origin, scale as usize, native, &tile)?;
        }
    }
    for (x, y, pixel) in output.enumerate_pixels() {
        let reference = source[(x / scale, y / scale)];
        for c in 0..3 {
            assert!((pixel[c] - reference[c]).abs() < 2e-6, "{x} {y} {c}");
        }
    }
    Ok(())
}

#[test]
fn overlaps_and_reflected_margins_preserve_full_frame_without_seams() -> Result<()> {
    assert_eq!(reflect(-2, 3), 2);
    assert_eq!(reflect(3, 3), 1);
    assert_eq!(reflect(-8, 1), 0);
    for (native, scale) in [(1, 1), (2, 2), (4, 2), (4, 1)] {
        for (w, h) in [(1, 1), (1, 80), (48, 48), (89, 51)] {
            round_trip(w, h, native, scale)?;
        }
    }
    Ok(())
}

#[test]
fn enhancement_reduction_averages_light_instead_of_encoded_values() -> Result<()> {
    let grid = Tiles::new(&[1, 3, 64, 64])?;
    let stripe: Vec<_> = (0..3 * 128 * 128).map(|i| (i % 2) as f32).collect();
    let mut result = Rgb32FImage::new(1, 1);
    grid.blend(&mut result, (0, 0), 1, 2, &stripe)?;
    assert_eq!(result[(0, 0)], Rgb([0.5; 3]));
    Ok(())
}

// Kept separate from the offline suite. This exercises the exact pinned model
// files from setup, without making any network requests or touching a project.
#[test]
#[ignore = "requires kehpt setup --enhance and ORT_DYLIB_PATH"]
fn restoration_models_reduce_seeded_flat_field_noise() -> Result<()> {
    let mut seed = 127_u32;
    let mut noisy = Rgb32FImage::new(69, 53);
    for sample in noisy.as_mut() {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        *sample = decode(0.35 + 0.3 * (seed >> 16) as f32 / 65535.);
    }
    let mse = |frame: &Rgb32FImage| {
        frame
            .as_raw()
            .iter()
            .map(|&v| (encode(v) - 0.5).powi(2))
            .sum::<f32>()
            / frame.as_raw().len() as f32
    };
    let baseline = mse(&noisy);
    for (mode, scale) in [("denoise", 1), ("enhance", 1), ("upscale", 2)] {
        let result = run(&noisy, mode, None)?;
        assert_eq!(result.dimensions(), (69 * scale, 53 * scale));
        assert!(
            mse(&result) < baseline,
            "{mode} did not improve the test field"
        );
    }
    Ok(())
}
