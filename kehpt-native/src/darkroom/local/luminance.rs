//! A full-photo lightness selection or a tonal limit on another mask.
use super::*;
use egui::{vec2, Sense};

const MIDTONES: [u8; 2] = [35, 65];

fn midtones() -> Value {
    json!({"low":MIDTONES[0],"high":MIDTONES[1],"fade":15})
}

impl Room {
    pub(super) fn new_luminance(&mut self, s: &mut Value) {
        if items(s, "gradients").len() >= 8 {
            return;
        }
        let index = append(
            s,
            "gradients",
            json!({
                "shape":"luminance", "luminance":midtones(), "feather":55,
                "invert":false, "exposure":0., "saturation":0
            }),
        );
        self.display_mask(index);
        self.last_change = None;
    }
}

fn limits([low, high]: [u8; 2], i: usize) -> std::ops::RangeInclusive<u8> {
    if i == 0 {
        0..=high - 1
    } else {
        low + 1..=100
    }
}

// Convert the L* scale back to display greys so the handle colours match
// the selected tones, especially in the shadows.
fn grey(l: f32) -> Color32 {
    let y = if l <= 8. {
        l * (27. / 24389.)
    } else {
        ((l + 16.) / 116.).powi(3)
    };
    let encoded = if y <= 0.0031308 {
        12.92 * y
    } else {
        1.055 * y.powf(1. / 2.4) - 0.055
    };
    Color32::from_gray((encoded * 255.).round() as u8)
}

fn ramp(ui: &mut Ui, band: &mut [u8; 2], fade: u8) -> Rect {
    let (rect, rsp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    let bar = rect.shrink2(vec2(10., 12.));
    let x = |v: u8| egui::lerp(bar.x_range(), f32::from(v) / 100.);
    let accent = accent(ui);
    let painter = ui.painter();
    // Put the two grips on opposite sides of the ramp so a one-point
    // selection can still be widened from either end.
    let center =
        |i: usize, value: u8| pos2(x(value), if i == 0 { bar.top() } else { bar.bottom() });
    let mut active = [false; 2];
    for (i, engaged) in active.iter_mut().enumerate() {
        let hit = ui
            .interact(
                Rect::from_center_size(center(i, band[i]), vec2(22., 20.)),
                rsp.id.with(i),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if hit.dragged() {
            if let Some(p) = hit.interact_pointer_pos() {
                let v = ((p.x - bar.left()) * 100. / bar.width()).round() as u8;
                let bounds = limits(*band, i);
                band[i] = v.clamp(*bounds.start(), *bounds.end());
            }
        }
        *engaged = hit.hovered() || hit.dragged();
    }
    for i in 0..100 {
        let tone = grey(f32::from(i) + 0.5);
        let r = Rect::from_min_max(pos2(x(i), bar.top()), pos2(x(i + 1) + 0.5, bar.bottom()));
        painter.rect_filled(r, 0., tone);
        let d = band[0]
            .saturating_sub(i)
            .max((i + 1).saturating_sub(band[1]));
        if d > 0 {
            let t = (f32::from(d) / f32::from(fade.max(1))).min(1.);
            painter.rect_filled(
                r,
                0.,
                theme::bg(ui).gamma_multiply(0.78 * t * t * (3. - 2. * t)),
            );
        }
    }
    for (i, value) in band.iter().enumerate() {
        let pos = center(i, *value);
        painter.vline(pos.x, bar.y_range(), (2., accent));
        painter.circle(
            pos,
            if active[i] { 7.5 } else { 6. },
            theme::bg(ui),
            (2., accent),
        );
    }
    bar
}

pub(super) fn panel(ui: &mut Ui, mask: &mut Value) -> bool {
    let standalone = mask["shape"] == "luminance";
    let mut enabled = mask["luminance"].is_object();
    let mut show_overlay = false;
    if !standalone
        && ui
            .checkbox(&mut enabled, "Limit by luminance")
            .on_hover_text(
                "Restrict the mask to selected tones, including after painting or inverting.",
            )
            .changed()
    {
        if enabled {
            mask["luminance"] = midtones();
            show_overlay = true;
        } else if let Some(map) = mask.as_object_mut() {
            map.remove("luminance");
        }
    }
    if !enabled {
        return false;
    }
    let range = &mut mask["luminance"];
    let mut band =
        ["low", "high"].map(|key| range[key].as_u64().unwrap_or_default().min(100) as u8);
    if band[0] >= band[1] {
        ui.label("Check the saved luminance range.");
        return false;
    }
    let prior = band;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        for (name, values) in [
            ("Shadows", [0, 30]),
            ("Midtones", MIDTONES),
            ("Highlights", [70, 100]),
        ] {
            ui.selectable_value(&mut band, values, name);
        }
    });
    ramp(
        ui,
        &mut band,
        range["fade"].as_u64().unwrap_or_default() as u8,
    );
    ui.horizontal_wrapped(|ui| {
        for (i, label) in ["Low", "High"].into_iter().enumerate() {
            let id = ui.label(label).id;
            let bounds = limits(band, i);
            ui.add(egui::DragValue::new(&mut band[i]).range(bounds))
                .labelled_by(id);
        }
    });
    if band != prior {
        range["low"] = json!(band[0]);
        range["high"] = json!(band[1]);
    }
    Room::slider(ui, range, "fade", "Range fade", 0.0..=100., 15.);
    show_overlay
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_either_end_stops_short_of_crossing() {
        for (i, endpoint) in MIDTONES.into_iter().enumerate() {
            let ctx = Context::default();
            let mut band = MIDTONES;
            let mut frame = |events| {
                let mut bar = Rect::NOTHING;
                let _ = ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(255., 500.))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            bar = ramp(ui, &mut band, 10);
                        });
                    },
                );
                bar
            };
            let rect = frame(vec![]);
            let start = pos2(
                rect.left() + rect.width() * f32::from(endpoint) / 100.,
                if i == 0 { rect.top() } else { rect.bottom() },
            );
            let end = if i == 0 {
                rect.right_top()
            } else {
                rect.left_bottom()
            };
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(vec![egui::Event::PointerMoved(start)]);
            frame(vec![button(start, true)]);
            frame(vec![egui::Event::PointerMoved(end)]);
            frame(vec![button(end, false)]);
            assert_eq!(band, if i == 0 { [64, 65] } else { [35, 36] });
        }
    }

    #[test]
    fn mask_undo_respects_limit_and_keeps_overlay_out_of_settings() {
        let mut room = Room {
            photos: vec![json!({"settings":{}})],
            visible: vec![0],
            ..Room::default()
        };
        let mut s = json!({});
        room.new_luminance(&mut s);
        assert_eq!(room.local.overlay(&s), Some(0));
        assert_eq!(s["gradients"][0]["luminance"], midtones());
        assert!(room.local.markers(&s).is_none());
        room.local.start(Tool::Position);
        room.local.push([0.1, 0.1]);
        room.local.push([0.6, 0.8]);
        room.local.finish(&mut s).unwrap();
        assert!(s["gradients"][0].get("start").is_none());
        assert!(room.local.tool == Tool::Idle);
        room.adjust(s.clone());
        room.undo(false);
        assert_eq!(room.photos[0]["settings"], json!({}));
        room.undo(true);
        assert_eq!(room.photos[0]["settings"], s);
        for _ in 0..10 {
            room.new_luminance(&mut s);
        }
        assert_eq!(items(&s, "gradients").len(), 8);
        assert_eq!(room.local.overlay(&s), Some(7));
        assert_eq!(grey(0.), Color32::BLACK);
        assert_eq!(grey(100.), Color32::WHITE);
        assert_eq!(grey(53.59), Color32::from_gray(128));
    }

    #[test]
    fn compact_and_wide_mask_panels_preserve_saved_values() {
        for (width, mode, high) in [
            (230., egui::Theme::Light, true),
            (360., egui::Theme::Dark, false),
        ] {
            let ctx = Context::default();
            theme::install(&ctx);
            ctx.set_theme(mode);
            theme::appearance(&ctx, high);
            let mut room = Room::default();
            let mut s = json!({});
            room.new_luminance(&mut s);
            for shape in ["luminance", "linear"] {
                s["gradients"][0]["shape"] = json!(shape);
                let before = s.clone();
                for _ in 0..3 {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1100.))),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let width = ui.available_width();
                            room.mask_panel(ui, &mut s);
                            assert!(
                                ui.min_rect().width() <= width + 1.,
                                "{} > {}",
                                ui.min_rect().width(),
                                width
                            );
                        });
                    });
                }
                assert_eq!(s, before);
                assert!(room.pending.is_empty());
            }
        }
    }
}
