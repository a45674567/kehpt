//! Photo stage. Empty slots are drawn in code and never stand in for a real exposure.
use crate::{horizon::*, strip::Strip, ACCENT, INK};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, TextureHandle, Ui,
};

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
fn photo(ui: &Ui, tex: &TextureHandle, r: Rect, corner: u8, angle: f32) {
    let ratio = r.aspect_ratio() / tex.aspect_ratio();
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(ratio.min(1.), (1. / ratio).min(1.)));
    let img = egui::Image::new(tex)
        .uv(uv)
        .fit_to_exact_size(r.size())
        .maintain_aspect_ratio(false);
    if angle == 0. {
        img.corner_radius(corner)
    } else {
        img.rotate(angle, vec2(0.5, 0.5))
    }
    .paint_at(ui, r);
}
fn fan(ui: &Ui, r: Rect, strip: &Strip) {
    let p = ui.painter_at(r);
    let width = (r.width() * 0.59).min(r.height() * 1.24);
    let h = width * 0.67;
    let loaded = strip.frames.len();
    for (i, dx, dy, angle) in [
        (2, -0.24, -0.04, -0.24f32),
        (1, 0.24, -0.06, 0.24),
        (0, 0., 0.10, -0.055),
    ] {
        if loaded > 0 && i >= loaded {
            continue;
        }
        let center = r.center() + vec2(dx * width, dy * h);
        let rot = egui::emath::Rot2::from_angle(angle);
        let at = |x: f32, y: f32| center + rot * vec2(x * width, y * h);
        let poly = |a: f32, b: f32, c: f32, d: f32, col: Color32, stroke: Stroke| {
            p.add(egui::Shape::convex_polygon(
                vec![at(a, b), at(c, b), at(c, d), at(a, d)],
                col,
                stroke,
            ));
        };
        for j in 0..9 {
            let offset = j as f32 * 0.004;
            poly(
                -0.5 - offset,
                -0.46 - offset,
                0.5 + offset,
                0.54 + offset,
                Color32::from_black_alpha(13),
                Stroke::NONE,
            );
        }
        if loaded > 0 {
            poly(-0.51, -0.515, 0.51, 0.515, PAPER, Stroke::NONE);
            photo(
                ui,
                &strip.frames[(strip.current + i) % loaded].1,
                Rect::from_center_size(center, vec2(width, h)),
                0,
                angle,
            );
        } else {
            // A three-piece illustration in the kit's ink, paper and butter colours.
            let outline = Stroke::new(1.4_f32, Color32::from_gray(109));
            poly(
                -0.5,
                -0.5,
                0.5,
                0.5,
                [PAPER, ACCENT, Color32::from_gray(49)][i],
                outline,
            );
            if i != 0 {
                continue;
            }
            poly(
                -0.467,
                -0.45,
                0.467,
                0.45,
                Color32::from_rgb(33, 34, 36),
                Stroke::NONE,
            );
            for k in 0..17 {
                let t = k as f32 * 0.021;
                let line = (0..=60)
                    .map(|j| {
                        let x = j as f32 * 0.924 / 60. - 0.462;
                        let y = 0.015 + 0.13 * (5.2 * x + t * 2.).sin()
                            - 0.043 * (11. * x + t * 4.).cos()
                            + t;
                        at(x, y.min(0.442))
                    })
                    .collect();
                p.add(egui::Shape::line(
                    line,
                    Stroke::new(
                        1.0_f32,
                        if k == 0 {
                            ACCENT
                        } else {
                            Color32::from_gray(123 - k * 4)
                        },
                    ),
                ));
            }
            p.circle_filled(at(0.21, -0.19), h * 0.115, ACCENT);
            for sign in [-1., 1.] {
                for side in [-1., 1.] {
                    p.add(egui::Shape::line(
                        vec![
                            at(sign * 0.36, side * 0.38),
                            at(sign * 0.42, side * 0.38),
                            at(sign * 0.42, side * 0.29),
                        ],
                        Stroke::new(1.4_f32, PAPER),
                    ));
                }
            }
        }
    }
}

fn thumbs(ui: &mut Ui, r: Rect, strip: &mut Strip) {
    let n = strip.frames.len();
    if n < 2 {
        return;
    }
    let w = ((r.width() + 8.) / n as f32).min(r.height() * 1.7 + 8.);
    for (index, (name, tex)) in strip.frames.iter().enumerate() {
        let tile =
            Rect::from_min_size(r.min + vec2(index as f32 * w, 0.), vec2(w - 8., r.height()));
        photo(ui, tex, tile, 8, 0.);
        let response = ui.interact(tile, ui.id().with(("photo", index)), Sense::click());
        if response.clicked() {
            strip.current = index;
        }
        if index == strip.current || response.hovered() {
            ui.painter().rect_stroke(
                tile,
                8,
                Stroke::new(
                    2.0_f32,
                    if index == strip.current {
                        ACCENT
                    } else {
                        PAPER
                    },
                ),
                egui::StrokeKind::Outside,
            );
        }
        response
            .on_hover_text(name)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
    }
}

fn film(ui: &Ui, area: Rect, strip: &Strip) {
    let p = ui.painter_at(area);
    let unit = (area.width() / 32.).min(area.height() / 21.);
    let center = area.center();
    if let Some((_, tex)) = strip.frames.first() {
        let width = area
            .width()
            .min((area.height() - unit * 2.8) * tex.aspect_ratio());
        let r = Rect::from_center_size(center, vec2(width, width / tex.aspect_ratio()));
        photo(ui, tex, r, 8, 0.);
        return;
    }
    let reel = Rect::from_center_size(center, vec2(30., 19.) * unit);
    p.rect_filled(reel, 10, INK);
    for top in [reel.top() + unit, reel.bottom() - unit] {
        for i in 0..16 {
            let x = reel.left() + (i as f32 + 1.) * reel.width() / 17.;
            p.rect_filled(
                Rect::from_center_size(pos2(x, top), vec2(0.91, 0.62) * unit),
                2,
                RAISED,
            );
        }
    }
    let frame = Rect::from_center_size(center, vec2(26.5, 15.) * unit);
    p.rect_filled(frame, 5, PANEL);
    for i in 0..11 {
        let f = i as f32 / 10.;
        let points = (0..=100)
            .map(|x| {
                let t = x as f32 / 100.;
                let y = 0.42 + 0.28 * f + (t * 5.8 + f * 0.61).cos() * 0.14;
                pos2(
                    frame.left() + frame.width() * t,
                    frame.top() + frame.height() * y,
                )
            })
            .collect();
        p.add(egui::Shape::line(
            points,
            Stroke::new(
                1.0_f32,
                if i == 0 {
                    ACCENT
                } else {
                    SUB.gamma_multiply(0.55)
                },
            ),
        ));
    }
    p.circle_filled(center, 2.65 * unit, ACCENT);
    p.add(egui::Shape::convex_polygon(
        vec![
            center + vec2(-0.7, -1.16) * unit,
            center + vec2(1.3, 0.) * unit,
            center + vec2(-0.7, 1.16) * unit,
        ],
        INK,
        Stroke::NONE,
    ));
}

fn page_arrow(ui: &mut Ui, rect: Rect, next: bool, enabled: bool) -> bool {
    let response = ui.interact(rect, ui.id().with(("sheet-arrow", next)), Sense::click());
    let label = if next { "Next page" } else { "Previous page" };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let hover = enabled && response.hovered();
    let center = rect.center();
    let dx = if next { 2.5 } else { -2.5 };
    let p = ui.painter();
    p.circle_filled(center, 16., if hover { PAPER } else { RAISED });
    let color = if hover {
        INK
    } else if enabled {
        PAPER
    } else {
        SUB.gamma_multiply(0.4)
    };
    p.add(egui::Shape::line(
        vec![
            center + vec2(-dx, -5.),
            center + vec2(dx, 0.),
            center + vec2(-dx, 5.),
        ],
        Stroke::new(1.8_f32, color),
    ));
    if !enabled {
        return false;
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked()
}

fn sheet_grid(n: usize, area: Rect) -> (usize, usize) {
    let columns = match n {
        0 | 1 => 1,
        2 | 4 => 2,
        3 if area.aspect_ratio() < 0.95 => 2,
        3 | 5 | 6 => 3,
        _ if area.aspect_ratio() < 1.1 => 3,
        _ => 4,
    };
    (columns, n.max(1).div_ceil(columns))
}

// A grid click changes magnification only. Every card file remains eligible for
// import, including a RAW with no supported thumbnail or a damaged preview.
fn contact_sheet(ui: &mut Ui, area: Rect, strip: &mut Strip) {
    let sheet = &mut strip.sheet;
    let count_on_page = strip.files.map_or(crate::strip::PAGE, |n| {
        n.saturating_sub(sheet.offset).min(crate::strip::PAGE)
    });
    let grid = Rect::from_min_max(area.min, area.max - vec2(0., 48.));
    let p = ui.painter().clone();
    let base = pos2(area.left(), area.bottom() - 17.);
    let focus = sheet.focus.and_then(|i| sheet.tiles.get(i));
    let caption = if let Some((name, Some(tex))) = focus {
        let size = tex.size_vec2();
        let scale = (grid.width() / size.x).min(grid.height() / size.y);
        let fit = Rect::from_center_size(grid.center(), size * scale);
        p.rect_filled(grid, 10, INK);
        photo(ui, tex, fit, 6, 0.);
        let response = ui.interact(grid, ui.id().with("fit-preview"), Sense::click());
        if response
            .on_hover_cursor(egui::CursorIcon::ZoomOut)
            .clicked()
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            sheet.focus = None;
        }
        format!("Back to grid   ·   {name}")
    } else {
        let (columns, rows) = sheet_grid(count_on_page, grid);
        let gap = if grid.width() < 395. { 5. } else { 8. };
        let step = vec2(
            (grid.width() + gap) / columns as f32,
            (grid.height() + gap) / rows as f32,
        );
        for i in 0..count_on_page {
            let corner =
                grid.min + vec2((i % columns) as f32 * step.x, (i / columns) as f32 * step.y);
            let tile = Rect::from_min_size(corner, step - vec2(gap, gap));
            if let Some((name, Some(tex))) = sheet.tiles.get(i) {
                photo(ui, tex, tile, 7, 0.);
                let response = ui.interact(tile, ui.id().with(("enlarge", i)), Sense::click());
                if response.hovered() || response.has_focus() {
                    p.rect_stroke(
                        tile,
                        7,
                        Stroke::new(1.6_f32, PAPER),
                        egui::StrokeKind::Outside,
                    );
                }
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
                });
                if response
                    .on_hover_cursor(egui::CursorIcon::ZoomIn)
                    .on_hover_text(name)
                    .clicked()
                {
                    sheet.focus = Some(i);
                }
            } else {
                p.rect_filled(tile, 7, RAISED);
                let missing = sheet.tiles.get(i);
                let label = if let Some((name, _)) = missing {
                    ui.interact(tile, ui.id().with(("unreadable", i)), Sense::hover())
                        .on_hover_text(format!("{name} · Preview unavailable"));
                    if tile.width() < 90. {
                        "–".to_owned()
                    } else {
                        "No preview".to_owned()
                    }
                } else {
                    count(sheet.offset + i + 1)
                };
                p.text(
                    tile.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(12.),
                    SUB,
                );
            }
        }
        if let Some(n) = strip.files {
            format!(
                "{}–{} of {}   ·   {}",
                count(sheet.offset + 1),
                count(sheet.offset + count_on_page),
                count(n),
                if sheet.tiles.len() < count_on_page && strip.error.is_none() {
                    "Loading…"
                } else if sheet.tiles.iter().any(|(_, tex)| tex.is_some()) {
                    "Click to enlarge"
                } else {
                    "Previews unavailable"
                }
            )
        } else {
            format!("Finding photos…   {} found", count(sheet.found))
        }
    };
    let label_rect = Rect::from_min_size(base - vec2(0., 16.), vec2(area.width() - 90., 32.));
    let back = sheet.focus.is_some();
    p.text(
        base,
        Align2::LEFT_CENTER,
        short(&caption, (label_rect.width() / 8.) as usize),
        FontId::proportional(13.),
        if back { MINT } else { SUB },
    );
    if back
        && ui
            .interact(label_rect, ui.id().with("back-to-grid"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    {
        sheet.focus = None;
    }
    let offset = sheet.offset;
    for next in [false, true] {
        let center = pos2(area.right() - if next { 17. } else { 59. }, base.y);
        let enabled = if next {
            strip.files.is_some_and(|n| offset + crate::strip::PAGE < n)
        } else {
            offset > 0
        };
        let shortcut = !ui.ctx().wants_keyboard_input()
            && ui.is_enabled()
            && enabled
            && ui.input(|i| {
                i.key_pressed(if next {
                    egui::Key::PageDown
                } else {
                    egui::Key::PageUp
                })
            });
        if page_arrow(
            ui,
            Rect::from_center_size(center, vec2(34., 34.)),
            next,
            enabled,
        ) || shortcut
        {
            strip.turn_page(if next {
                offset + crate::strip::PAGE
            } else {
                offset.saturating_sub(crate::strip::PAGE)
            });
            ui.ctx().request_repaint();
            break;
        }
    }
}

fn import_source(
    ui: &mut Ui,
    inner: Rect,
    path: &str,
    status: &str,
    strip: &mut Strip,
    busy: bool,
) -> bool {
    let p = ui.painter();
    let button = Rect::from_min_size(inner.right_top() - vec2(108., 0.), vec2(108., 35.));
    let response = ui.interact(
        button,
        ui.id().with("change-card"),
        if busy { Sense::hover() } else { Sense::click() },
    );
    let title = "Change folder";
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, !busy, title));
    p.rect_filled(button, 20, if response.hovered() { LINE } else { RAISED });
    p.text(
        button.center(),
        Align2::CENTER_CENTER,
        title,
        bold(13.),
        if busy { SUB } else { PAPER },
    );
    let title_width = ((inner.width() - 125.) / 11.) as usize;
    p.text(
        inner.left_top(),
        Align2::LEFT_TOP,
        short(basename(path), title_width),
        bold(19.),
        PAPER,
    );
    let detail = strip.error.as_deref().unwrap_or(status);
    let status_color = if strip.error.is_some() {
        ui.visuals().error_fg_color
    } else {
        MINT
    };
    p.text(
        inner.left_top() + vec2(0., 27.),
        Align2::LEFT_TOP,
        short(detail, ((inner.width() - 110.) / 7.5) as usize),
        FontId::proportional(13.),
        status_color,
    );
    contact_sheet(
        ui,
        Rect::from_min_max(inner.min + vec2(0., 58.), inner.max),
        strip,
    );
    !busy
        && response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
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
    let p = ui.painter().clone();
    p.rect(
        r,
        23,
        PANEL,
        Stroke::new(1.0_f32, RAISED),
        egui::StrokeKind::Inside,
    );
    let import = page == 3;
    let live = strip.available();
    let pad = (r.width() * 0.05).clamp(16., 34.);
    let inner = r.shrink(pad);
    let caption = if video {
        "SDR video"
    } else if import {
        "Import source"
    } else {
        "Current shoot"
    };
    let status = if video {
        strip.clip.clone().unwrap_or_else(|| {
            if strip.loading() {
                "Reading clip…".into()
            } else {
                caption.into()
            }
        })
    } else if let Some(n) = strip.files {
        let mut t = quantity(n, "photo");
        if let Some(k) = strip.kept {
            t.push_str(&format!("   ·   {} kept", count(k)));
        }
        if let Some(bytes) = strip.bytes {
            t.push_str(&format!("   ·   {:.1} MB", bytes as f64 / 1_000_000.));
        }
        t
    } else if import && strip.sheet.found > 0 {
        format!("{} found", quantity(strip.sheet.found, "photo"))
    } else if strip.loading() {
        "Reading folder…".into()
    } else {
        caption.into()
    };
    if import
        && !path.is_empty()
        && (!strip.sheet.tiles.is_empty() || strip.files.is_some_and(|n| n > 0))
    {
        return import_source(ui, inner, path, &status, strip, busy);
    }
    let badge = Rect::from_min_size(
        inner.min,
        vec2((status.len() as f32 * 7.5 + 44.).min(inner.width()), 36.),
    );
    let thumb_height = if strip.frames.len() > 1 {
        (r.width() / 10.).min(74.) + 18.
    } else {
        0.
    };
    let bottom = inner.bottom() - thumb_height;
    let hero = live && !import && !video;
    if hero {
        let (name, tex) = &strip.frames[strip.current];
        photo(ui, tex, r, 23, 0.);
        let mut shade = egui::Mesh::default();
        // Match the circular corners of the photo when fading the bottom edge.
        for i in 0..=12 {
            let t = (i as f32 - 1.) / 11. * std::f32::consts::FRAC_PI_2;
            let (y, a, inset) = if i == 0 {
                (r.bottom() - r.height().min(320.), 0, 0.)
            } else {
                (r.bottom() - 23. + 23. * t.sin(), 222, 23. * (1. - t.cos()))
            };
            for x in [r.left() + inset, r.right() - inset] {
                shade.colored_vertex(pos2(x, y), Color32::from_black_alpha(a));
            }
            let v = i * 2;
            if v >= 2 {
                shade.add_triangle(v - 2, v - 1, v);
                shade.add_triangle(v - 1, v + 1, v);
            }
        }
        p.add(shade);
        p.text(
            pos2(inner.left(), bottom - 4.),
            Align2::LEFT_BOTTOM,
            short(name, (inner.width() / 9.) as usize),
            FontId::proportional(14.),
            PAPER,
        );
    } else {
        let art = Rect::from_min_max(
            pos2(inner.left(), badge.bottom() + 6.),
            pos2(inner.right(), bottom - 115.),
        );
        if art.height() > 90. {
            if video {
                film(ui, art, strip);
                if !live
                    && ui
                        .interact(art, ui.id().with("open-clip"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    return true;
                }
            } else {
                fan(ui, art, strip);
            }
        }
    }
    p.rect_filled(badge, 20, Color32::from_black_alpha(130));
    p.circle_filled(
        badge.left_center() + vec2(17., 0.),
        3.5,
        if strip.files.is_some_and(|n| n > 0) {
            MINT
        } else {
            SUB
        },
    );
    p.text(
        badge.left_center() + vec2(30., 0.),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(14.),
        PAPER,
    );
    let title = if path.is_empty() {
        if video {
            "Drop a clip here"
        } else if import {
            "Drop a card folder here"
        } else {
            "Drop a shoot here"
        }
    } else {
        basename(path)
    };
    let size = if hero {
        (inner.width() / 10.).min(70.)
    } else {
        (inner.width() / 16.).clamp(19., 30.)
    };
    let heading = short(title, (inner.width() / (size * 0.62)) as usize);
    p.text(
        pos2(inner.left(), bottom - if hero { 29. } else { 80. }),
        Align2::LEFT_BOTTOM,
        heading,
        bold(size),
        PAPER,
    );
    if thumb_height > 0. {
        thumbs(
            ui,
            Rect::from_min_max(pos2(inner.left(), bottom + 18.), inner.max),
            strip,
        );
    }
    if hero {
        return false;
    }
    let msg = if let Some(e) = &strip.error {
        e.clone()
    } else if video {
        if path.is_empty() {
            "Choose an SDR video for your review copy.".into()
        } else if strip.loading() {
            "Finding a preview frame…".into()
        } else if !live {
            "No preview available.".into()
        } else {
            "Source frame · Before stabilisation and colour".into()
        }
    } else if path.is_empty() {
        if import {
            "Or choose a folder on your computer."
        } else {
            "Choose an existing folder to see your photos."
        }
        .into()
    } else if strip.files == Some(0) {
        "No supported photos found.".into()
    } else if !live && !strip.loading() {
        "Preview unavailable.".into()
    } else {
        path.into()
    };
    p.text(
        pos2(inner.left(), bottom - 55.),
        Align2::LEFT_BOTTOM,
        short(&msg, (inner.width() / 8.) as usize),
        FontId::proportional(14.),
        SUB,
    );
    let button = Rect::from_min_size(pos2(inner.left(), bottom - 38.), vec2(163., 38.));
    let resp = ui.interact(button, ui.id().with("browse"), Sense::click());
    let title = if video {
        if path.is_empty() {
            "Choose clip"
        } else {
            "Change clip"
        }
    } else if !path.is_empty() {
        "Change folder"
    } else if import {
        "Choose source"
    } else {
        "Choose shoot"
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), title));
    p.rect_filled(
        button,
        23,
        if path.is_empty() && !resp.hovered() {
            ACCENT
        } else {
            PAPER
        },
    );
    symbol(&p, 6, button.left_center() + vec2(23., 0.), INK);
    p.text(
        button.center() + vec2(10., 0.),
        Align2::CENTER_CENTER,
        title,
        bold(14.),
        INK,
    );
    resp.on_hover_text(msg)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

pub fn empty_catalogue(ui: &mut Ui, height: f32) {
    if height < 285. {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    let mid = r.center();
    let unit = (r.width() / 5.2).min(height / 3.6);
    for i in 0..3 {
        for j in 0..3 {
            let at = mid + vec2((j as f32 - 1.) * unit * 1.3, (i as f32 - 1.) * unit);
            let rect = Rect::from_center_size(at, vec2(unit * 1.17, unit * 0.85));
            let active = i == 1 && j == 1;
            let ink = if active { INK } else { Color32::from_gray(102) };
            p.rect(
                rect,
                10,
                if active { ACCENT } else { RAISED },
                Stroke::new(1.0_f32, LINE),
                egui::StrokeKind::Inside,
            );
            let mut path = Vec::new();
            for x in 0..=42 {
                let dx = x as f32 / 42. - 0.5;
                let b = (dx * 5. + j as f32 - i as f32 * 0.6).cos() * 0.11;
                path.push(at + vec2(dx * unit, (0.12 + b) * unit));
            }
            p.add(egui::Shape::line(path, Stroke::new(1.4_f32, ink)));
            p.circle_filled(
                at + vec2((j as f32 - 1.25) * unit * 0.15, -unit * 0.16),
                unit * 0.083,
                ink,
            );
        }
    }
}
pub fn compact_sheet(ui: &mut Ui, strip: &mut Strip) {
    if !strip.sheet.tiles.is_empty() || strip.files.is_some_and(|n| n > 0) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.), Sense::hover());
        contact_sheet(ui, r, strip);
    } else if strip.loading() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Finding photos…");
        });
    } else if let Some(error) = &strip.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    } else if strip.files == Some(0) {
        ui.label("No supported photos found.");
    }
}

pub fn compact(ui: &mut Ui, strip: &mut Strip) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::hover());
    if strip.frames.len() == 1 {
        photo(
            ui,
            &strip.frames[0].1,
            Rect::from_min_size(r.min, vec2(95., 62.)),
            6,
            0.,
        );
    } else {
        thumbs(ui, r, strip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sheet_layout_fits_narrow_and_wide_cards() {
        for size in [vec2(320., 285.), vec2(750., 395.)] {
            let area = Rect::from_min_size(egui::Pos2::ZERO, size);
            for n in 1..=crate::strip::PAGE {
                let (cols, rows) = sheet_grid(n, area);
                assert!(cols * rows >= n && cols * rows < n + cols);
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
