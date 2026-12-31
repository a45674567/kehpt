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
        let err = run_with_strength(&bad, "enhance", None, 1.0).unwrap_err();
        assert!(err.to_string().contains("SDR"));
    }
    let grid = Tiles::new(&[1, 3, 64, 64])?;
    let mut output = Rgb32FImage::new(1, 1);
    let mut tile = vec![0.5; 3 * 64 * 64];
    assert!(grid
        .blend(&mut output, (0, 0), Window::new((1, 1), 0, 0, 1), 2, &tile)
        .is_err());
    for bad in [f32::NAN, f32::INFINITY, 255.] {
        tile[0] = bad;
        assert!(grid
            .blend(&mut output, (0, 0), Window::new((1, 1), 0, 0, 1), 1, &tile)
            .is_err());
    }
    Ok(())
}

#[test]
fn strength_validated_before_model_lookup_and_zero_bypasses_inference() -> Result<()> {
    let image = Rgb32FImage::from_pixel(7, 5, Rgb([0.25, 0.5, 0.75]));
    let dir = tempfile::tempdir()?;
    let missing = dir.path().join("missing.onnx");
    for invalid in [-0.1, 1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let err = run_with_strength(&image, "denoise", Some(&missing), invalid).unwrap_err();
        assert!(err.to_string().contains("strength"));
    }
    for mode in ["denoise", "enhance"] {
        assert_eq!(run_with_strength(&image, mode, Some(&missing), 0.)?, image);
        let err = run_with_strength(&image, mode, Some(&missing), 0.5).unwrap_err();
        assert!(err
            .to_string()
            .contains("Cannot read the restoration model"));
    }
    assert!(run_with_strength(&image, "unknown", None, 0.).is_err());
    Ok(())
}

#[test]
fn partial_strength_combines_linear_light_samples() -> Result<()> {
    let image = Rgb32FImage::from_pixel(1, 1, Rgb([0., 1., 0.25]));
    let mut restored = Rgb32FImage::from_pixel(1, 1, Rgb([1., 0., 0.75]));
    mix_original(&image, &mut restored, 0.25)?;
    assert_eq!(restored[(0, 0)], Rgb([0.25, 0.75, 0.375]));
    Ok(())
}

#[test]
fn upscale_reference_matches_whole_frame_lanczos_across_tile_boundaries() -> Result<()> {
    for (w, h) in [(1, 1), (1, 193), (194, 1), (199, 201)] {
        let image = Rgb32FImage::from_fn(w, h, |x, y| {
            Rgb([
                x as f32 / w as f32,
                y as f32 / h as f32,
                ((x + y) % 2) as f32,
            ])
        });
        let reference = imageops::resize(&image, 2 * w, 2 * h, imageops::Lanczos3);
        let enlarged = run_with_strength(&image, "upscale", None, 0.)?;
        assert_eq!(enlarged.dimensions(), reference.dimensions());
        let mut mixed = Rgb32FImage::from_pixel(2 * w, 2 * h, Rgb([0.5; 3]));
        mix_original(&image, &mut mixed, 0.25)?;
        for ((&original, &zero), &partial) in
            reference.iter().zip(enlarged.iter()).zip(mixed.iter())
        {
            assert!((original - zero).abs() < 1e-6);
            assert!((original * 0.75 + 0.125 - partial).abs() < 1e-6);
        }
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
            grid.blend(
                &mut output,
                origin,
                Window::new((width, height), 0, 0, scale as usize),
                native,
                &tile,
            )?;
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
    grid.blend(
        &mut result,
        (0, 0),
        Window::new((1, 1), 0, 0, 1),
        2,
        &stripe,
    )?;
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
        let result = run_with_strength(&noisy, mode, None, 1.)?;
        assert_eq!(result.dimensions(), (69 * scale, 53 * scale));
        assert!(
            mse(&result) < baseline,
            "{mode} did not improve the test field"
        );
        let index = if mode == "denoise" {
            models::DENOISE
        } else {
            models::UPSCALE
        };
        let model = models::file(index, false)?;
        let partial = run_with_strength(&noisy, mode, Some(&model), 0.5)?;
        let original = run_with_strength(&noisy, mode, None, 0.)?;
        assert_eq!(partial.dimensions(), result.dimensions());
        for ((&src, &full), &half) in original.iter().zip(result.iter()).zip(partial.iter()) {
            assert!(((src + full) * 0.5 - half).abs() < 1e-5, "{mode}");
        }
    }
    Ok(())
}

#[test]
fn shifted_preview_matches_export_even_for_position_dependent_model() -> Result<()> {
    let grid = Tiles::new(&[1, 3, 64, 64])?;
    let image = Rgb32FImage::from_fn(217, 193, |x, y| Rgb([((x * 3 + y) % 137) as f32 / 137.; 3]));
    for task in [Task::Denoise, Task::Upscale] {
        let scale = task.output_scale();
        let render = |rect| {
            render_tiles(&image, task, &grid, rect, |input, out, origin, window| {
                let side = grid.side * scale;
                let tile: Vec<_> = (0..3 * side * side)
                    .map(|i| {
                        0.5 * input[i / side / scale * grid.side + (i % side) / scale]
                            + 0.3 * input[0]
                            + (i % 7) as f32 / 50.
                    })
                    .collect();
                grid.blend(out, origin, window, scale, &tile)
            })
        };
        let full = render([0, 0, 217, 193])?;
        for rect in [
            [37, 53, 93, 99],
            [151, 131, 66, 62],
            [40, 40, 1, 1],
            [0, 0, 39, 38],
        ] {
            let [x, y, w, h] = rect.map(|n| n * scale as u32);
            assert_eq!(
                render(rect)?,
                imageops::crop_imm(&full, x, y, w, h).to_image()
            );
        }
    }
    Ok(())
}
