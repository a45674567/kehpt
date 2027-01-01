//! A crop is a draft until Apply. The preview and all local edits refer to
//! the uncropped version, regardless of how often framing is changed.
mod straighten;
use super::*;
use egui::{pos2, vec2, CursorIcon, Pos2, Rect, Stroke, StrokeKind, Vec2};
use kehpt_render::framing::{Distortion, Mapping, Rotation};
pub(super) use straighten::paint;
use straighten::Straighten;

const FULL: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
const RATIOS: [(&str, f32); 7] = [
    ("Free", 0.),
    ("Original", 0.),
    ("1:1", 1.),
    ("4:5", 4. / 5.),
    ("3:2", 3. / 2.),
    ("4:3", 4. / 3.),
    ("16:9", 16. / 9.),
];
pub(super) fn rotation(settings: &Value) -> Rotation {
    let raw = &settings["rotation"];
    let Ok((turns, angle, mirrored)) = serde_json::from_value::<(u8, i16, bool)>(raw.clone())
        .or_else(|_| serde_json::from_value::<(u8, i16)>(raw.clone()).map(|(t, a)| (t, a, false)))
    else {
        return Rotation::default();
    };
    Rotation::checked(turns, angle)
        .map(|r| Rotation { mirrored, ..r })
        .unwrap_or_default()
}

fn distortion(settings: &Value) -> Distortion {
    settings["distortion"]
        .as_i64()
        .and_then(|v| i16::try_from(v).ok())
        .and_then(Distortion::checked)
        .unwrap_or_default()
}

pub(super) fn mapping(settings: &Value, aspect: f64) -> Mapping {
    rotation(settings)
        .mapping(aspect)
        .with_distortion(distortion(settings))
}

fn read(settings: &Value) -> Rect {
    match serde_json::from_value::<[f32; 4]>(settings["crop"].clone()) {
        Ok([l, t, r, b]) => Rect::from_min_max(pos2(l, t), pos2(r, b)),
        Err(_) => FULL,
    }
}
pub(super) fn original_rect(visible: Rect, settings: &Value) -> Rect {
    let crop = read(settings);
    let size = visible.size() / crop.size();
    Rect::from_min_size(visible.min - crop.min.to_vec2() * size, size)
}
fn displayed(photo: Rect, r: Rect) -> Rect {
    Rect::from_min_size(
        photo.min + r.min.to_vec2() * photo.size(),
        r.size() * photo.size(),
    )
}
fn shift(r: Rect, delta: Vec2) -> Rect {
    r.translate(delta.clamp(-r.min.to_vec2(), FULL.max - r.max))
}
fn centered(centre: Pos2, size: Vec2) -> Rect {
    let size = size.min(Vec2::splat(1.));
    let min = (centre - size * 0.5).clamp(Pos2::ZERO, FULL.max - size);
    Rect::from_min_size(min, size)
}

#[derive(Clone, Copy)]
struct Drag {
    start: Pos2,
    initial: Rect,
    // -1 near edge, +1 far edge, 0 unchanged. Two zeroes mean move.
    x: i8,
    y: i8,
}
impl Drag {
    fn new(p: Pos2, photo: Rect, r: Rect) -> Option<Self> {
        let frame = displayed(photo, r);
        if !frame.expand(10.).contains(p) {
            return None;
        }
        let edge = |v: f32, a: f32, b: f32| {
            let threshold = 10f32.min((b - a) * 0.32);
            if (v - a).abs() <= threshold {
                -1
            } else if (v - b).abs() <= threshold {
                1
            } else {
                0
            }
        };
        let x = edge(p.x, frame.left(), frame.right());
        let y = edge(p.y, frame.top(), frame.bottom());
        Some(Self {
            start: p,
            initial: r,
            x,
            y,
        })
    }
    // A fast release and the next hover can arrive in one event batch.
    // The latter no longer belongs to the crop gesture.
    fn position(events: &[egui::Event], current: Option<Pos2>) -> Option<Pos2> {
        events
            .iter()
            .find_map(|e| match e {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some(*pos),
                _ => None,
            })
            .or(current)
    }

    fn cursor(self) -> CursorIcon {
        match (self.x, self.y) {
            (0, 0) => CursorIcon::Move,
            (0, _) => CursorIcon::ResizeVertical,
            (_, 0) => CursorIcon::ResizeHorizontal,
            (x, y) if x == y => CursorIcon::ResizeNwSe,
            _ => CursorIcon::ResizeNeSw,
        }
    }
    fn update(self, delta: Vec2, ratio: Option<f32>) -> Rect {
        let r = self.initial;
        if (self.x, self.y) == (0, 0) {
            return shift(r, delta);
        }
        let mut next = r;
        for (axis, side) in [self.x, self.y].into_iter().enumerate() {
            match side {
                -1 => {
                    next.min[axis] =
                        (r.min[axis] + delta[axis]).clamp(0., (r.max[axis] - 0.01).max(0.))
                }
                1 => {
                    next.max[axis] =
                        (r.max[axis] + delta[axis]).clamp((r.min[axis] + 0.01).min(1.), 1.)
                }
                _ => (),
            }
        }
        let Some(aspect) = ratio else { return next };
        // Anchor the opposite corner or the midpoint of the opposite side.
        let anchor = |side: i8, a: f32, b: f32| match side {
            -1 => b,
            1 => a,
            _ => (a + b) * 0.5,
        };
        let x = anchor(self.x, r.left(), r.right());
        let y = anchor(self.y, r.top(), r.bottom());
        let room = |side: i8, t: f32| match side {
            -1 => t,
            1 => 1. - t,
            _ => 2. * t.min(1. - t),
        };
        let max = room(self.x, x).min(room(self.y, y) * aspect);
        let min = 0.01f32.max(0.01 * aspect);
        if max < min {
            return r;
        }
        let width = if self.x == 0 || (self.y != 0 && delta.y.abs() * aspect > delta.x.abs()) {
            next.height() * aspect
        } else {
            next.width()
        }
        .clamp(min, max);
        let size = vec2(width, width / aspect);
        centered(
            pos2(x, y) + vec2(f32::from(self.x), f32::from(self.y)) * size * 0.5,
            size,
        )
    }
}

enum FrameAction {
    Turn(i8),
    FlipHorizontal,
    FlipVertical,
}

pub(super) struct Editor {
    index: usize,
    row: Value,
    frame: Rect,
    ratio: usize,
    flip: bool,
    drag: Option<Drag>,
    aspect: Option<f64>,
    preview: pictures::Cache,
    level: Straighten,
}
impl Editor {
    fn ratio(&self, photo: Rect) -> Option<f32> {
        if self.ratio == 0 {
            return None;
        }
        let original = photo.width() / photo.height();
        let ratio = if self.ratio == 1 {
            original
        } else {
            RATIOS[self.ratio].1
        };
        let value = if self.flip { 1. / ratio } else { ratio };
        Some(value / original)
    }
    fn constrain(&mut self, photo: Rect) {
        if let Some(ratio) = self.ratio(photo) {
            if !(0.01..=100.).contains(&ratio) {
                self.ratio = 0;
                return;
            }
            let area = self.frame.width() * self.frame.height();
            let w = (area * ratio)
                .sqrt()
                .max(0.01f32.max(0.01 * ratio))
                .min(1f32.min(ratio));
            self.frame = centered(self.frame.center(), vec2(w, w / ratio));
        }
    }
    fn resize(&mut self, scale: f32) {
        let s = self.frame.size();
        let factor = scale.max(0.01 / s.min_elem()).min(1. / s.max_elem());
        self.frame = centered(self.frame.center(), s * factor);
    }
    fn transform_frame(&mut self, action: FrameAction) {
        self.level.stop();
        self.drag = None;
        let r = self.frame;
        let rotation = &mut self.level.rotation;
        self.frame = match action {
            FrameAction::FlipHorizontal => {
                rotation.flip_horizontal();
                Rect::from_min_max(
                    pos2(1. - r.right(), r.top()),
                    pos2(1. - r.left(), r.bottom()),
                )
            }
            FrameAction::FlipVertical => {
                rotation.flip_vertical();
                Rect::from_min_max(
                    pos2(r.left(), 1. - r.bottom()),
                    pos2(r.right(), 1. - r.top()),
                )
            }
            FrameAction::Turn(dir) => {
                rotation.turns = (rotation.turns as i8 + dir).rem_euclid(4) as u8;
                if self.ratio > 2 {
                    self.flip = !self.flip;
                }
                if dir > 0 {
                    Rect::from_min_max(
                        pos2(1. - r.bottom(), r.left()),
                        pos2(1. - r.top(), r.right()),
                    )
                } else {
                    Rect::from_min_max(
                        pos2(r.top(), 1. - r.right()),
                        pos2(r.bottom(), 1. - r.left()),
                    )
                }
            }
        };
    }
    fn overlay(&mut self, ui: &mut Ui, photo: Rect) {
        let rsp = ui.interact(
            photo.expand(10.),
            ui.id().with("crop-drag"),
            egui::Sense::drag(),
        );
        if self.level.active() {
            self.drag = None;
            self.level.draw(ui, photo, &rsp);
        } else {
            if rsp.drag_started() {
                self.drag = ui
                    .input(|i| i.pointer.press_origin())
                    .and_then(|p| Drag::new(p, photo, self.frame));
            }
            if let Some(drag) = self.drag {
                let current = rsp.interact_pointer_pos();
                if let Some(p) = ui.input(|i| Drag::position(&i.events, current)) {
                    self.frame = drag.update((p - drag.start) / photo.size(), self.ratio(photo));
                }
                ui.ctx().set_cursor_icon(drag.cursor());
            } else if let Some(hit) = rsp
                .hover_pos()
                .and_then(|p| Drag::new(p, photo, self.frame))
            {
                ui.ctx().set_cursor_icon(hit.cursor());
            }
            if rsp.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                self.drag = None;
            }
        }
        let r = displayed(photo, self.frame);
        let p = ui.painter();
        for (a, b) in [
            (photo.min, pos2(photo.right(), r.top())),
            (pos2(photo.left(), r.bottom()), photo.max),
            (pos2(photo.left(), r.top()), r.left_bottom()),
            (r.right_top(), pos2(photo.right(), r.bottom())),
        ] {
            p.rect_filled(Rect::from_min_max(a, b), 0., Color32::from_black_alpha(165));
        }
        let divisions = if self.level.grid { 10 } else { 3 };
        for i in 1..divisions {
            let fraction = i as f32 / divisions as f32;
            let x = r.left() + r.width() * fraction;
            let y = r.top() + r.height() * fraction;
            if self.level.grid {
                let edge = Stroke::new(2.5_f32, Color32::from_black_alpha(105));
                p.vline(x, r.y_range(), edge);
                p.hline(r.x_range(), y, edge);
            }
            let s = Stroke::new(1_f32, Color32::from_white_alpha(175));
            p.vline(x, r.y_range(), s);
            p.hline(r.x_range(), y, s);
        }
        p.rect_stroke(
            r,
            0.,
            (3., Color32::from_black_alpha(155)),
            StrokeKind::Middle,
        );
        p.rect_stroke(r, 0., (1., Color32::WHITE), StrokeKind::Middle);
        for pos in [
            r.left_top(),
            r.right_top(),
            r.left_bottom(),
            r.right_bottom(),
            r.left_center(),
            r.right_center(),
            r.center_top(),
            r.center_bottom(),
        ] {
            p.circle(pos, 4.5, Color32::WHITE, (1., Color32::BLACK));
        }
    }
    fn show(&mut self, ctx: &Context) -> Option<bool> {
        let mut done = None;
        let mut changed = false;
        let mut fit = None;
        let mut apply = false;
        let mut cancel = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if cancel && self.level.active() {
            self.level.stop();
            cancel = false;
        }
        egui::TopBottomPanel::top("crop-actions")
            .frame(
                egui::Frame::new()
                    .inner_margin(10)
                    .fill(ctx.style().visuals.panel_fill),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.heading("Crop");
                    if self.aspect.is_none() {
                        ui.disable();
                    }
                    if ui.button("Reset").clicked() {
                        self.frame = FULL;
                        self.level = Straighten::default();
                        self.ratio = 0;
                        self.flip = false;
                    }
                    ui.separator();
                    for (i, (name, _)) in RATIOS.iter().enumerate() {
                        if ui.selectable_label(self.ratio == i, *name).clicked() {
                            self.ratio = i;
                            self.flip = false;
                            changed = true;
                        }
                    }
                    if ui
                        .add_enabled(
                            !matches!(self.ratio, 0 | 2),
                            egui::Button::new(if ui.max_rect().width() < 660. {
                                "Swap"
                            } else {
                                "Swap sides"
                            }),
                        )
                        .on_hover_text("Switch portrait and landscape")
                        .clicked()
                    {
                        self.flip = !self.flip;
                        changed = true;
                    }
                });
                ui.add_enabled_ui(self.aspect.is_some(), |ui| {
                    if let Some(action) = self.level.controls(ui) {
                        self.transform_frame(action);
                    }
                });
            });
        egui::TopBottomPanel::bottom("crop-footer")
            .frame(
                egui::Frame::new()
                    .inner_margin(10)
                    .fill(ctx.style().visuals.panel_fill),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    cancel |= ui.button("Cancel").clicked();
                    apply = theme::action(ui, "Apply crop", self.aspect.is_some(), true);
                    if self.aspect.is_none() {
                        ui.disable();
                    }
                    ui.separator();
                    if ui.button("−").on_hover_text("Shrink frame").clicked() {
                        self.resize(0.9);
                    }
                    if ui.button("+").on_hover_text("Enlarge frame").clicked() {
                        self.resize(1. / 0.9);
                    }
                    if let Some(aspect) = self.aspect {
                        let scale = 100. * self.level.rotation.mapping(aspect).fit();
                        ui.label(format!(
                            "{:.1}% × {:.1}%",
                            f64::from(self.frame.width()) * scale,
                            f64::from(self.frame.height()) * scale
                        ))
                        .on_hover_text(
                            "Width and height retained after straightening and cropping",
                        );
                    }
                    if ui.max_rect().width() < 840. {
                        ui.end_row();
                    }
                    ui.label(self.level.hint());
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(panels::surfaces(ctx))
                    .inner_margin(18),
            )
            .show(ctx, |ui| {
                let area = ui.available_rect_before_wrap();
                if let Some(photo) = self.preview.crop_preview(
                    ui,
                    string(&self.row, "root"),
                    &self.row,
                    area,
                    self.level.rotation,
                    self.level.distortion,
                ) {
                    fit = Some(photo);
                    let aspect = f64::from(photo.width()) / f64::from(photo.height());
                    if self.aspect.replace(aspect).is_none() {
                        ctx.request_repaint();
                    }
                    if changed {
                        self.constrain(photo);
                    }
                    let step = if ui.input(|i| i.modifiers.shift) {
                        0.02
                    } else {
                        0.002
                    };
                    for (key, direction) in [
                        (Key::ArrowUp, vec2(0., -1.)),
                        (Key::ArrowDown, vec2(0., 1.)),
                        (Key::ArrowLeft, vec2(-1., 0.)),
                        (Key::ArrowRight, vec2(1., 0.)),
                    ] {
                        if !ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(key)) {
                            self.frame = shift(self.frame, direction * step);
                        }
                    }
                    self.overlay(ui, photo);
                }
            });
        if cancel {
            done = Some(false);
        } else if fit.is_some()
            && (apply
                || (ctx.memory(|m| m.focused().is_none())
                    && ctx.input(|i| i.key_pressed(Key::Enter))))
        {
            done = Some(true);
        }
        done
    }
}

impl Room {
    pub(super) fn begin_crop(&mut self) {
        if !self.ready() || self.visible.is_empty() || self.photos[self.active]["legacy"] == true {
            return;
        }
        let i = self.active;
        let v = &self.photos[i];
        let mut settings = v["settings"].clone();
        let frame = read(&settings);
        let Some(map) = settings.as_object_mut() else {
            return;
        };
        map.remove("crop");
        map.remove("rotation");
        map.remove("distortion");
        self.crop = Some(Editor {
            index: i,
            row: json!({"path":v["path"],"source":v["source"],"root":self.root,"settings":settings}),
            frame,
            ratio: 0,
            flip: false,
            drag: None,
            aspect: None,
            preview: Default::default(),
            level: Straighten::new(rotation(&v["settings"]), distortion(&v["settings"])),
        });
    }
    pub(super) fn crop_panel(&mut self, ctx: &Context) {
        let Some(result) = self.crop.as_mut().unwrap().show(ctx) else {
            return;
        };
        let editor = self.crop.take().unwrap();
        if result && editor.index == self.active && self.ready() {
            self.apply_crop(editor.frame, editor.level.rotation, editor.level.distortion);
        }
    }
    fn apply_crop(&mut self, frame: Rect, transform: Rotation, lens: Distortion) {
        let mut settings = self.photos[self.active]["settings"].clone();
        // Reversing a flip can leave a sub-pixel f32 difference.
        // Preserve the exact imported edges for an unchanged frame.
        let original = read(&settings);
        let moved = original.min.distance(frame.min) > 2. * f32::EPSILON
            || original.max.distance(frame.max) > 2. * f32::EPSILON;
        if !moved && rotation(&settings) == transform && distortion(&settings) == lens {
            return;
        }
        if lens.amount() == 0 {
            settings.as_object_mut().unwrap().remove("distortion");
        } else {
            settings["distortion"] = json!(lens.amount());
        }
        if moved {
            let rounded = |v: f32| (f64::from(v.clamp(0., 1.)) * 1e6).round() / 1e6;
            let mut edges = [frame.left(), frame.top(), frame.right(), frame.bottom()].map(rounded);
            // Quantising each edge independently can undershoot the 1% floor.
            for i in 0..2 {
                if edges[i + 2] - edges[i] < 0.01 - 1e-9 {
                    edges[i] = edges[i].min(0.99);
                    edges[i + 2] = rounded((edges[i] + 0.01) as f32);
                }
            }
            if edges == [0., 0., 1., 1.] {
                settings.as_object_mut().unwrap().remove("crop");
            } else {
                settings["crop"] = json!(edges);
            }
        }
        if transform == Rotation::default() {
            settings.as_object_mut().unwrap().remove("rotation");
        } else {
            settings["rotation"] = if transform.mirrored {
                json!([transform.turns, transform.angle, true])
            } else {
                json!([transform.turns, transform.angle])
            };
        }
        self.last_change = None;
        self.adjust(settings);
        self.select_module(Module::Develop);
        self.detail = Default::default();
        self.zoom = 1.;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        Room {
            photos: vec![
                json!({"settings":{"exposure":0.5,"crop":[0.25,0.0,0.75,1.0]},"path":"a.jpg","flag":1}),
                json!({"settings":{}}),
            ],
            visible: vec![0, 1],
            ..Default::default()
        }
    }

    #[test]
    fn distortion_reopens_as_a_draft_and_undo_keeps_edits_and_precise_framing() {
        let mut r = room();
        let original = json!({"exposure":0.42,"crop":[0.1023456789,0.,0.87123456789,1.],"rotation":[1,240,true],"spots":[{"radius":0.1}]});
        r.photos[0]["settings"] = original.clone();
        r.begin_crop();
        let edit = r.crop.take().unwrap();
        let correction = Distortion::checked(-40).unwrap();
        r.apply_crop(edit.frame, edit.level.rotation, correction);
        assert_eq!(r.changes.len(), 1);
        let mut corrected = original.clone();
        corrected["distortion"] = json!(-40);
        assert_eq!(r.photos[0]["settings"], corrected);
        r.pending.clear();
        r.begin_crop();
        let next = r.crop.take().unwrap();
        assert_eq!(next.level.distortion, correction);
        assert!(next.row["settings"].get("distortion").is_none());
        r.apply_crop(next.frame, next.level.rotation, Distortion::default());
        assert_eq!(r.photos[0]["settings"], original);
        r.undo(false);
        assert_eq!(r.photos[0]["settings"], corrected);
        r.undo(false);
        assert_eq!(r.photos[0]["settings"], original);
    }

    #[test]
    fn moving_the_pointer_after_release_does_not_move_the_frame() {
        let release = pos2(221., 331.);
        let moved = pos2(875., 44.);
        let events = [
            egui::Event::PointerButton {
                pos: release,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerMoved(moved),
        ];
        assert_eq!(Drag::position(&events, Some(moved)), Some(release));
    }

    #[test]
    fn drag_anchors_edges_and_never_leaves_the_original() {
        let photo = Rect::from_min_size(pos2(20., 40.), vec2(800., 600.));
        let corner = Drag::new(photo.left_top(), photo, FULL).unwrap();
        let frame = corner.update(vec2(0.4, 0.2), Some(0.75));
        assert_eq!(frame.max, FULL.max);
        assert!((frame.width() / frame.height() - 0.75).abs() < 1e-5);
        let right = Drag::new(photo.right_center(), photo, FULL).unwrap();
        let narrower = right.update(vec2(-0.25, 0.), None);
        assert_eq!(narrower.width(), 0.75);
        let moved = shift(narrower, vec2(0.9, -1.));
        assert_eq!(moved.min, pos2(0.25, 0.));
        let small = right.update(vec2(-10., 0.), None);
        assert!(small.width() >= 0.009999);
        let visible = displayed(photo, frame);
        let settings = json!({"crop":[frame.left(),frame.top(),frame.right(),frame.bottom()]});
        let original = original_rect(visible, &settings);
        assert!(
            original.min.distance(photo.min) < 0.001 && original.max.distance(photo.max) < 0.001
        );
    }

    #[test]
    fn aspect_and_swaps_use_image_dimensions_and_one_undo_step() {
        let mut room = room();
        room.begin_crop();
        let mut editor = room.crop.take().unwrap();
        assert_eq!(editor.row["settings"], json!({"exposure":0.5}));
        let photo = Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.));
        editor.ratio = 3;
        for (flip, ratio) in [(false, 0.8), (true, 1.25)] {
            editor.flip = flip;
            editor.constrain(photo);
            editor.resize(0.85);
            let extent = displayed(photo, editor.frame).size();
            assert!((extent.x / extent.y - ratio).abs() < 1e-5);
        }
        let old = room.photos.clone();
        room.apply_crop(editor.frame, editor.level.rotation, editor.level.distortion);
        assert_eq!(room.changes.len(), 1);
        assert!(room.photos[0]["settings"] != old[0]["settings"]);
        assert!(room.module == Module::Develop && room.view == View::Loupe);
        room.undo(false);
        assert_eq!(old, room.photos);
        room.apply_crop(FULL, Rotation::default(), Distortion::default());
        assert_eq!(room.photos[0]["settings"], json!({"exposure":0.5}));
        assert_eq!(room.photos[1], old[1]);
    }

    #[test]
    fn turn_and_level_together_reopen_reset_and_undo_as_one_edit() {
        let mut r = room();
        let old = r.photos.clone();
        r.begin_crop();
        let mut editor = r.crop.take().unwrap();
        let transform = Rotation {
            turns: 1,
            angle: -318,
            mirrored: false,
        };
        editor.level.rotation.angle = transform.angle;
        editor.transform_frame(FrameAction::Turn(1));
        r.apply_crop(editor.frame, editor.level.rotation, editor.level.distortion);
        assert_eq!(
            r.photos[0]["settings"]["crop"],
            json!([0.0, 0.25, 1.0, 0.75])
        );
        assert_eq!(r.photos[0]["settings"]["rotation"], json!([1, -318]));
        assert_eq!(r.changes.len(), 1);
        r.pending.clear();
        r.begin_crop();
        let reopened = r.crop.take().unwrap();
        assert_eq!(reopened.level.rotation, transform);
        assert_eq!(reopened.frame, editor.frame);
        assert_eq!(reopened.row["settings"], json!({"exposure":0.5}));
        r.apply_crop(reopened.frame, transform, reopened.level.distortion);
        assert_eq!(r.changes.len(), 1);
        r.undo(false);
        assert_eq!(r.photos, old);
        r.apply_crop(FULL, transform, Distortion::default());
        r.apply_crop(FULL, Rotation::default(), Distortion::default());
        assert_eq!(r.photos[0]["settings"], json!({"exposure":0.5}));
    }

    #[test]
    fn flipping_a_straightened_frame_preserves_edits_and_reopens() {
        let mut r = room();
        r.photos[0]["settings"] =
            json!({"exposure":0.4,"crop":[0.1,0.2,0.6,0.9],"rotation":[1,-350]});
        let old = r.photos.clone();
        r.begin_crop();
        let mut editor = r.crop.take().unwrap();
        editor.transform_frame(FrameAction::FlipHorizontal);
        editor.transform_frame(FrameAction::FlipHorizontal);
        r.apply_crop(editor.frame, editor.level.rotation, editor.level.distortion);
        assert!(r.changes.is_empty());
        assert_eq!(r.photos, old);
        editor.transform_frame(FrameAction::FlipHorizontal);
        r.apply_crop(editor.frame, editor.level.rotation, editor.level.distortion);
        assert_eq!(
            r.photos[0]["settings"],
            json!({"exposure":0.4,"crop":[0.4,0.2,0.9,0.9],"rotation":[3,350,true]})
        );
        r.pending.clear();
        r.begin_crop();
        let mut reopened = r.crop.take().unwrap();
        assert_eq!(reopened.level.rotation, editor.level.rotation);
        assert_eq!(reopened.row["settings"], json!({"exposure":0.4}));
        reopened.transform_frame(FrameAction::FlipVertical);
        r.apply_crop(
            reopened.frame,
            reopened.level.rotation,
            reopened.level.distortion,
        );
        assert_eq!(
            r.photos[0]["settings"],
            json!({"exposure":0.4,"crop":[0.4,0.1,0.9,0.8],"rotation":[3,-350]})
        );
        r.undo(false);
        r.undo(false);
        assert_eq!(r.photos, old);
    }

    #[test]
    fn angle_only_preserves_precise_imported_crop_edges() {
        let mut r = room();
        let edges = json!([0.1023456789, 0.0, 0.87123456789, 1.0]);
        r.photos[0]["settings"]["crop"] = edges.clone();
        let frame = read(&r.photos[0]["settings"]);
        r.apply_crop(
            frame,
            Rotation {
                turns: 0,
                angle: 234,
                mirrored: false,
            },
            Distortion::default(),
        );
        assert_eq!(r.photos[0]["settings"]["crop"], edges);
    }

    #[test]
    fn escape_cancels_and_crop_captures_rating_keys() {
        for (size, light) in [(vec2(640., 480.), true), (vec2(1340., 850.), false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            let mut r = room();
            let before = r.photos.clone();
            for key in [Key::R, Key::X, Key::Escape] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    if key == Key::R {
                        r.shortcuts(ctx);
                    } else {
                        r.show(ctx, false);
                    }
                });
                if key == Key::R {
                    r.crop.as_mut().unwrap().frame = FULL;
                }
                assert_eq!(r.crop.is_some(), key != Key::Escape);
            }
            assert!(r.changes.is_empty() && r.pending.is_empty());
            assert_eq!(r.photos, before);
        }
    }
}
