//! Adapted from LightCraft crates/ui-egui/src/icons.rs under MIT.
//! Copyright (c) 2026 ArtCraft Team and the LightCraft contributors.
use super::egui;
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Sidebar,
    Search,
    Clear,
    Filter,
    Share,
    Sliders,
    Mask,
    Info,
    GridPhoto,
    Single,
    Survey,
    Compare,
    Star,
    StarFilled,
    BeforeAfter,
    Back,
    Forward,
    Folder,
    Clock,
    Curve,
    Presets,
    Repair,
    FlagPick,
    FlagReject,
    Filmstrip,
    Versions,
}
struct Pen<'a> {
    p: &'a Painter,
    r: Rect,
    s: Stroke,
    k: f32,
}

impl Pen<'_> {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.r.min.x + x * self.k, self.r.min.y + y * self.k)
    }
    /// An open polyline. egui ends strokes square; where a stroke is wide enough on screen for that to
    /// show (2 px), its ends are rounded with a dot — opaque colours only, as a translucent dot would
    /// darken where it overlaps the line.
    fn line(&self, pts: &[(f32, f32)]) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        if self.s.color.a() == 255 && self.s.width * self.p.ctx().pixels_per_point() >= 2.0 {
            for end in [v.first(), v.last()].into_iter().flatten() {
                self.p.circle_filled(*end, self.s.width / 2.0, self.s.color);
            }
        }
        self.p.add(Shape::line(v, self.s));
    }
    fn closed(&self, pts: &[(f32, f32)]) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.pt(*x, *y)).collect();
        self.p.add(Shape::closed_line(v, self.s));
    }
    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.pt(x, y), r * self.k, self.s);
    }
    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p
            .circle_filled(self.pt(x, y), r * self.k, self.s.color);
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32) {
        self.p.rect_stroke(
            Rect::from_min_max(self.pt(x0, y0), self.pt(x1, y1)),
            round * self.k,
            self.s,
            egui::StrokeKind::Middle,
        );
    }
    fn rect_fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32) {
        self.p.rect_filled(
            Rect::from_min_max(self.pt(x0, y0), self.pt(x1, y1)),
            round * self.k,
            self.s.color,
        );
    }
    fn fill_star_shaped(&self, centre: (f32, f32), pts: &[(f32, f32)]) {
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(self.pt(centre.0, centre.1), self.s.color);
        for (x, y) in pts {
            mesh.colored_vertex(self.pt(*x, *y), self.s.color);
        }
        let n = pts.len() as u32;
        for i in 0..n {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        self.p.add(Shape::mesh(mesh));
        self.closed(pts);
    }
    /// A circle drawn as `dashes` equal dashes with equal gaps.
    fn dashed_circle(&self, cx: f32, cy: f32, r: f32, dashes: u32) {
        let step = 360.0 / dashes.max(1) as f32;
        for i in 0..dashes {
            let a = i as f32 * step - 90.0 + step / 4.0;
            // a bare polyline: `Pen::line` adds round caps, which would narrow the gaps on a 2x screen
            let pts = (0..=24)
                .map(|j| {
                    let a = (a + step / 2.0 * j as f32 / 24.0).to_radians();
                    self.pt(cx + r * a.cos(), cy + r * a.sin())
                })
                .collect();
            self.p.add(Shape::line(pts, self.s));
        }
    }
}
fn star_pts(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
    (0..10)
        .map(|i| {
            let a = (-90.0 + i as f32 * 36.0f32).to_radians();
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            (cx + rr * a.cos(), cy + rr * a.sin())
        })
        .collect()
}
pub(super) fn paint(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let k = side / 20.;
    let pen = Pen {
        p,
        r: Rect::from_center_size(rect.center(), vec2(side, side)),
        s: Stroke::new((1.45 * k).max(1.), color),
        k,
    };
    use Icon::*;
    match icon {
        Sidebar => {
            pen.rect(3.0, 4.0, 17.0, 16.0, 1.5);
            pen.line(&[(8.0, 4.0), (8.0, 16.0)]);
        }
        Clear => {
            pen.line(&[(5., 5.), (15., 15.)]);
            pen.line(&[(15., 5.), (5., 15.)]);
        }
        Search => {
            pen.circle(8.5, 8.5, 5.0);
            pen.line(&[(12.2, 12.2), (16.5, 16.5)]);
        }
        Filter => pen.closed(&[
            (3.0, 4.0),
            (17.0, 4.0),
            (11.5, 10.5),
            (11.5, 16.0),
            (8.5, 14.5),
            (8.5, 10.5),
        ]),
        Share => {
            pen.line(&[
                (6.0, 8.0),
                (4.0, 8.0),
                (4.0, 17.0),
                (16.0, 17.0),
                (16.0, 8.0),
                (14.0, 8.0),
            ]);
            pen.line(&[(10.0, 12.0), (10.0, 2.5)]);
            pen.line(&[(6.5, 6.0), (10.0, 2.5), (13.5, 6.0)]);
        }
        Sliders => {
            // two tracks with small solid knobs: rings and a third track crowd it at 10–14 px
            for (y, x) in [(6.5, 12.5), (13.5, 7.5)] {
                pen.line(&[(3.0, y), (17.0, y)]);
                pen.dot(x, y, 1.9);
            }
        }
        Mask => {
            // a solid region inside a dashed selection ring
            pen.dashed_circle(10.0, 10.0, 7.5, 10);
            pen.dot(10.0, 10.0, 3.6);
        }
        Info => {
            pen.circle(10.0, 10.0, 7.5);
            pen.line(&[(10.0, 9.0), (10.0, 14.0)]);
            pen.dot(10.0, 6.3, 0.9);
        }
        GridPhoto => {
            pen.rect_fill(3.0, 4.0, 10.0, 9.5, 0.5);
            pen.rect_fill(11.0, 4.0, 17.0, 9.5, 0.5);
            pen.rect_fill(3.0, 10.5, 8.0, 16.0, 0.5);
            pen.rect_fill(9.0, 10.5, 17.0, 16.0, 0.5);
        }
        Single => pen.rect_fill(3.0, 5.0, 17.0, 15.0, 0.5),
        Survey => {
            pen.rect(2.5, 3.5, 9.0, 9.0, 1.0);
            pen.rect(11.0, 3.5, 17.5, 9.0, 1.0);
            pen.rect(2.5, 11.0, 9.0, 16.5, 1.0);
            pen.rect(11.0, 11.0, 17.5, 16.5, 1.0);
        }
        Compare => {
            pen.rect_fill(2.0, 5.0, 8.8, 15.0, 0.5);
            pen.rect_fill(11.2, 5.0, 18.0, 15.0, 0.5);
        }
        Star => pen.closed(&star_pts(10.0, 10.5, 7.5)),
        StarFilled => pen.fill_star_shaped((10.0, 10.5), &star_pts(10.0, 10.5, 7.5)),
        BeforeAfter => {
            pen.rect(3.0, 4.0, 17.0, 16.0, 1.0);
            pen.line(&[(10.0, 2.5), (10.0, 17.5)]);
            pen.rect_fill(10.0, 4.0, 17.0, 16.0, 0.5);
        }
        Forward => pen.line(&[(7.5, 5.0), (12.5, 10.0), (7.5, 15.0)]),
        Back => pen.line(&[(12.5, 5.0), (7.5, 10.0), (12.5, 15.0)]),
        Folder => pen.closed(&[
            (2.5, 5.0),
            (8.0, 5.0),
            (9.5, 7.0),
            (17.5, 7.0),
            (17.5, 15.5),
            (2.5, 15.5),
        ]),
        Clock => {
            pen.circle(10.0, 10.0, 7.0);
            pen.line(&[(10.0, 5.5), (10.0, 10.0), (13.5, 11.5)]);
        }
        Curve => {
            pen.rect(3.0, 3.0, 17.0, 17.0, 1.5);
            let pts: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let y = t * t * (3.0 - 2.0 * t);
                    (4.5 + 11.0 * t, 15.5 - 11.0 * y)
                })
                .collect();
            pen.line(&pts);
        }
        Presets => {
            pen.circle(8., 8., 5.6);
            pen.circle(12., 12., 5.6);
        }
        Repair => {
            pen.closed(&[(2., 12.), (12., 2.), (18., 8.), (9., 17.), (7., 17.)]);
            pen.line(&[(6., 8.), (12., 14.)]);
            pen.line(&[(9., 17.), (18., 17.)]);
        }
        FlagPick | FlagReject => {
            pen.line(&[
                (4., 18.),
                (4., 3.),
                (16., 3.),
                (13., 7.),
                (16., 11.),
                (4., 11.),
            ]);
            if icon == FlagReject {
                pen.line(&[(11., 14.), (15., 18.)]);
                pen.line(&[(15., 14.), (11., 18.)]);
            }
        }
        Filmstrip => {
            pen.rect(2., 4., 18., 16., 1.);
            pen.line(&[(2., 10.), (18., 10.)]);
            for x in [7., 13.] {
                pen.line(&[(x, 10.), (x, 16.)]);
            }
        }
        Versions => {
            pen.rect(5., 2., 17., 14., 2.);
            pen.line(&[(2., 6.), (2., 17.), (14., 17.)]);
        }
    }
}
pub(super) fn button(ui: &mut egui::Ui, icon: Icon, title: &str, on: bool, size: f32) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), egui::Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), on, title)
    });
    let hover = r.hovered() || r.has_focus();
    let v = ui.visuals();
    if on || hover {
        ui.painter().rect_filled(
            rect,
            4.,
            if hover {
                v.widgets.hovered.bg_fill
            } else {
                v.widgets.active.bg_fill
            },
        );
    }
    let ink = if on || hover {
        v.strong_text_color()
    } else {
        v.widgets.noninteractive.fg_stroke.color
    };
    paint(
        ui.painter(),
        Rect::from_center_size(
            rect.center(),
            egui::Vec2::splat(
                (if matches!(
                    icon,
                    Icon::Star | Icon::StarFilled | Icon::FlagPick | Icon::FlagReject
                ) {
                    size - 8.
                } else {
                    size - 4.
                })
                .min(21.),
            ),
        ),
        icon,
        ink,
    );
    r.on_hover_text(title)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
