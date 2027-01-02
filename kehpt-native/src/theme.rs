//! Shared styles for the portable desktop. Colours follow the current view,
//! including popovers opened while the system appearance changes.
use eframe::egui::{
    self, vec2, Align2, Color32, FontFamily, FontId, Frame, Key, Rect, RichText, Stroke,
    ThemePreference, Ui,
};

#[cfg(not(target_os = "macos"))]
pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon/kehpt-256.png"))
        .expect("bundled app icon")
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Heading".into()))
}

fn system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let heading = FontFamily::Name("Heading".into());
    fonts.families.insert(
        heading.clone(),
        fonts.families[&FontFamily::Proportional].clone(),
    );
    #[cfg(target_os = "linux")]
    let paths = [
        [
            "/usr/share/fonts/cantarell/Cantarell-Regular.otf",
            "/usr/share/fonts/cantarell/Cantarell-Bold.otf",
        ],
        [
            "/usr/share/fonts/opentype/cantarell/Cantarell-Regular.otf",
            "/usr/share/fonts/opentype/cantarell/Cantarell-Bold.otf",
        ],
        [
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        ],
        [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ],
    ];
    #[cfg(target_os = "windows")]
    let paths = [[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\seguisb.ttf",
    ]];
    #[cfg(target_os = "macos")]
    let paths = [
        [
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/SFNS.ttf",
        ],
        [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        ],
    ];
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let paths: [[&str; 2]; 0] = [];
    for [regular, strong] in paths {
        let (Ok(body), Ok(title)) = (std::fs::read(regular), std::fs::read(strong)) else {
            continue;
        };
        if [&body, &title]
            .iter()
            .any(|font| ab_glyph::FontRef::try_from_slice(font).is_err())
        {
            continue;
        }
        for (key, family, data) in [
            ("Body", FontFamily::Proportional, body),
            ("Heading", heading.clone(), title),
        ] {
            fonts
                .font_data
                .insert(key.into(), egui::FontData::from_owned(data).into());
            fonts
                .families
                .get_mut(&family)
                .unwrap()
                .insert(0, key.into());
        }
        break;
    }
    for (name, family, data) in [
        (
            "Inter",
            FontFamily::Proportional,
            include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice(),
        ),
        (
            "Inter SemiBold",
            heading,
            include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_static(data).into());
        fonts
            .families
            .get_mut(&family)
            .unwrap()
            .insert(0, name.into());
    }
    ctx.set_fonts(fonts);
}
pub fn photo_background(visuals: &egui::Visuals) -> Color32 {
    Color32::from_gray(if visuals.dark_mode { 29 } else { 220 })
}

pub fn bg(ui: &Ui) -> Color32 {
    ui.visuals().panel_fill
}
pub fn panel(ui: &Ui) -> Color32 {
    ui.visuals().window_fill
}
pub fn raised(ui: &Ui) -> Color32 {
    ui.visuals().widgets.inactive.weak_bg_fill
}
pub fn line(ui: &Ui) -> Color32 {
    ui.visuals().widgets.noninteractive.bg_stroke.color
}
pub fn paper(ui: &Ui) -> Color32 {
    ui.visuals().text_color()
}
pub fn sub(ui: &Ui) -> Color32 {
    ui.visuals().widgets.noninteractive.fg_stroke.color
}
pub fn success(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(143, 240, 164)
    } else {
        Color32::from_rgb(21, 113, 61)
    }
}
pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().hyperlink_color
}
pub fn accent_bg(ui: &Ui) -> Color32 {
    ui.visuals().selection.bg_fill
}
pub fn on_accent(_ui: &Ui) -> Color32 {
    Color32::WHITE
}

pub fn install(ctx: &egui::Context) {
    system_fonts(ctx);
    ctx.options_mut(|opt| opt.fallback_theme = egui::Theme::Light);
    appearance(ctx, false);
}
pub fn appearance(ctx: &egui::Context, high: bool) {
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        let color = |light: u32, dark: u32| {
            let [_, r, g, b] = (if v.dark_mode { dark } else { light }).to_be_bytes();
            Color32::from_rgb(r, g, b)
        };
        let fg = if high {
            color(0, 0xffffff)
        } else {
            color(0x242424, 0xdcdcdc)
        };
        let muted = if high { fg } else { color(0x525252, 0xb8b8b8) };
        let border = if high { fg } else { color(0xd4d4d4, 0x474747) };
        let accent = color(0x242424, 0xeeeeee);
        let fill = color(0x4a4a4a, 0x515151);
        let control = color(0xe4e4e4, 0x242424);
        let hover = color(0xd6d6d6, 0x505050);
        let active = color(0xcccccc, 0x434343);
        v.panel_fill = if high {
            color(0xffffff, 0)
        } else {
            color(0xf4f4f4, 0x2d2d2d)
        };
        v.window_fill = color(0xffffff, 0x343434);
        v.faint_bg_color = color(0xebebeb, 0x232323);
        v.extreme_bg_color = color(0xffffff, 0x242424);
        v.error_fg_color = color(0xb01b26, 0xff9b93);
        v.hyperlink_color = accent;
        v.override_text_color = Some(fg);
        v.selection.bg_fill = fill;
        v.selection.stroke = Stroke::new(2_f32, Color32::WHITE);
        v.slider_trailing_fill = false;
        v.window_stroke = Stroke::new(1_f32, border);
        v.window_corner_radius = 6.into();
        v.menu_corner_radius = 6.into();
        v.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, muted);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, border);
        for (w, fill, outline) in [
            (&mut v.widgets.inactive, control, border),
            (&mut v.widgets.hovered, hover, accent),
            (&mut v.widgets.active, active, accent),
            (&mut v.widgets.open, active, border),
        ] {
            w.fg_stroke = Stroke::new(1.8_f32, fg);
            w.bg_stroke = Stroke::new(if high { 2_f32 } else { 1_f32 }, outline);
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.corner_radius = 4.into();
            w.expansion = 0.;
        }
        s.spacing.item_spacing = vec2(8., 10.);
        s.spacing.button_padding = vec2(12., 6.);
        s.spacing.interact_size.y = 34.;
        s.spacing.icon_width = 18.;
        s.spacing.icon_spacing = 8.;
        s.spacing.slider_rail_height = 2.;
        s.spacing.window_margin = 16.into();
        s.spacing.menu_margin = 8.into();
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(13.));
        s.text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(13.));
        s.text_styles.insert(egui::TextStyle::Heading, bold(20.));
    });
}

pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(13.).color(sub(ui)));
}
pub fn label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(14.)));
}
pub fn card(ui: &Ui) -> Frame {
    Frame::new()
        .fill(panel(ui))
        .stroke(Stroke::new(1_f32, line(ui)))
        .corner_radius(12)
        .inner_margin(16)
}
/// Keep the native egui check control and its focus and selection semantics.
/// Buttons and checkboxes share visuals by default, so scope the square corners.
pub fn check(ui: &mut Ui, value: &mut bool, text: &str) -> egui::Response {
    ui.scope(|ui| {
        let selected = *value;
        let outline = sub(ui);
        let normal = panel(ui);
        let focus = accent(ui);
        let fill = accent_bg(ui);
        let fg = paper(ui);
        let w = &mut ui.visuals_mut().widgets;
        for (style, edge) in [
            (&mut w.inactive, outline),
            (&mut w.hovered, focus),
            (&mut w.active, focus),
        ] {
            style.corner_radius = 5.into();
            style.bg_fill = if selected { fill } else { normal };
            style.bg_stroke = Stroke::new(1.5_f32, if selected { fill } else { edge });
            style.fg_stroke = Stroke::new(2_f32, Color32::WHITE);
        }
        let response = ui.checkbox(
            value,
            RichText::new(text)
                .color(fg)
                .font(FontId::proportional(14.)),
        );
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect.expand(2.),
                6,
                Stroke::new(2_f32, focus),
                egui::StrokeKind::Outside,
            );
        }
        response
    })
    .inner
}

pub fn choice(ui: &mut Ui, text: &str, on: bool) -> bool {
    let button =
        egui::Button::new(RichText::new(text).color(if on { accent(ui) } else { paper(ui) }))
            .fill(if on { panel(ui) } else { raised(ui) })
            .stroke(Stroke::new(
                if on { 2_f32 } else { 1_f32 },
                if on { accent(ui) } else { line(ui) },
            ));
    let r = ui.add(button);
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, r.enabled(), on, text)
    });
    r.clicked()
}
pub fn action(ui: &mut Ui, text: &str, enabled: bool, strong: bool) -> bool {
    let button = if strong && enabled && ui.is_enabled() {
        egui::Button::new(RichText::new(text).color(on_accent(ui))).fill(accent_bg(ui))
    } else {
        egui::Button::new(text)
    };
    ui.add_enabled(enabled, button).clicked()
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
pub fn stars(ui: &mut Ui, minimum: &mut u8) {
    ui.label(RichText::new("Minimum stars").strong());
    ui.horizontal_wrapped(|ui| {
        if choice(ui, "Any", *minimum == 0) {
            *minimum = 0;
        }
        for n in 1..=5 {
            let label = format!("{n} or more stars");
            let selected = n <= *minimum;
            let button = egui::Button::new(
                RichText::new(if selected { "★" } else { "☆" })
                    .size(23.)
                    .color(if selected { accent(ui) } else { sub(ui) }),
            )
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

const ORDER: [usize; 6] = [3, 0, 1, 2, 4, 5];

fn destinations(ui: &mut Ui, page: &mut usize, compact: bool) {
    ui.spacing_mut().item_spacing.y = 3.;
    for (index, i) in ORDER.into_iter().enumerate() {
        if i == 4 {
            ui.add_space(7.);
            ui.separator();
            ui.add_space(7.);
        }
        let name = super::PAGES[i];
        let selected = i == *page;
        let (r, response) = ui.allocate_exact_size(
            vec2(ui.available_width().max(155.), 40.),
            egui::Sense::click(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                response.enabled(),
                selected,
                name,
            )
        });
        if selected || response.hovered() {
            let alpha = if selected {
                if ui.visuals().dark_mode {
                    40
                } else {
                    28
                }
            } else {
                14
            };
            ui.painter()
                .rect_filled(r, 8, paper(ui).gamma_multiply(alpha as f32 / 255.));
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                r,
                8,
                Stroke::new(2_f32, accent(ui)),
                egui::StrokeKind::Inside,
            );
        }
        symbol(ui.painter(), i, r.left_center() + vec2(21., 0.), paper(ui));
        ui.painter().text(
            r.left_center() + vec2(42., 0.),
            Align2::LEFT_CENTER,
            name,
            if selected {
                bold(14.)
            } else {
                FontId::proportional(14.)
            },
            paper(ui),
        );
        if response
            .on_hover_text(format!(
                "{name}  ·  {}+{}",
                if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl"
                },
                index + 1
            ))
            .clicked()
        {
            *page = i;
            if compact {
                ui.close_menu();
            }
        }
    }
}

#[derive(Default)]
pub struct Navigation {
    hidden: bool,
    high_contrast: bool,
}

impl Navigation {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        page: &mut usize,
        project: &str,
        enabled: bool,
        studio: bool,
    ) -> bool {
        let mut open = false;
        if enabled {
            ctx.input_mut(|i| {
                for (key, view) in [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                ]
                .into_iter()
                .zip(ORDER)
                {
                    if i.consume_key(egui::Modifiers::COMMAND, key) {
                        *page = view;
                    }
                }
                open = i.consume_key(egui::Modifiers::COMMAND, Key::O);
                if i.consume_key(egui::Modifiers::NONE, Key::F9) {
                    self.hidden = !self.hidden;
                }
            });
        }
        let wide = ctx.screen_rect().width() >= 890.;
        let sidebar = wide && !self.hidden;
        let v = ctx.style().visuals.clone();
        if sidebar {
            egui::SidePanel::left("navigation")
                .resizable(false)
                .exact_width(212.)
                .frame(
                    Frame::new()
                        .fill(v.faint_bg_color)
                        .inner_margin(egui::Margin::symmetric(10, 0)),
                )
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.;
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 48.),
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            ui.label(RichText::new("Kehpt").font(bold(15.)));
                        },
                    );
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_enabled_ui(enabled, |ui| destinations(ui, page, false));
                    });
                });
        }
        let surface = if v.dark_mode {
            v.faint_bg_color
        } else {
            v.window_fill
        };
        let header = Frame::new()
            .fill(surface)
            .inner_margin(egui::Margin::symmetric(10, 0));
        egui::TopBottomPanel::top("header")
            .exact_height(48.)
            .frame(header)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if !sidebar {
                        ui.menu_button("Views", |ui| {
                            ui.set_min_width(172.);
                            ui.add_enabled_ui(enabled, |ui| destinations(ui, page, true));
                        })
                        .response
                        .on_hover_text("Switch View");
                    }
                    let text = if project.is_empty() {
                        "Open Shoot…".into()
                    } else {
                        short(
                            basename(project),
                            if ui.available_width() < 650. { 12 } else { 22 },
                        )
                    };
                    let hint = if project.is_empty() {
                        "Open Shoot"
                    } else {
                        project
                    };
                    if ui
                        .add_enabled(enabled, egui::Button::new(text))
                        .on_hover_text(hint)
                        .clicked()
                    {
                        open = true;
                    }
                    let title = if *page == 1 && studio {
                        "Studio"
                    } else {
                        super::PAGES[*page]
                    };
                    let mid = ui.max_rect().center();
                    if mid.x - ui.cursor().min.x > 52. {
                        ui.painter()
                            .text(mid, Align2::CENTER_CENTER, title, bold(15.), paper(ui));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let menu = ui.menu_button("☰", |ui| self.menu(ui, wide)).response;
                        menu.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Main Menu")
                        });
                        menu.on_hover_text("Main Menu");
                    });
                });
            });
        open
    }

    fn menu(&mut self, ui: &mut Ui, wide: bool) {
        ui.set_min_width(212.);
        label(ui, "Appearance");
        let current = ui.ctx().options(|o| o.theme_preference);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding.x = 9.;
            for (name, pref) in [
                ("System", ThemePreference::System),
                ("Light", ThemePreference::Light),
                ("Dark", ThemePreference::Dark),
            ] {
                if choice(ui, name, current == pref) {
                    ui.ctx().set_theme(pref);
                }
            }
        });
        if check(ui, &mut self.high_contrast, "High Contrast").changed() {
            appearance(ui.ctx(), self.high_contrast);
        }
        let mut visible = !self.hidden;
        if wide && check(ui, &mut visible, "Show Sidebar    F9").changed() {
            self.hidden = !visible;
            ui.close_menu();
        }
        ui.separator();
        label(ui, "Keyboard Shortcuts");
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        egui::Grid::new("keys")
            .spacing(vec2(16., 6.))
            .show(ui, |ui| {
                for (text, keys) in [
                    ("Open shoot", "O"),
                    ("Switch view", "1 to 6"),
                    ("Zoom", "+ or −"),
                ] {
                    note(ui, text);
                    note(ui, format!("{modifier}+{keys}"));
                    ui.end_row();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_follow_sidebar_order_and_respect_modal_lock() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut nav = Navigation::default();
        let mut page = 3;
        for (width, key, enabled, expected, open) in [
            (800., Key::Num2, true, 0, false),
            (1200., Key::Num3, true, 1, false),
            (1200., Key::Num4, false, 1, false),
            (800., Key::O, false, 1, false),
            (1200., Key::Num6, true, 5, false),
            (800., Key::O, true, 5, true),
        ] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 600.))),
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            };
            let mut requested = false;
            let _ = ctx.run(input, |ctx| {
                requested |= nav.show(ctx, &mut page, "", enabled, false);
            });
            assert_eq!(page, expected);
            assert_eq!(requested, open);
        }
    }

    #[test]
    fn web_and_desktop_icons_match() {
        assert_eq!(
            include_bytes!("../../kehpt/ui/favicon.svg").as_slice(),
            include_bytes!("../assets/app-icon/kehpt.svg").as_slice()
        );
    }
}
