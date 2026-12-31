//! Contact sheet, detail view and status pages for the desktop. Keep actions,
//! filenames and status outside the photographs except the selection tick.
use crate::{
    strip::{Strip, PAGE},
    theme::{accent, bg, bold, line, panel, paper, raised, sub},
};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, FontId, Key, Label, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureHandle, Ui, UiBuilder,
};
use std::path::Path;

pub fn count(n: usize) -> String {
    let mut s = n.to_string();
    for i in (1..s.len()).rev().skip(2).step_by(3) {
        s.insert(i, ',');
    }
    s
}

pub fn quantity(n: usize, unit: &str) -> String {
    format!("{} {unit}{}", count(n), if n == 1 { "" } else { "s" })
}

#[derive(Clone, Copy)]
enum Icon {
    Folder,
    Photo,
    Video,
    Grid,
    Previous,
    Next,
}

fn symbolic(ui: &Ui, area: Rect, icon: Icon, color: Color32) {
    let scale = area.width().min(area.height()) / 16.;
    let pt = |x: f32, y: f32| area.center() + vec2(x - 8., y - 8.) * scale;
    let stroke = Stroke::new(1.6 * scale, color);
    let painter = ui.painter();
    match icon {
        Icon::Previous | Icon::Next => {
            let dx = if matches!(icon, Icon::Previous) {
                2.
            } else {
                -2.
            };
            painter.add(egui::Shape::line(
                vec![pt(8. + dx, 3.), pt(8. - dx, 8.), pt(8. + dx, 13.)],
                stroke,
            ));
        }
        Icon::Grid => {
            for y in [1., 9.] {
                for x in [1., 9.] {
                    painter.rect_filled(Rect::from_min_max(pt(x, y), pt(x + 6., y + 6.)), 1, color);
                }
            }
        }
        Icon::Folder => {
            painter.add(egui::Shape::closed_line(
                vec![
                    pt(1., 3.),
                    pt(6., 3.),
                    pt(8., 5.),
                    pt(15., 5.),
                    pt(15., 13.),
                    pt(1., 13.),
                ],
                stroke,
            ));
            painter.line_segment([pt(1., 6.5), pt(15., 6.5)], stroke);
        }
        Icon::Photo => {
            painter.rect_stroke(
                Rect::from_min_max(pt(1., 2.), pt(15., 14.)),
                2,
                stroke,
                StrokeKind::Middle,
            );
            painter.circle_filled(pt(5., 6.), 1.3 * scale, color);
            painter.add(egui::Shape::line(
                vec![
                    pt(1., 12.),
                    pt(5., 9.),
                    pt(7., 11.),
                    pt(11., 7.),
                    pt(15., 11.),
                ],
                stroke,
            ));
        }
        Icon::Video => {
            painter.rect_stroke(
                Rect::from_min_max(pt(1., 4.), pt(10., 12.)),
                2,
                stroke,
                StrokeKind::Middle,
            );
            painter.add(egui::Shape::closed_line(
                vec![pt(10., 7.), pt(15., 4.), pt(15., 12.), pt(10., 9.)],
                stroke,
            ));
        }
    }
}

fn icon_button(ui: &Ui, rect: Rect, icon: Icon, title: &str, enabled: bool) -> bool {
    let active = enabled && ui.is_enabled();
    let sense = if active {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.id().with(title), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, active, title));
    if response.hovered() && active {
        ui.painter().rect_filled(rect, 6, raised(ui));
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 6, Stroke::new(2_f32, accent(ui)), StrokeKind::Inside);
    }
    symbolic(
        ui,
        Rect::from_center_size(rect.center(), vec2(16., 16.)),
        icon,
        if active {
            paper(ui)
        } else {
            sub(ui).gamma_multiply(0.55)
        },
    );
    active && response.on_hover_text(title).clicked()
}

fn text_row(ui: &mut Ui, area: Rect, text: &str, font: FontId, color: Color32) {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(Align::Center)),
        |ui| {
            ui.add(Label::new(RichText::new(text).font(font).color(color)).truncate())
                .on_hover_text(text);
        },
    );
}

fn status_page(ui: &mut Ui, area: Rect, icon: Icon, title: &str, description: &str, loading: bool) {
    let show_icon = area.height() >= 136.;
    let content_height = if show_icon { 130. } else { 76. };
    let start = area.min + vec2(0., ((area.height() - content_height) / 2.).max(0.));
    ui.scope_builder(
        UiBuilder::new().max_rect(Rect::from_min_max(start, area.max)),
        |ui| {
            ui.set_clip_rect(area.intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.y = 6.;
            ui.vertical_centered(|ui| {
                if show_icon {
                    if loading {
                        ui.add(egui::Spinner::new().size(40.).color(accent(ui)));
                    } else {
                        let (r, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
                        symbolic(ui, r, icon, sub(ui));
                    }
                    ui.add_space(6.);
                }
                ui.label(RichText::new(title).font(bold(18.)).color(paper(ui)));
                ui.add(
                    Label::new(RichText::new(description).size(14.).color(sub(ui)))
                        .wrap()
                        .halign(Align::Center),
                );
            });
        },
    );
}

fn fitted_rect(area: Rect, size: egui::Vec2) -> Rect {
    let factor = (area.width() / size.x).min(area.height() / size.y);
    Rect::from_center_size(area.center(), size * factor)
}

fn photo(ui: &Ui, tex: &TextureHandle, area: Rect, fit: bool) {
    let tile = if fit {
        fitted_rect(area, tex.size_vec2())
    } else {
        area
    };
    let ratio = tile.aspect_ratio() / tex.aspect_ratio();
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(ratio.min(1.), (1. / ratio).min(1.)));
    egui::Image::new(tex)
        .uv(uv)
        .fit_to_exact_size(tile.size())
        .maintain_aspect_ratio(false)
        .corner_radius(if fit { 2 } else { 6 })
        .paint_at(ui, tile);
}

fn sheet_grid(n: usize, area: Rect) -> (usize, usize) {
    let columns = match n {
        0 | 1 => 1,
        2 | 4 => 2,
        3 if area.aspect_ratio() < 0.95 => 2,
        3 => 3,
        5 | 6 if area.aspect_ratio() < 1. => 2,
        5 | 6 => 3,
        _ if area.aspect_ratio() < 1.1 || area.width() < 300. => 3,
        _ => 4,
    };
    (columns, n.max(1).div_ceil(columns))
}

// Register the checkbox after the photograph so it wins hit testing. Keep
// the same target on a broken preview and in the enlarged view.
fn pick(ui: &mut Ui, tile: Rect, strip: &mut Strip, index: usize) {
    if strip.picks.scope != crate::selection::Scope::Selected {
        return;
    }
    let Some((name, _)) = strip.sheet.tiles.get(index) else {
        return;
    };
    let selected = strip.picks.contains(name);
    let size = tile.width().min(tile.height()).min(38.);
    let hit = Rect::from_min_size(tile.min, vec2(size, size));
    let center = hit.center();
    let mark = Rect::from_center_size(center, vec2(21., 21.));
    let enabled = !strip.picks.locked && ui.is_enabled();
    let id = ui.id().with(("pick", strip.sheet.offset + index));
    let response = ui.interact(
        hit,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            enabled,
            selected,
            format!("Include {name}"),
        )
    });
    let highlight = enabled && (response.hovered() || response.has_focus());
    let painter = ui.painter();
    if selected {
        painter.rect_stroke(tile, 6, Stroke::new(3_f32, accent(ui)), StrokeKind::Inside);
    }
    painter.rect(
        mark,
        5,
        if selected {
            crate::theme::accent_bg(ui)
        } else {
            panel(ui)
        },
        Stroke::new(1.5_f32, if selected { Color32::WHITE } else { sub(ui) }),
        StrokeKind::Inside,
    );
    if selected {
        painter.add(egui::Shape::line(
            vec![
                center + vec2(-5., 0.),
                center + vec2(-1., 4.),
                center + vec2(6., -4.),
            ],
            Stroke::new(2.5_f32, crate::theme::on_accent(ui)),
        ));
    }
    if highlight {
        painter.rect_stroke(
            mark.expand(3.),
            7,
            Stroke::new(2_f32, accent(ui)),
            StrokeKind::Outside,
        );
    }
    if enabled && response.on_hover_text(format!("Include {name}")).clicked() {
        strip.choose(index, ui.input(|i| i.modifiers.shift));
    }
}

fn grid(ui: &mut Ui, area: Rect, strip: &mut Strip, source: bool) {
    let slots = strip.slots(source);
    let (columns, rows) = sheet_grid(slots, area);
    let gap = if area.width() < 360. { 4. } else { 6. };
    let step = vec2(
        (area.width() + gap) / columns as f32,
        (area.height() + gap) / rows as f32,
    );
    for i in 0..slots {
        let corner = area.min + vec2((i % columns) as f32 * step.x, (i / columns) as f32 * step.y);
        let tile = Rect::from_min_size(corner, step - vec2(gap, gap));
        let id = ui.id().with(("thumbnail", strip.sheet.offset + i));
        let Some((name, image)) = strip.tile(i, source) else {
            ui.painter().rect_filled(tile, 6, raised(ui));
            if let Some((name, _)) = strip.sheet.tiles.get(i) {
                symbolic(
                    ui,
                    Rect::from_center_size(tile.center(), vec2(20., 20.)),
                    Icon::Photo,
                    sub(ui),
                );
                let label = format!("{name} · Preview unavailable");
                let response = ui.interact(tile, id, Sense::hover());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Image, false, &label)
                });
                response.on_hover_text(label);
                if source {
                    pick(ui, tile, strip, i);
                }
            }
            continue;
        };
        photo(ui, image, tile, slots == 1);
        let response = ui.interact(tile, id, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                response.enabled(),
                format!("View {name}"),
            )
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_stroke(
                tile.expand(1.),
                6,
                Stroke::new(2_f32, accent(ui)),
                StrokeKind::Inside,
            );
        }
        if response
            .on_hover_cursor(egui::CursorIcon::ZoomIn)
            .on_hover_text(name)
            .clicked()
        {
            strip.current = i;
            strip.sheet.focus = Some(i);
            ui.memory_mut(|m| m.request_focus(ui.id().with("detail")));
        }
        if source {
            pick(ui, tile, strip, i);
        }
    }
}

fn step_photo(strip: &Strip, source: bool, next: bool) -> Option<usize> {
    let current = strip.sheet.focus?;
    let len = strip.slots(source);
    if next {
        (current + 1..len).find(|&i| strip.tile(i, source).is_some())
    } else {
        (0..current)
            .rev()
            .find(|&i| strip.tile(i, source).is_some())
    }
}

fn detail(ui: &mut Ui, area: Rect, strip: &mut Strip, source: bool, back: bool) {
    let Some(index) = strip.sheet.focus else {
        return;
    };
    let Some((name, texture)) = strip.tile(index, source) else {
        strip.sheet.focus = None;
        return;
    };
    photo(ui, texture, area, true);
    let response = ui.interact(area, ui.id().with("detail"), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            format!("{name} · Back to grid"),
        )
    });
    if response.has_focus() {
        ui.painter()
            .rect_stroke(area, 4, Stroke::new(2_f32, accent(ui)), StrokeKind::Inside);
    }
    let keyboard = ui.is_enabled() && (!ui.ctx().wants_keyboard_input() || response.has_focus());
    if back
        || response
            .on_hover_text("Back to Grid (Esc)")
            .on_hover_cursor(egui::CursorIcon::ZoomOut)
            .clicked()
        || (keyboard && ui.input(|i| i.key_pressed(Key::Escape)))
    {
        strip.sheet.focus = None;
        let id = ui
            .id()
            .with(("thumbnail", strip.sheet.offset + strip.current));
        ui.memory_mut(|m| m.request_focus(id));
    }
    if source {
        pick(ui, area, strip, index);
    }
}

fn navigation(ui: &mut Ui, area: Rect, strip: &mut Strip, source: bool) -> bool {
    let focus = strip.sheet.focus;
    let offset = strip.sheet.offset;
    let total = strip.files.unwrap_or(strip.sheet.found);
    let on_page = strip.slots(source);
    let mut left = area.left();
    let mut back = false;
    if focus.is_some() {
        let rect = Rect::from_min_size(area.min, vec2(34., 34.));
        back = icon_button(ui, rect, Icon::Grid, "Back to Grid (Esc)", true);
        left += 40.;
    }
    let description = if let Some(i) = focus {
        format!("{} of {}", count(i + 1), count(on_page))
    } else if source && strip.files.is_some() {
        format!(
            "{}–{} of {}",
            count(offset + 1),
            count(offset + on_page),
            count(total)
        )
    } else if source {
        format!("{} found", quantity(total, "photo"))
    } else {
        quantity(on_page, "preview")
    };
    let arrows = focus.is_some() || (source && total > PAGE);
    let right = area.right() - if arrows { 80. } else { 0. };
    text_row(
        ui,
        Rect::from_min_max(pos2(left, area.top()), pos2(right, area.bottom())),
        &description,
        FontId::proportional(13.),
        sub(ui),
    );
    if !arrows {
        return back;
    }
    for next in [false, true] {
        let rect = Rect::from_min_size(
            pos2(area.right() - if next { 34. } else { 72. }, area.top()),
            vec2(34., 34.),
        );
        let icon = if next { Icon::Next } else { Icon::Previous };
        let (label, key) = match (focus.is_some(), next) {
            (false, false) => ("Previous Page (Page Up)", Key::PageUp),
            (false, true) => ("Next Page (Page Down)", Key::PageDown),
            (true, false) => ("Previous Photo (Left)", Key::ArrowLeft),
            (true, true) => ("Next Photo (Right)", Key::ArrowRight),
        };
        let target = if focus.is_some() {
            step_photo(strip, source, next)
        } else if next {
            strip
                .files
                .filter(|&n| n > offset + PAGE)
                .map(|_| offset + PAGE)
        } else {
            offset.checked_sub(PAGE)
        };
        let keyboard = ui.is_enabled()
            && (!ui.ctx().wants_keyboard_input()
                || ui.memory(|m| m.has_focus(ui.id().with("detail"))));
        let pressed = icon_button(ui, rect, icon, label, target.is_some())
            || (keyboard && ui.input(|i| i.key_pressed(key)));
        if let Some(index) = target.filter(|_| pressed) {
            if focus.is_some() {
                strip.sheet.focus = Some(index);
                strip.current = index;
            } else {
                strip.turn_page(index);
            }
            ui.ctx().request_repaint();
            break;
        }
    }
    back
}

fn contact_sheet(ui: &mut Ui, area: Rect, strip: &mut Strip, source: bool) {
    let controls = source || strip.sheet.focus.is_some();
    let bottom = area.bottom() - if controls { 42. } else { 0. };
    let body = Rect::from_min_max(area.min, pos2(area.right(), bottom));
    let back = controls
        && navigation(
            ui,
            Rect::from_min_max(pos2(area.left(), bottom + 8.), area.max),
            strip,
            source,
        );
    if strip.sheet.focus.is_some() {
        detail(ui, body, strip, source, back);
    } else {
        grid(ui, body, strip, source);
    }
}

fn summary(strip: &Strip, video: bool) -> String {
    if video {
        return strip
            .clip
            .clone()
            .unwrap_or_else(|| "Video preview".to_owned());
    }
    let Some(n) = strip.files else {
        return if strip.sheet.found > 0 {
            format!("{} found", quantity(strip.sheet.found, "photo"))
        } else {
            "Reading folder…".to_owned()
        };
    };
    let mut value = quantity(n, "photo");
    if let Some(k) = strip.kept {
        value.push_str(&format!(" · {} kept", count(k)));
    }
    if let Some(bytes) = strip.bytes {
        if bytes >= 1_000_000_000 {
            value.push_str(&format!(" · {:.1} GB", bytes as f64 / 1_000_000_000.));
        } else {
            value.push_str(&format!(" · {:.1} MB", bytes as f64 / 1_000_000.));
        }
    }
    value
}

fn empty(ui: &mut Ui, area: Rect, strip: &Strip, video: bool, selected: bool) {
    let icon = if video { Icon::Video } else { Icon::Photo };
    let (title, description) = if let Some(error) = strip.error.as_deref() {
        ("Preview Unavailable", error)
    } else if strip.loading() {
        if video {
            ("Loading Video", "Finding a preview frame…")
        } else {
            ("Reading Folder", "Looking for supported photos…")
        }
    } else if !selected && video {
        ("No Video Selected", "Choose a video to see a preview.")
    } else if !selected {
        (
            "No Folder Selected",
            "Choose a folder or drop one here to see your photos.",
        )
    } else if strip.files == Some(0) {
        (
            "No Photos Found",
            "Choose a folder containing JPEG, TIFF or RAW photos.",
        )
    } else {
        (
            "Preview Unavailable",
            "Check that the original files are available on this drive.",
        )
    };
    status_page(ui, area, icon, title, description, strip.loading());
}

fn surface(ui: &Ui, r: Rect) {
    ui.painter().rect(
        r,
        12,
        panel(ui),
        Stroke::new(1_f32, line(ui)),
        StrokeKind::Inside,
    );
}

pub fn stage(
    ui: &mut Ui,
    page: usize,
    path: &str,
    strip: &mut Strip,
    video: bool,
    busy: bool,
) -> bool {
    let r = ui.max_rect();
    surface(ui, r);
    let inner = r.shrink(12.);
    let source = page == 3;
    let title = strip
        .sheet
        .focus
        .and_then(|i| strip.tile(i, source).map(|(name, _)| name))
        .or_else(|| Path::new(path).file_name()?.to_str())
        .unwrap_or(if video { "Video" } else { "Photos" });
    let mut right = inner.right();
    let change = if busy {
        false
    } else {
        let button = Rect::from_min_size(pos2(right - 34., inner.top() + 2.), vec2(34., 34.));
        right -= 42.;
        icon_button(
            ui,
            button,
            Icon::Folder,
            if video {
                "Choose Video…"
            } else {
                "Choose Folder…"
            },
            true,
        )
    };
    let live = if source {
        !strip.sheet.tiles.is_empty()
    } else {
        strip.available()
    };
    if strip.loading() && live {
        ui.put(
            Rect::from_min_size(pos2(right - 18., inner.top() + 10.), vec2(18., 18.)),
            egui::Spinner::new().size(16.).color(accent(ui)),
        );
        right -= 26.;
    }
    let row = |top: f32| {
        Rect::from_min_max(
            pos2(inner.left(), inner.top() + top),
            pos2(right, inner.top() + top + 19.),
        )
    };
    text_row(ui, row(0.), title, bold(14.), paper(ui));
    let info = if live {
        summary(strip, video)
    } else {
        path.to_owned()
    };
    text_row(ui, row(21.), &info, FontId::proportional(13.), sub(ui));
    let area = Rect::from_min_max(inner.min + vec2(0., 52.), inner.max);
    if area.height() < 60. {
        return change;
    }
    if !live {
        empty(ui, area, strip, video, !path.is_empty());
    } else if video {
        ui.painter().rect_filled(area, 6, bg(ui));
        photo(ui, &strip.frames[0].1, area, true);
    } else {
        contact_sheet(ui, area, strip, source);
    }
    change
}

pub fn empty_catalogue(ui: &mut Ui, height: f32) {
    let (area, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height.max(150.)), Sense::hover());
    status_page(
        ui,
        area,
        Icon::Folder,
        "No Sources",
        "Scan a folder or drive to see its photos here.",
        false,
    );
}

pub fn compact_sheet(ui: &mut Ui, strip: &mut Strip) {
    if !strip.sheet.tiles.is_empty() || strip.files.is_some_and(|n| n > 0) {
        let height = (ui.available_width() * 0.68).clamp(250., 340.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        surface(ui, r);
        contact_sheet(ui, r.shrink(8.), strip, true);
    } else if strip.loading() || strip.error.is_some() || strip.files == Some(0) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.), Sense::hover());
        empty(ui, r, strip, false, true);
    }
}

pub fn compact(ui: &mut Ui, strip: &mut Strip) {
    if !strip.available() {
        return;
    }
    let height = if strip.sheet.focus.is_some() {
        280.
    } else {
        180.
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    surface(ui, r);
    contact_sheet(ui, r.shrink(8.), strip, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_layout_fits_narrow_and_wide_cards() {
        for size in [vec2(236., 270.), vec2(320., 285.), vec2(750., 395.)] {
            let area = Rect::from_min_size(egui::Pos2::ZERO, size);
            for n in 1..=PAGE {
                let (cols, rows) = sheet_grid(n, area);
                assert!(cols * rows >= n && cols * rows < n + cols);
                assert!(area.width() / cols as f32 >= 60.);
            }
        }
    }

    #[test]
    fn enlarged_photo_retains_framing_and_aspect_ratio() {
        let area = Rect::from_min_size(pos2(30., 40.), vec2(236., 270.));
        for size in [vec2(1080., 1920.), vec2(1920., 1080.), vec2(600., 600.)] {
            let fitted = fitted_rect(area, size);
            assert!(area.expand(0.01).contains_rect(fitted));
            assert!((fitted.aspect_ratio() - size.x / size.y).abs() < 0.001);
        }
    }

    #[test]
    fn checkbox_and_zoom_are_separate_even_when_compact() {
        for (visuals, width) in [
            (egui::Visuals::light(), 260.),
            (egui::Visuals::dark(), 720.),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(visuals);
            let tex = ctx.load_texture(
                "test",
                egui::ColorImage::new([4, 3], Color32::GRAY),
                Default::default(),
            );
            let mut strip = Strip::default();
            strip.picks.scope = crate::selection::Scope::Selected;
            strip.sheet.tiles = vec![("one.jpg".into(), Some(tex)), ("two.jpg".into(), None)];
            strip.files = Some(2);
            let draw = |strip: &mut Strip, events| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 360.))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        contact_sheet(ui, ui.max_rect(), strip, true);
                    });
                });
            };
            let click = |strip: &mut Strip, pos| {
                draw(strip, vec![egui::Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    draw(
                        strip,
                        vec![egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        }],
                    );
                }
            };
            draw(&mut strip, vec![]);
            click(&mut strip, pos2(26., 26.));
            assert_eq!(strip.sheet.focus, None);
            assert!(strip.picks.contains("one.jpg"));
            click(&mut strip, pos2(width / 2. + 22., 26.));
            assert!(strip.picks.contains("two.jpg"));
            click(&mut strip, pos2(80., 100.));
            assert_eq!(strip.sheet.focus, Some(0));
            assert_eq!(strip.picks.len(), 2);
            click(&mut strip, pos2(26., 26.));
            assert_eq!(strip.sheet.focus, Some(0));
            assert!(!strip.picks.contains("one.jpg"));
            strip.picks.locked = true;
            click(&mut strip, pos2(26., 26.));
            assert_eq!(strip.picks.len(), 1);
        }
    }

    #[test]
    fn keyboard_navigation_skips_broken_previews_in_both_themes() {
        for (visuals, width) in [
            (egui::Visuals::light(), 260.),
            (egui::Visuals::dark(), 720.),
        ] {
            let ctx = egui::Context::default();
            ctx.set_visuals(visuals);
            let tex = ctx.load_texture(
                "test",
                egui::ColorImage::new([4, 3], Color32::GRAY),
                Default::default(),
            );
            let mut strip = Strip::default();
            strip.sheet.tiles = vec![
                ("one.jpg".into(), Some(tex.clone())),
                ("two.jpg".into(), None),
                ("three.jpg".into(), Some(tex)),
            ];
            strip.files = Some(3);
            strip.sheet.focus = Some(0);
            for (key, target) in [
                (Key::ArrowRight, Some(2)),
                (Key::ArrowLeft, Some(0)),
                (Key::Escape, None),
            ] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 360.))),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let bounds = ui.max_rect();
                        contact_sheet(ui, bounds, &mut strip, true);
                    });
                });
                assert_eq!(strip.sheet.focus, target);
            }
        }
    }

    #[test]
    fn frame_counts_are_legible() {
        assert_eq!(quantity(1, "keeper"), "1 keeper");
        assert_eq!(quantity(0, "photo"), "0 photos");
        assert_eq!(quantity(1_250_333, "frame"), "1,250,333 frames");
    }
}
