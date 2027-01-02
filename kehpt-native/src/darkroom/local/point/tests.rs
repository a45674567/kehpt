use super::*;

fn swatch(exclude: bool, replace: Option<usize>) -> Pick {
    Pick::Swatch {
        mask: 0,
        exclude,
        replace,
    }
}

#[test]
fn sampled_limits_keep_existing_geometry_and_reject_conflicts() {
    let mut s = json!({"gradients":[{"shape":"brush","strokes":[{"radius":7}],"invert":true,"opacity":60}]});
    let before = s.clone();
    assert_eq!(apply(&mut s, Pick::Limit(0), [10, 40, 230]), Ok(0));
    assert_eq!(apply(&mut s, swatch(true, None), [50, 90, 220]), Ok(0));
    assert_eq!(apply(&mut s, swatch(true, Some(0)), [60, 80, 200]), Ok(0));
    assert_eq!(
        s["gradients"][0]["point_colour"]["exclude"],
        json!([[60, 80, 200]])
    );
    let saved = s.clone();
    for (pick, pixel) in [
        (swatch(true, None), [10, 40, 230]),
        (swatch(false, None), [60, 80, 200]),
        (swatch(true, Some(1)), [0; 3]),
        (Pick::Limit(0), [30; 3]),
        (Pick::Limit(4), [30; 3]),
    ] {
        assert!(apply(&mut s, pick, pixel).is_err());
        assert_eq!(s, saved);
    }
    s["gradients"][0]
        .as_object_mut()
        .unwrap()
        .remove("point_colour");
    assert_eq!(s, before);
}

#[test]
fn ten_samples_fit_without_editing_or_overflow() {
    let ctx = Context::default();
    theme::install(&ctx);
    let mut s = json!({});
    let mut room = Room::default();
    apply(&mut s, Pick::New, [200, 0, 0]).unwrap();
    room.display_mask(0);
    for i in 1..=5 {
        if i < 5 {
            apply(&mut s, swatch(false, None), [0, i * 45, 0]).unwrap();
        }
        apply(&mut s, swatch(true, None), [0, 0, i * 45]).unwrap();
    }
    let before = s.clone();
    for exclude in [false, true] {
        assert!(apply(&mut s, swatch(exclude, None), [42; 3]).is_err());
    }
    for (width, mode, high) in [
        (230., egui::Theme::Light, true),
        (360., egui::Theme::Dark, false),
    ] {
        ctx.set_theme(mode);
        theme::appearance(&ctx, high);
        for scale in [1., 1.25, 1.5, 2.] {
            ctx.set_pixels_per_point(scale);
            // First pass uses the previous screen scaled to the new zoom.
            // Also check the settled logical width at each scale.
            for _ in 0..2 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(width, 1800.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let available = ui.available_width();
                            room.mask_panel(ui, &mut s);
                            assert!(
                                ui.min_rect().width() <= available + 1.,
                                "{} > {available}",
                                ui.min_rect().width()
                            );
                        });
                    },
                );
                assert_eq!(before, s);
            }
        }
    }
}
