use super::*;
use egui::{Context, Event, Modifiers, Pos2, Rect};

#[test]
fn reset_is_scoped_to_known_mixer_fields() {
    let untouched = json!({"enable_mixer":false,"vibrance":36,"grading":{},"bw_blue":19,
        "hue_other":2,"saturation_blue_extra":7,"calibration_red_hue":10,"saturation":0.85});
    let mut settings = untouched.clone();
    for (b, (band, _)) in BANDS.iter().enumerate() {
        for (c, part) in PARTS.iter().enumerate() {
            let key = format!("{part}_{band}").to_ascii_lowercase();
            assert_eq!(mixer_slot(&key), Some((b, c)));
            settings[key] = json!(12);
        }
    }
    reset(&mut settings, Some(5));
    assert!(settings.get("hue_blue").is_none());
    assert_eq!(settings["hue_red"], 12);
    assert_eq!(
        settings.as_object().unwrap().len(),
        untouched.as_object().unwrap().len() + 21
    );
    reset(&mut settings, None);
    assert_eq!(settings, untouched);
}

fn draw(
    ctx: &Context,
    room: &mut Room,
    width: f32,
    modifiers: Modifiers,
    events: Vec<Event>,
) -> Vec<Rect> {
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1050.))),
            modifiers,
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut settings = room.photos[0]["settings"].clone();
                let width = ui.available_width();
                let content = ui.scope(|ui| room.colour.mixer(ui, &mut settings, true));
                assert!(content.response.rect.height() < 900.);
                assert!(
                    content.response.rect.width() <= width + 1.,
                    "view={:?} width={width} used={}",
                    room.colour.mixer_view,
                    content.response.rect.width()
                );
                room.adjust(settings);
            });
        },
    );
    output
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            egui::Shape::Mesh(m) if m.vertices.len() == 6 => Some(m.calc_bounds()),
            _ => None,
        })
        .collect()
}

fn room() -> Room {
    Room {
        photos: vec![
            json!({"settings":{"hue_red":37,"luminance_blue":-100,"saturation_orange":100,"hue_purple":8.5}}),
        ],
        ..Default::default()
    }
}

#[test]
fn layouts_preserve_settings_and_history_at_desktop_scales() {
    let ctx = Context::default();
    theme::install(&ctx);
    let mut room = room();
    let original = room.photos.clone();
    room.redo.push((0, json!({})));
    for scale in [1., 1.25, 1.5, 2.] {
        ctx.set_pixels_per_point(scale);
        for mode in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.set_theme(mode);
            for (width, high) in [(224., true), (372., false)] {
                theme::appearance(&ctx, high);
                for (view, count) in [
                    (View::Band, 3),
                    (View::Channel(0), 8),
                    (View::Channel(1), 8),
                    (View::Channel(2), 8),
                    (View::All, 24),
                ] {
                    room.colour.mixer_view = view;
                    let rails = draw(&ctx, &mut room, width, Modifiers::NONE, vec![]);
                    assert_eq!(rails.len(), count);
                    assert!(rails
                        .windows(2)
                        .all(|pair| pair[1].top() - pair[0].top() >= 23.));
                    assert_eq!(room.photos, original);
                    assert!(room.changes.is_empty());
                    assert_eq!(room.redo.len(), 1);
                }
            }
        }
    }
}

fn press(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    }
}

#[test]
fn fine_drag_is_relative_and_undo_restores_the_recipe() {
    let ctx = Context::default();
    theme::install(&ctx);
    let mut room = room();
    room.colour.mixer_view = View::All;
    let original = room.photos.clone();
    let start = draw(&ctx, &mut room, 320., Modifiers::NONE, vec![])[0].center();
    let end = start + vec2(15., 0.);
    draw(
        &ctx,
        &mut room,
        320.,
        Modifiers::SHIFT,
        vec![Event::PointerMoved(start)],
    );
    draw(
        &ctx,
        &mut room,
        320.,
        Modifiers::SHIFT,
        vec![press(start, true, Modifiers::SHIFT)],
    );
    assert_eq!(room.photos, original);
    draw(
        &ctx,
        &mut room,
        320.,
        Modifiers::SHIFT,
        vec![Event::PointerMoved(end)],
    );
    draw(
        &ctx,
        &mut room,
        320.,
        Modifiers::NONE,
        vec![press(end, false, Modifiers::NONE)],
    );
    assert_eq!(room.photos[0]["settings"]["hue_red"], 40);
    assert_eq!(room.changes.len(), 1);
    room.undo(false);
    assert_eq!(room.photos, original);
    room.undo(true);
    assert_eq!(room.photos[0]["settings"]["hue_red"], 40);
}

#[test]
fn numeric_entry_and_endpoint_clicks_affect_only_the_selected_field() {
    let ctx = Context::default();
    theme::install(&ctx);
    let mut room = room();
    room.colour.mixer_view = View::Channel(1);
    let mut expected = room.photos[0]["settings"].clone();
    let frame = |room: &mut Room, events| draw(&ctx, room, 260., Modifiers::NONE, events);
    let click = |room: &mut Room, p| {
        frame(room, vec![Event::PointerMoved(p)]);
        frame(room, vec![press(p, true, Modifiers::NONE)]);
        frame(room, vec![press(p, false, Modifiers::NONE)]);
    };
    let rail = frame(&mut room, vec![])[3];
    click(&mut room, rail.right_center() + vec2(32., 0.));
    frame(&mut room, vec![Event::Text("-43".into())]);
    frame(
        &mut room,
        vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    expected["saturation_green"] = json!(-43);
    assert_eq!(room.photos[0]["settings"], expected);
    for (p, n) in [(rail.left_center(), -100), (rail.right_center(), 100)] {
        click(&mut room, p);
        expected["saturation_green"] = json!(n);
        assert_eq!(room.photos[0]["settings"], expected);
    }
}
