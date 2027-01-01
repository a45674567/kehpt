//! Region-only graph. Basic tone controls and point curves are independent.
use super::*;
use kehpt_render::lightcraft::{regional_curve, valid_splits, DEFAULT_SPLITS};

const BOUNDS: [&str; 3] = ["shadow_split", "midtone_split", "highlight_split"];
const BANDS: [(&str, &str); 4] = [
    ("curve_shadows", "Shadows"),
    ("darks", "Darks"),
    ("lights", "Lights"),
    ("curve_highlights", "Highlights"),
];

fn range(splits: [u8; 3], index: usize) -> std::ops::RangeInclusive<u8> {
    let [a, b, c] = splits;
    let bounds = [0, a, b, c, 100];
    bounds[index] + 1..=bounds[index + 2] - 1
}

fn graph(ui: &mut Ui, amounts: [f32; 4], splits: &mut [u8; 3]) -> egui::Rect {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, (width * 0.58).min(164.)), Sense::hover());
    let plot = rect.shrink2(vec2(10., 12.));
    let x = |n: u8| plot.left() + plot.width() * f32::from(n) / 100.;
    let faint = ui.visuals().weak_text_color().gamma_multiply(0.45);
    let accent = theme::accent(ui);
    let painter = ui.painter();
    painter.rect_filled(rect, 5., ui.visuals().extreme_bg_color);
    painter.line_segment([plot.left_bottom(), plot.right_top()], (1., faint));
    for i in 0..3 {
        let center = pos2(x(splits[i]), plot.bottom());
        let response = ui
            .interact(
                egui::Rect::from_center_size(center, vec2(18., 22.)),
                response.id.with(i),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if response.dragged() {
            if let Some(p) = response.interact_pointer_pos() {
                let proposed = ((p.x - plot.left()) * 100. / plot.width()).round() as u8;
                let limits = range(*splits, i);
                splits[i] = proposed.clamp(*limits.start(), *limits.end());
            }
        }
        let handle = pos2(x(splits[i]), plot.bottom());
        let active = response.hovered() || response.dragged();
        let color = if active {
            accent
        } else {
            ui.visuals().text_color()
        };
        painter.vline(
            handle.x,
            plot.y_range(),
            (1., if active { accent } else { faint }),
        );
        painter.circle_filled(handle, if active { 5.5 } else { 4. }, color);
    }
    let points = regional_curve([0.; 2], amounts, *splits)
        .into_iter()
        .enumerate()
        .map(|(i, n)| {
            pos2(
                plot.left() + plot.width() * i as f32 / 255.,
                plot.bottom() - plot.height() * f32::from(n) / 255.,
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.8_f32, accent)));
    plot
}

pub(super) fn show(ui: &mut Ui, settings: &mut Value) {
    let mut splits = DEFAULT_SPLITS;
    for (key, split) in BOUNDS.into_iter().zip(&mut splits) {
        if let Some(n) = settings[key].as_f64() {
            *split = n as u8;
        }
    }
    let original = splits;
    if valid_splits(splits) {
        let amounts = BANDS.map(|(key, _)| settings[key].as_f64().unwrap_or_default() as f32);
        graph(ui, amounts, &mut splits);
        ui.horizontal_wrapped(|ui| {
            ui.label("Splits");
            for (i, label) in [
                "Shadows and darks",
                "Darks and lights",
                "Lights and highlights",
            ]
            .into_iter()
            .enumerate()
            {
                let limits = range(splits, i);
                ui.add(
                    egui::DragValue::new(&mut splits[i])
                        .range(limits)
                        .suffix("%"),
                )
                .on_hover_text(label);
            }
        });
        for (i, key) in BOUNDS.into_iter().enumerate() {
            if splits[i] != original[i] {
                settings[key] = json!(splits[i]);
            }
        }
        for (key, name) in BANDS.into_iter().rev() {
            Room::slider(ui, settings, key, name, -100.0..=100., 0.);
        }
    } else {
        ui.label("Reset regions to repair crossed boundaries.");
    }
    if ui.button("Reset regions").clicked() {
        if let Some(map) = settings.as_object_mut() {
            for key in BOUNDS.into_iter().chain(BANDS.map(|(key, _)| key)) {
                map.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_a_boundary_stops_before_its_neighbour() {
        let ctx = Context::default();
        let mut splits = DEFAULT_SPLITS;
        let mut frame = |events| {
            let mut plot = egui::Rect::NOTHING;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(280., 400.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        plot = graph(ui, [0.; 4], &mut splits);
                    });
                },
            );
            plot
        };
        let plot = frame(vec![]);
        let start = pos2(plot.left() + plot.width() / 4., plot.bottom());
        let end = plot.right_bottom();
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
        assert_eq!(splits, [49, 50, 75]);
    }

    #[test]
    fn compact_and_wide_region_views_keep_imported_values_without_saving() {
        for (width, theme, high) in [
            (228., egui::Theme::Light, true),
            (350., egui::Theme::Dark, false),
        ] {
            let ctx = Context::default();
            theme::install(&ctx);
            ctx.set_theme(theme);
            theme::appearance(&ctx, high);
            let original = json!({"shadow_split":13, "midtone_split":14, "highlight_split":15,
                "curve_shadows":34,"curve_highlights":-26,"lights":5,"highlights":-30});
            let mut settings = original.clone();
            let mut panel = Panel {
                regions: true,
                ..Panel::default()
            };
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 740.),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        panel.curve(ui, &mut settings);
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
                assert_eq!(settings, original);
            }
        }
        assert_eq!(range([13, 14, 15], 1), 14..=14);
        assert_eq!(range([1, 2, 99], 0), 1..=1);
        assert_eq!(range([1, 98, 99], 2), 99..=99);
    }
}
