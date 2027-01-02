//! No window or input. Readback is confined to this test.
use super::*;
use kehpt_render::colour::Mixer;
use khronos_egl as egl;

const W: i32 = 256;
const H: i32 = 64;

#[test]
#[ignore = "requires desktop OpenGL via EGL, run with EGL_PLATFORM=surfaceless"]
fn mixer_matches_cpu_on_a_resident_texture() {
    // SAFETY: load the system EGL library and use its default native display.
    let egl = unsafe { egl::DynamicInstance::<egl::EGL1_5>::load_required().unwrap() };
    let display = unsafe { egl.get_display(egl::DEFAULT_DISPLAY).unwrap() };
    egl.initialize(display).unwrap();
    egl.bind_api(egl::OPENGL_API).unwrap();
    let config = egl
        .choose_first_config(
            display,
            &[
                egl::SURFACE_TYPE,
                egl::PBUFFER_BIT,
                egl::RENDERABLE_TYPE,
                egl::OPENGL_BIT,
                egl::RED_SIZE,
                8,
                egl::GREEN_SIZE,
                8,
                egl::BLUE_SIZE,
                8,
                egl::ALPHA_SIZE,
                8,
                egl::NONE,
            ],
        )
        .unwrap()
        .unwrap();
    let surface = egl
        .create_pbuffer_surface(display, config, &[egl::WIDTH, W, egl::HEIGHT, H, egl::NONE])
        .unwrap();
    let ctx = egl
        .create_context(
            display,
            config,
            None,
            &[
                egl::CONTEXT_MAJOR_VERSION,
                3,
                egl::CONTEXT_MINOR_VERSION,
                2,
                egl::CONTEXT_OPENGL_PROFILE_MASK,
                egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                egl::NONE,
            ],
        )
        .unwrap();
    egl.make_current(display, Some(surface), Some(surface), Some(ctx))
        .unwrap();
    // SAFETY: all GL calls and object destruction happen on this thread
    // with the EGL context current and the dynamic library still loaded.
    unsafe {
        let gl = gl::Context::from_loader_function(|s| {
            egl.get_proc_address(s)
                .map_or(std::ptr::null(), |p| p as *const _)
        });
        exercise(&gl);
    }
    egl.make_current(display, None, None, None).unwrap();
    egl.destroy_context(display, ctx).unwrap();
    egl.destroy_surface(display, surface).unwrap();
    egl.terminate(display).unwrap();
}

fn chart() -> Vec<[u8; 3]> {
    (0..W * H)
        .map(|i| {
            let x = i as u8;
            match i / W {
                0 => [x; 3],
                // Both sides of red, plus the transition through Oklab hue zero.
                1 => [255, x, 0],
                2 => [255, 0, x],
                3 => [x, x.saturating_add(1), x],
                4 => [202, 144, 108],
                5 => [40, 86, 204],
                _ => [x, (i / 17) as u8, (i / 67) as u8],
            }
        })
        .collect()
}

unsafe fn exercise(gl: &gl::Context) {
    let pixels = chart();
    let mut data = b"KHL1".to_vec();
    data.extend(W.to_le_bytes());
    data.extend(H.to_le_bytes());
    for &c in pixels.iter().flatten() {
        let s = f32::from(c) / 255.;
        let v = if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        };
        data.extend(v.to_le_bytes());
    }
    let data = Arc::new(data);
    let mut renderer = Renderer::new(gl).unwrap();
    gl.viewport(0, 0, W, H);
    gl.disable(gl::DITHER);
    let bounds = [0., 0., 1. / W as f32, 1. / H as f32];
    assert!(renderer.draw(gl, &data, None, bounds));
    let mut bytes = vec![0u8; (W * H * 4) as usize];
    // Toggle the mixer on and off without changing the underlying image.
    for i in 0..28 {
        let mut bands = [[0.; 3]; 8];
        let mut vibrance = 0.;
        if i < 24 {
            bands[i / 3][i % 3] = if i % 2 == 0 { -100. } else { 100. };
        } else if i == 24 {
            bands = std::array::from_fn(|j| [j as f32 * 25. - 90., 60., -35.]);
            vibrance = 72.;
        } else if i == 25 {
            vibrance = -90.;
        } else if i == 26 {
            vibrance = 100.;
        }
        let grade = PreviewGrade {
            linear: Grade::new(0., [1.; 3], 0, 0, 0),
            mixer: MixerParams::new(vibrance, bands),
        };
        let reference = Mixer::new(vibrance, bands);
        assert!(renderer.draw(gl, &data, Some(grade), bounds));
        assert!(renderer.resident.ptr_eq(&Arc::downgrade(&data)));
        gl.read_pixels(
            0,
            0,
            W,
            H,
            gl::RGBA,
            gl::UNSIGNED_BYTE,
            gl::PixelPackData::Slice(Some(&mut bytes)),
        );
        assert_eq!(gl.get_error(), gl::NO_ERROR);
        let mut worst = 0;
        for (&p, rgba) in pixels.iter().zip(bytes.as_chunks::<4>().0) {
            let expected = reference.as_ref().map_or(p, |m| m.apply(p));
            let error = expected
                .into_iter()
                .zip(rgba)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(
                error <= 1,
                "case {i} pixel {p:?} expected {expected:?} got {rgba:?}"
            );
            if p[0] == p[1] && p[1] == p[2] {
                assert_eq!(error, 0);
            }
            worst = worst.max(error);
        }
        println!("mixer case {i} maximum channel difference {worst}");
    }
    renderer.destroy(gl);
}
