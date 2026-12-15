//! Visual language from the supplied Kehpt desktop mockup.
use super::{ACCENT, INK};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontFamily, FontId, Rect, RichText, Stroke, Ui,
};

pub const BG: Color32 = Color32::from_rgb(17, 18, 19);
pub const PANEL: Color32 = Color32::from_rgb(28, 29, 31);
pub const RAISED: Color32 = Color32::from_rgb(42, 43, 46);
pub const LINE: Color32 = Color32::from_rgb(59, 60, 64);
pub const PAPER: Color32 = Color32::from_rgb(246, 246, 243);
pub const SUB: Color32 = Color32::from_rgb(176, 177, 182);
pub const MINT: Color32 = Color32::from_rgb(148, 228, 195);

#[cfg(not(target_os = "macos"))]
pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!(
        "../../../tools/desktop/icons/App-Primary-256.png"
    ))
    .expect("bundled app icon")
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Semibold".into()))
}
pub fn install(ctx: &egui::Context) -> egui::TextureHandle {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("Inter", include_bytes!("../Inter-Latin.ttf").as_slice()),
        (
            "Serif",
            include_bytes!("../InstrumentSerif-Italic.ttf").as_slice(),
        ),
        (
            "Semibold",
            include_bytes!("../Inter-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(bytes).into());
        let family = if name == "Inter" {
            FontFamily::Proportional
        } else {
            FontFamily::Name(name.into())
        };
        let mut list = fonts.families[&FontFamily::Proportional].clone();
        list.insert(0, name.into());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
    let mut s = (*ctx.style()).clone();
    s.visuals = egui::Visuals::dark();
    let v = &mut s.visuals;
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = PANEL;
    v.faint_bg_color = PANEL;
    v.selection.bg_fill = Color32::from_gray(75);
    v.selection.stroke = Stroke::new(2.0_f32, PAPER);
    v.hyperlink_color = MINT;
    v.slider_trailing_fill = true;
    v.error_fg_color = Color32::from_rgb(255, 171, 148);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, PAPER);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, RAISED);
    for (w, fill, outline) in [
        (&mut v.widgets.inactive, RAISED, Color32::from_gray(76)),
        (&mut v.widgets.hovered, LINE, SUB),
        (&mut v.widgets.active, LINE, PAPER),
    ] {
        w.fg_stroke = Stroke::new(2.0_f32, PAPER);
        w.bg_stroke = Stroke::new(1.0_f32, outline);
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.corner_radius = 4.into();
        w.expansion = 0.;
    }
    s.spacing.item_spacing = vec2(9., 10.);
    s.spacing.button_padding = vec2(14., 7.);
    s.spacing.interact_size.y = 32.;
    s.spacing.icon_width = 18.;
    s.spacing.icon_spacing = 9.;
    s.text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(15.));
    s.text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.));
    ctx.set_style(s);
    let img = image::load_from_memory(include_bytes!("../Signature-Reverse.png"))
        .unwrap()
        .thumbnail(480, 150)
        .into_rgba8();
    ctx.load_texture(
        "Kehpt",
        egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            &img,
        ),
        egui::TextureOptions::LINEAR,
    )
}
pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(14.).color(SUB));
}
pub fn label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(15.)));
}
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, RAISED))
        .corner_radius(17)
        .inner_margin(18)
}
pub fn choice(ui: &mut Ui, text: &str, on: bool) -> bool {
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .color(if on { INK } else { PAPER })
                .font(if on {
                    bold(14.)
                } else {
                    FontId::proportional(14.)
                }),
        )
        .corner_radius(24)
        .stroke(Stroke::new(1.0_f32, if on { PAPER } else { LINE }))
        .fill(if on { PAPER } else { PANEL }),
    )
    .clicked()
}
pub fn action(ui: &mut Ui, text: &str, enabled: bool, strong: bool) -> bool {
    let bright = enabled && strong && ui.is_enabled();
    let fill = if bright {
        ACCENT
    } else if enabled {
        RAISED
    } else {
        PANEL
    };
    let fg = if bright {
        INK
    } else if enabled {
        PAPER
    } else {
        SUB
    };
    let button = egui::Button::new(
        RichText::new(if bright {
            format!("{text}       ")
        } else {
            text.to_owned()
        })
        .font(bold(15.))
        .color(fg),
    )
    .fill(fill)
    .stroke(Stroke::new(1.0_f32, if bright { fill } else { LINE }))
    .corner_radius(26)
    .min_size(vec2(0., 46.));
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 23.;
        let r = ui.add_enabled(enabled, button);
        if bright {
            let point = r.rect.right_center() - vec2(23., 0.);
            let stroke = Stroke::new(1.7_f32, INK);
            ui.painter()
                .line_segment([point - vec2(13., 0.), point], stroke);
            ui.painter().add(egui::Shape::line(
                vec![point - vec2(6., 6.), point, point - vec2(6., -6.)],
                stroke,
            ));
        }
        if r.hovered() {
            ui.painter().rect_stroke(
                r.rect,
                26,
                Stroke::new(1.0_f32, PAPER),
                egui::StrokeKind::Inside,
            );
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    })
    .inner
}

// Each navigation symbol is drawn at the current display scale.
pub fn symbol(p: &egui::Painter, i: usize, c: egui::Pos2, col: Color32) {
    let pen = Stroke::new(1.35_f32, col);
    let line = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            pts.iter().map(|&(x, y)| c + vec2(x, y)).collect(),
            pen,
        ));
    };
    match i {
        0 => {
            line(&[(0., -7.), (8., -3.), (0., 1.), (-8., -3.), (0., -7.)]);
            for y in [0., 3.5] {
                line(&[(-7., y), (0., y + 3.5), (7., y)]);
            }
        }
        1 => {
            for a in [-1., 1.] {
                for b in [-1., 1.] {
                    line(&[(a * 3., b * 7.), (a * 7., b * 7.), (a * 7., b * 3.)]);
                }
            }
        }
        2 => {
            line(&[(-7., -2.), (7., -7.), (2., 7.), (-1., 1.), (-7., -2.)]);
            line(&[(-1., 1.), (7., -7.)]);
        }
        3 => {
            line(&[
                (-4., -5.),
                (-7., -5.),
                (-7., 6.),
                (7., 6.),
                (7., -5.),
                (4., -5.),
            ]);
            line(&[(0., -8.), (0., 2.)]);
            line(&[(-4., -2.), (0., 2.), (4., -2.)]);
        }
        4 => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(14., 14.)),
                2,
                pen,
                egui::StrokeKind::Middle,
            );
            line(&[(-7., 0.), (7., 0.)]);
            line(&[(0., -7.), (0., 7.)]);
        }
        5 => {
            line(&[
                (-2., -3.),
                (2., -7.),
                (5., -7.),
                (7., -5.),
                (7., -2.),
                (3., 2.),
            ]);
            line(&[
                (2., 3.),
                (-2., 7.),
                (-5., 7.),
                (-7., 5.),
                (-7., 2.),
                (-3., -2.),
            ]);
            line(&[(-3., 3.), (3., -3.)]);
        }
        _ => line(&[
            (-8., 6.),
            (-8., -6.),
            (-3., -6.),
            (-1., -4.),
            (6., -4.),
            (6., -1.),
            (9., -1.),
            (6., 6.),
            (-8., 6.),
            (-5., -1.),
            (6., -1.),
        ]),
    }
}
pub fn header(
    ui: &mut Ui,
    logo: &egui::TextureHandle,
    page: &mut usize,
    project: &str,
    enabled: bool,
) -> bool {
    let rect = ui.max_rect();
    let w = rect.width();
    let y = rect.center().y;
    let tiny = w < 940.;
    let compact = w < 1170.;
    let logo_w = if tiny { 80. } else { 116. };
    ui.painter().image(
        logo.id(),
        Rect::from_center_size(
            pos2(if tiny { 56. } else { 85. }, y),
            vec2(logo_w, logo_w / logo.aspect_ratio()),
        ),
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    let widths = if tiny {
        [59., 75., 76., 73., 75., 97.]
    } else if compact {
        [79., 95., 96., 96., 96., 116.]
    } else {
        [90., 107., 110., 108., 103., 133.]
    };
    let size = widths.iter().sum::<f32>() + 8.;
    let nav = Rect::from_center_size(pos2(rect.center().x - 6., y), vec2(size, 46.));
    ui.painter().rect(
        nav,
        24,
        PANEL,
        Stroke::new(1.0_f32, RAISED),
        egui::StrokeKind::Inside,
    );
    let mut x = nav.left() + 4.;
    for i in [3, 0, 1, 2, 4, 5] {
        let name = super::PAGES[i];
        let r = Rect::from_min_size(pos2(x, y - 19.), vec2(widths[i], 38.));
        let response = ui.interact(r, ui.id().with(i), egui::Sense::click());
        if response.clicked() {
            *page = i;
        }
        let on = i == *page;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name)
        });
        if on || response.hovered() {
            ui.painter()
                .rect_filled(r, 22, if on { PAPER } else { RAISED });
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let fg = if on { INK } else { Color32::from_gray(195) };
        if !tiny {
            symbol(
                ui.painter(),
                i,
                r.left_center() + vec2(if compact { 17. } else { 21. }, 0.),
                fg,
            );
        }
        ui.painter().text(
            r.center() + vec2(if tiny { 0. } else { 11. }, 0.),
            Align2::CENTER_CENTER,
            name,
            if on {
                bold(14.)
            } else {
                FontId::proportional(14.)
            },
            fg,
        );
        x += widths[i];
    }
    let width = (rect.right() - nav.right() - 30.).min(205.);
    let r = Rect::from_center_size(pos2(rect.right() - width / 2. - 15., y), vec2(width, 36.));
    let title = if project.is_empty() {
        if tiny {
            "Shoot"
        } else {
            "Open shoot"
        }
    } else {
        basename(project)
    };
    let res = ui.interact(r, ui.id().with("project"), egui::Sense::click());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, title));
    ui.painter().rect(
        r,
        20,
        if res.hovered() { RAISED } else { PANEL },
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );
    symbol(
        ui.painter(),
        6,
        r.left_center() + vec2(19., 0.),
        if project.is_empty() { SUB } else { MINT },
    );
    let t = short(title, ((width - 42.) / 7.7) as usize);
    ui.painter_at(r.shrink(3.)).text(
        r.left_center() + vec2(35., 0.),
        Align2::LEFT_CENTER,
        t,
        FontId::proportional(14.),
        PAPER,
    );
    res.on_hover_text(if project.is_empty() {
        "Open an existing shoot"
    } else {
        project
    })
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
        && enabled
}
pub fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    } else {
        s.into()
    }
}
pub fn basename(s: &str) -> &str {
    std::path::Path::new(s)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(s)
}
pub fn heading(ui: &mut Ui, page: usize) {
    let (lead, accent, detail) = [
        (
            "Choose your",
            "keepers.",
            "Group similar frames and rank the best shots in each burst.",
        ),
        (
            "Review your",
            "shoot.",
            "Compare bursts, rate frames and fine-tune your edits.",
        ),
        (
            "Prepare a",
            "delivery.",
            "Choose what to send and where to save it.",
        ),
        (
            "Bring in a",
            "shoot.",
            "Copy photos into dated folders and verify each copy.",
        ),
        (
            "Find your",
            "photos.",
            "Search your catalogue even when a drive is offline.",
        ),
        (
            "Reconnect",
            "your files.",
            "Restore links after a move. Your originals stay where they are.",
        ),
    ][page];
    ui.horizontal(|ui| {
        ui.set_height(18.);
        let (r, _) = ui.allocate_exact_size(vec2(18., 18.), egui::Sense::hover());
        symbol(ui.painter(), page, r.center(), ACCENT);
        ui.label(
            RichText::new(super::PAGES[page].to_uppercase())
                .font(bold(12.))
                .extra_letter_spacing(2.)
                .color(ACCENT),
        );
    });
    let size = (ui.available_width() / 9.9).clamp(
        30.,
        if ui.ctx().screen_rect().height() < 760. {
            38.
        } else {
            53.
        },
    );
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), size * 1.23),
        egui::Sense::hover(),
    );
    let a = ui.painter().layout(
        lead.into(),
        FontId::proportional(size),
        PAPER,
        f32::INFINITY,
    );
    let b = ui.painter().layout(
        accent.into(),
        FontId::new(size * 1.09, FontFamily::Name("Serif".into())),
        PAPER,
        f32::INFINITY,
    );
    ui.painter().galley(
        r.left_center() - vec2(0., a.size().y / 2.),
        a.clone(),
        PAPER,
    );
    ui.painter().galley(
        r.left_center() + vec2(a.size().x + size * 0.22, -b.size().y / 2.),
        b,
        PAPER,
    );
    note(ui, detail);
    ui.add_space(if ui.ctx().screen_rect().height() < 760. {
        3.
    } else {
        13.
    });
}
pub fn stars(ui: &mut Ui, minimum: &mut u8) {
    ui.label(RichText::new("Minimum stars").strong());
    ui.horizontal_wrapped(|ui| {
        if choice(ui, "Any", *minimum == 0) {
            *minimum = 0;
        }
        for n in 1..=5 {
            let label = format!("{n} or more stars");
            let selected = n <= *minimum;
            let button = egui::Button::new(RichText::new("★").size(23.).color(if selected {
                super::ACCENT
            } else {
                Color32::from_gray(138)
            }))
            .min_size(egui::vec2(34., 34.))
            .frame(false);
            let response = ui.push_id(n, |ui| ui.add(button)).inner;
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    response.enabled(),
                    *minimum == n,
                    &label,
                )
            });
            if response.on_hover_text(label).clicked() {
                *minimum = n;
            }
        }
        if *minimum > 0 {
            ui.weak(format!("{}+", minimum));
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_icon_uses_the_same_horizon_pngs() {
        let ico = include_bytes!("../../../tools/desktop/icon.ico");
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 7, 0]);
        for (index, size) in [16, 24, 32, 48, 64, 128, 256].into_iter().enumerate() {
            let pos = 6 + 16 * index;
            let field = |offset: usize| {
                u32::from_le_bytes(ico[pos + offset..pos + offset + 4].try_into().unwrap()) as usize
            };
            let png =
                std::fs::read(format!("../../tools/desktop/icons/App-Primary-{size}.png")).unwrap();
            assert_eq!(ico[pos] as usize, size % 256);
            assert_eq!(&ico[field(12)..field(12) + field(8)], png);
        }
    }
}
