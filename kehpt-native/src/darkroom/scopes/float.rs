//! Geometry stays in canvas coordinates. Restoring a larger canvas restores
//! the preferred size even if the panel was temporarily constrained.
use super::*;
use egui::{CursorIcon, Rect, Sense, Vec2};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    #[default]
    Dock,
    Float,
    Hidden,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) place: Place,
    preferred: Option<Rect>,
    bounds: Option<Rect>,
    drag: Option<Rect>,
}

fn fit(rect: Rect, bounds: Rect) -> Rect {
    let size = rect.size().max(vec2(236., 192.)).min(bounds.size());
    Rect::from_min_size(rect.min.max(bounds.min).min(bounds.max - size), size)
}

// Zero on both axes means a title-bar move. Otherwise each sign names
// the edge to move and keeps the opposite edge stationary.
fn change(mut r: Rect, bounds: Rect, edge: [i8; 2], delta: Vec2, snap: bool) -> Rect {
    if edge == [0, 0] {
        let moved = fit(r.translate(delta), bounds);
        let mut offset = Vec2::ZERO;
        if snap {
            for axis in 0..2 {
                let left = bounds.min[axis] - moved.min[axis];
                let right = bounds.max[axis] - moved.max[axis];
                if left.abs().min(right.abs()) <= 12. {
                    offset[axis] = if left.abs() < right.abs() {
                        left
                    } else {
                        right
                    };
                }
            }
        }
        return moved.translate(offset);
    }
    let min = vec2(236., 192.).min(bounds.size());
    for axis in 0..2 {
        if edge[axis] < 0 {
            r.min[axis] = (r.min[axis] + delta[axis])
                .min(r.max[axis] - min[axis])
                .max(bounds.min[axis]);
        } else if edge[axis] > 0 {
            r.max[axis] = (r.max[axis] + delta[axis])
                .max(r.min[axis] + min[axis])
                .min(bounds.max[axis]);
        }
    }
    r
}

impl Panel {
    pub(super) fn rect(&mut self, bounds: Rect, count: usize) -> Rect {
        self.bounds = Some(bounds);
        let size = match count {
            4 => vec2(490., 430.),
            2 => vec2(460., 260.),
            _ => vec2(360., 288.),
        }
        .min(bounds.size());
        fit(
            self.preferred.unwrap_or_else(|| {
                Rect::from_min_size(bounds.right_top() - vec2(size.x, 0.), size)
            }),
            bounds,
        )
    }

    pub(super) fn reset(&mut self) {
        self.preferred = None;
        self.drag = None;
    }

    pub(super) fn shortcut(&mut self, ctx: &Context, count: usize) -> bool {
        use egui::Modifiers;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F7)) {
            self.place = if self.place == Place::Float {
                Place::Dock
            } else {
                Place::Float
            };
            return true;
        }
        if self.place != Place::Float {
            return false;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::Home)) {
            self.reset();
            return true;
        }
        let Some(bounds) = self.bounds else {
            return false;
        };
        for (key, delta) in [
            (Key::ArrowLeft, vec2(-16., 0.)),
            (Key::ArrowRight, vec2(16., 0.)),
            (Key::ArrowUp, vec2(0., -16.)),
            (Key::ArrowDown, vec2(0., 16.)),
        ] {
            let resize = ctx.input_mut(|i| i.consume_key(Modifiers::ALT | Modifiers::SHIFT, key));
            if resize || ctx.input_mut(|i| i.consume_key(Modifiers::ALT, key)) {
                let r = self.rect(bounds, count);
                let next = if resize {
                    fit(Rect::from_min_size(r.min, r.size() + delta), bounds)
                } else {
                    change(r, bounds, [0, 0], delta, false)
                };
                self.preferred = Some(next);
                return true;
            }
        }
        false
    }

    fn handle(&mut self, rsp: egui::Response, edge: [i8; 2], rect: Rect) {
        let Some(bounds) = self.bounds else { return };
        if rsp.drag_started() {
            self.drag = Some(rect);
        }
        if rsp.dragged() || rsp.drag_stopped() {
            let origin = self.drag.unwrap_or(rect);
            self.preferred = Some(change(
                origin,
                bounds,
                edge,
                rsp.drag_delta(),
                rsp.drag_stopped(),
            ));
            self.drag = if rsp.drag_stopped() {
                None
            } else {
                self.preferred
            };
            rsp.ctx.request_repaint();
        }
    }

    pub(super) fn title(&mut self, ui: &mut Ui, width: f32, rect: Rect) {
        let (r, rsp) = ui.allocate_exact_size(vec2(width, 24.), Sense::drag());
        ui.painter().text(
            r.left_center(),
            egui::Align2::LEFT_CENTER,
            "Scopes",
            theme::bold(13.),
            theme::paper(ui),
        );
        self.handle(
            rsp.on_hover_cursor(CursorIcon::Grab).on_hover_text(
                "Drag to move · Alt + arrows to move · Alt + Shift + arrows to resize",
            ),
            [0, 0],
            rect,
        );
    }

    pub(super) fn edges(&mut self, ui: &mut Ui, rect: Rect) {
        let inside = rect.shrink(7.);
        let x = [rect.left(), inside.left(), inside.right(), rect.right()];
        let y = [rect.top(), inside.top(), inside.bottom(), rect.bottom()];
        for (a, cols) in x.windows(2).enumerate() {
            for (b, rows) in y.windows(2).enumerate() {
                let edge = [a as i8 - 1, b as i8 - 1];
                let cursor = match edge {
                    [0, 0] => continue,
                    [0, _] => CursorIcon::ResizeVertical,
                    [_, 0] => CursorIcon::ResizeHorizontal,
                    [i, j] if i == j => CursorIcon::ResizeNwSe,
                    _ => CursorIcon::ResizeNeSw,
                };
                let hit = Rect::from_min_max(pos2(cols[0], rows[0]), pos2(cols[1], rows[1]));
                let rsp = ui
                    .interact(hit, ui.id().with(edge), Sense::drag())
                    .on_hover_cursor(cursor);
                self.handle(rsp, edge, rect);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_resize_and_restore_keep_the_header_reachable() {
        let canvas = Rect::from_min_size(pos2(45., 57.), vec2(850., 630.));
        let mut panel = Panel::default();
        for count in [1, 2, 4] {
            panel.reset();
            let initial = panel.rect(canvas, count);
            assert_eq!(initial.right_top(), canvas.right_top());
            for (corner, target) in [
                (initial.left_top(), canvas.left_top()),
                (initial.right_top(), canvas.right_top()),
                (initial.left_bottom(), canvas.left_bottom()),
                (initial.right_bottom(), canvas.right_bottom()),
            ] {
                let snapped = change(
                    initial,
                    canvas,
                    [0, 0],
                    target - corner + vec2(6., -8.),
                    true,
                );
                assert!(snapped.contains(target));
            }
            let expanded = change(initial, canvas, [-1, 1], vec2(-66., 35.), false);
            assert_eq!(expanded.right_top(), initial.right_top());
            assert_eq!(expanded.size(), initial.size() + vec2(66., 35.));
            panel.preferred = Some(expanded);
            for size in [vec2(220., 141.), vec2(450., 290.), vec2(840., 400.)] {
                let small = Rect::from_min_size(pos2(4., 5.), size);
                let r = panel.rect(small, count);
                assert!(small.contains_rect(r));
                assert_eq!(r.size(), expanded.size().min(size));
            }
            assert_eq!(panel.rect(canvas, count), expanded);
        }
    }

    #[test]
    fn all_edges_stop_at_minimum_size_and_canvas_boundary() {
        let bounds = Rect::from_min_size(pos2(20., 20.), vec2(960., 720.));
        let rect = Rect::from_center_size(bounds.center(), vec2(400., 300.));
        for x in -1..=1 {
            for y in -1..=1 {
                for amount in [-1000., -8., 8., 1000.] {
                    let next = change(rect, bounds, [x, y], vec2(amount, amount), false);
                    assert!(bounds.contains_rect(next));
                    assert!(next.width() >= 236. && next.height() >= 192.);
                    if x == 0 && y == 0 {
                        assert_eq!(next.size(), rect.size());
                    } else {
                        if x <= 0 {
                            assert_eq!(next.right(), rect.right());
                        }
                        if x >= 0 {
                            assert_eq!(next.left(), rect.left());
                        }
                        if y <= 0 {
                            assert_eq!(next.bottom(), rect.bottom());
                        }
                        if y >= 0 {
                            assert_eq!(next.top(), rect.top());
                        }
                    }
                }
            }
        }
    }
}
