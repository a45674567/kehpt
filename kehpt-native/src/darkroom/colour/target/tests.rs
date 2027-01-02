use super::*;
use egui::{Event, Modifiers, PointerButton};

fn setup() -> Room {
    let original =
        json!({"path":"test.tif","id":"master","settings":{"exposure":0.25,"hue_red":24.5}});
    let mut room = Room {
        module: Module::Develop,
        view: View::Loupe,
        photos: vec![original.clone()],
        visible: vec![0],
        ..Default::default()
    };
    room.colour.mixer_view = mixer::View::Channel(2);
    let rgb = vec![220, 60, 110, 128, 128, 128, 18, 90, 252, 105, 166, 18];
    room.colour.target = Some(Target {
        index: 0,
        channel: 2,
        original,
        loading: mpsc::channel().1,
        neutral: false,
        gesture: None,
        frame: image::RgbImage::from_raw(2, 2, rgb),
    });
    room
}

fn input(ctx: &Context, room: &mut Room, events: Vec<Event>, settled: bool) {
    let _ = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 400.))),
            events,
            ..Default::default()
        },
        |ctx| {
            room.shortcuts(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                let rect = Rect::from_min_max(pos2(40., 40.), pos2(360., 360.));
                let rsp = ui.interact(rect, ui.id().with("canvas"), Sense::click_and_drag());
                room.colour.mixer_shown = true;
                if room.targeting(ui) {
                    room.target_photo(ui, settled.then_some(rect), &rsp);
                }
            });
        },
    );
}
fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn start(ctx: &Context, room: &mut Room, point: Pos2, settled: bool) {
    input(ctx, room, vec![Event::PointerMoved(point)], settled);
    input(ctx, room, vec![press(point, true)], settled);
}

#[test]
fn crossing_colours_locks_the_sample_and_commits_once_at_release() {
    let ctx = Context::default();
    let mut room = setup();
    let original = room.photos.clone();
    room.changes.push((0, json!({})));
    room.last_change = Some(Instant::now());
    start(&ctx, &mut room, pos2(60., 80.), true);
    let t = room.colour.target.as_ref().unwrap();
    assert!(t.affected(0) && t.affected(7));
    for y in [130., 230., 290.] {
        input(
            &ctx,
            &mut room,
            vec![Event::PointerMoved(pos2(300., y))],
            false,
        );
        assert_ne!(room.colour.preview_row(0, &original[0]), &original[0]);
        assert_eq!(room.photos, original);
        assert!(room.pending.is_empty());
    }
    let end = pos2(300., 320.);
    input(
        &ctx,
        &mut room,
        vec![Event::PointerMoved(end), press(end, false)],
        false,
    );
    let changed = room.photos.clone();
    let v = &changed[0]["settings"];
    assert_eq!(v.as_object().unwrap().len(), 4);
    let weights = mixer_weights([220, 60, 110]).unwrap();
    for (b, w) in weights {
        let key = format!("luminance_{}", BANDS[b].0.to_ascii_lowercase());
        assert_eq!(v[key], json!((-120. * w).round().max(-100.) as i64));
    }
    assert_eq!(room.changes.len(), 2);
    assert_eq!(room.pending.len(), 1);
    room.undo(false);
    assert_eq!(room.photos, original);
    room.undo(true);
    assert_eq!(room.photos, changed);
}

#[test]
fn escape_or_stale_settings_discard_the_draft_without_touching_history() {
    for escape in [true, false] {
        let ctx = Context::default();
        let mut room = setup();
        room.redo.push((0, json!({})));
        start(&ctx, &mut room, pos2(80., 250.), true);
        input(
            &ctx,
            &mut room,
            vec![Event::PointerMoved(pos2(90., 110.))],
            false,
        );
        assert!(room.colour.target_settings().is_some());
        if escape {
            input(
                &ctx,
                &mut room,
                vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }],
                false,
            );
        } else {
            room.photos[0]["settings"]["exposure"] = json!(1.5);
        }
        let expected = room.photos.clone();
        input(&ctx, &mut room, vec![press(pos2(90., 110.), false)], false);
        assert!(room.colour.target.is_none());
        assert_eq!(room.photos, expected);
        assert_eq!(room.redo.len(), 1);
        assert!(room.pending.is_empty() && room.changes.is_empty());
    }
}

#[test]
fn neutral_or_placeholder_presses_and_round_trips_are_no_ops() {
    for (point, settled) in [
        (pos2(270., 80.), true),
        (pos2(90., 80.), false),
        (pos2(90., 80.), true),
    ] {
        let ctx = Context::default();
        let mut room = setup();
        let original = room.photos.clone();
        start(&ctx, &mut room, point, settled);
        input(
            &ctx,
            &mut room,
            vec![Event::PointerMoved(pos2(140., 320.))],
            true,
        );
        assert_eq!(
            room.colour.target_settings().is_some(),
            point.x == 90. && settled
        );
        input(
            &ctx,
            &mut room,
            vec![Event::PointerMoved(point), press(point, false)],
            true,
        );
        assert_eq!(room.photos, original);
        assert!(room.changes.is_empty() && room.pending.is_empty());
    }
}
