//! Hold a single sample for a gesture. Only the loupe and its inspector
//! see the draft. Save, sync, exports and undo see one edit on release.
use super::*;
use egui::{Pos2, Rect, Response};
use kehpt_render::colour::mixer_weights;

type Input = Result<image::RgbImage, String>;

pub(super) struct Target {
    index: usize,
    channel: usize,
    original: Value,
    loading: Receiver<Input>,
    frame: Option<image::RgbImage>,
    neutral: bool,
    gesture: Option<Gesture>,
}

struct Gesture {
    start: Pos2,
    weights: [(usize, f32); 2],
    rgb: [u8; 3],
    draft: Value,
}

impl Gesture {
    fn update(&mut self, original: &Value, channel: usize, y: f32) {
        let delta = (self.start.y - y) * 0.5;
        for (band, weight) in self.weights {
            let key = format!("{}_{}", mixer::PARTS[channel], BANDS[band].0).to_ascii_lowercase();
            let amount = (delta * weight).round();
            let prior = &original["settings"][&key];
            let settings = &mut self.draft["settings"];
            if amount == 0. {
                if prior.is_null() {
                    if let Some(fields) = settings.as_object_mut() {
                        fields.remove(&key);
                    }
                } else {
                    settings[&key] = prior.clone();
                }
            } else {
                let base = prior.as_f64().unwrap_or(0.);
                settings[&key] =
                    json!((base + f64::from(amount)).round().clamp(-100., 100.) as i64);
            }
        }
    }
}

impl Target {
    fn matches(&self, i: usize, row: &Value) -> bool {
        self.index == i
            && ["id", "path", "stamp", "source", "settings"]
                .iter()
                .all(|key| self.original[*key] == row[*key])
    }

    fn start(&mut self, rect: Rect, p: Pos2) {
        let Some(frame) = &self.frame else { return };
        if !rect.is_positive() || !rect.contains(p) {
            return;
        }
        let f = (p - rect.min) / rect.size();
        let pixel = |t: f32, n: u32| ((t * n as f32) as u32).min(n - 1);
        let rgb = frame[(pixel(f.x, frame.width()), pixel(f.y, frame.height()))].0;
        self.gesture = mixer_weights(rgb).map(|weights| Gesture {
            start: p,
            weights,
            rgb,
            draft: self.original.clone(),
        });
        self.neutral = self.gesture.is_none();
    }

    pub(super) fn hint(&self) -> &'static str {
        if self.frame.is_none() {
            "Preparing colours…"
        } else if self.neutral {
            "Neutral sample. Try a more colourful area."
        } else {
            "Drag up or down on the photo. Esc cancels."
        }
    }

    pub(super) fn affected(&self, band: usize) -> bool {
        self.gesture
            .as_ref()
            .is_some_and(|g| g.weights.iter().any(|&(b, w)| b == band && w > 0.001))
    }
}

impl Panel {
    pub(in crate::darkroom) fn cancel_target(&mut self) -> bool {
        self.target.take().is_some()
    }

    pub(in crate::darkroom) fn preview_row<'a>(&'a self, i: usize, row: &'a Value) -> &'a Value {
        self.target
            .as_ref()
            .filter(|t| t.matches(i, row))
            .and_then(|t| t.gesture.as_ref())
            .map_or(row, |g| &g.draft)
    }

    pub(super) fn target_settings(&self) -> Option<Value> {
        // Do not clone brush strokes or repair data just to show 8 numbers.
        let fields = self.target.as_ref()?.gesture.as_ref()?.draft["settings"].as_object()?;
        Some(Value::Object(
            fields
                .iter()
                .filter(|(key, _)| kehpt_render::colour::mixer_slot(key).is_some())
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ))
    }
}

impl Room {
    pub(super) fn target_available(&self) -> bool {
        self.clipping_available()
            && !self.detail.enabled
            && !self.pinning()
            && self.photos.get(self.active).is_some_and(|v| {
                v["legacy"] != true
                    && !offline_original(v)
                    && v["settings"]["look"] != "mono"
                    && v["settings"]["enable_mixer"] != false
            })
    }

    pub(super) fn toggle_target(&mut self, ctx: &Context) {
        let mixer::View::Channel(channel) = self.colour.mixer_view else {
            return;
        };
        if self.colour.cancel_target() || !self.target_available() {
            return;
        }
        let row = &self.photos[self.active];
        self.colour.target = Some(Target {
            index: self.active,
            channel,
            original: row.clone(),
            frame: None,
            gesture: None,
            neutral: false,
            loading: self.pictures.mixer_input(ctx, &self.root, row),
        });
    }

    pub(in crate::darkroom) fn targeting(&mut self, ui: &Ui) -> bool {
        let shown = std::mem::take(&mut self.colour.mixer_shown);
        let Some(target) = &self.colour.target else {
            return false;
        };
        if !shown
            || !self.target_available()
            || self.visible.is_empty()
            || !target.matches(self.active, &self.photos[self.active])
            || self.colour.mixer_view != mixer::View::Channel(target.channel)
            || !ui.input(|i| i.focused)
        {
            self.colour.cancel_target();
            return false;
        }
        let t = self.colour.target.as_mut().unwrap();
        if t.frame.is_none() {
            match t.loading.try_recv() {
                Ok(Ok(frame)) => {
                    t.frame = Some(frame);
                    ui.ctx().request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => {}
                other => {
                    self.fault = match other {
                        Ok(Err(message)) => message,
                        _ => "Couldn’t prepare the colours. Try again.".into(),
                    };
                    self.colour.cancel_target();
                    return false;
                }
            }
        }
        // Advance an existing gesture before fetching the loupe, including
        // the last motion if release and move share an input frame.
        self.advance_target(ui);
        true
    }

    fn advance_target(&mut self, ui: &Ui) {
        let Some(t) = &mut self.colour.target else {
            return;
        };
        let (pos, held, released) = ui.input(|i| {
            let p = &i.pointer;
            (p.interact_pos(), p.primary_down(), p.primary_released())
        });
        let Some(g) = &mut t.gesture else { return };
        let Some(p) = pos.filter(|_| held || released) else {
            t.gesture = None;
            ui.ctx().request_repaint();
            return;
        };
        g.update(&t.original, t.channel, p.y);
        let next = &g.draft["settings"];
        if released {
            let next = next.clone();
            t.gesture = None;
            if next != t.original["settings"] {
                t.original["settings"] = next.clone();
                self.last_change = None;
                self.adjust(next);
                self.last_change = None;
            }
            ui.ctx().request_repaint();
            return;
        }
        self.pictures.grade_drag(ui.ctx(), self.active, next);
    }

    pub(in crate::darkroom) fn target_photo(
        &mut self,
        ui: &Ui,
        displayed: Option<Rect>,
        rsp: &Response,
    ) {
        let Some(t) = &mut self.colour.target else {
            return;
        };
        let (origin, pos, pressed) = ui.input(|i| {
            let p = &i.pointer;
            (p.press_origin(), p.interact_pos(), p.primary_pressed())
        });
        if rsp.hovered() && displayed.zip(pos).is_some_and(|(r, p)| r.contains(p)) {
            ui.ctx().set_cursor_icon(if t.frame.is_some() {
                egui::CursorIcon::Crosshair
            } else {
                egui::CursorIcon::Wait
            });
        }
        if pressed && rsp.is_pointer_button_down_on() {
            if let Some((rect, p)) = displayed.zip(origin) {
                t.start(rect, p);
                ui.ctx().request_repaint();
            }
        }
        let Some(g) = &t.gesture else { return };
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        let painter = ui.painter_at(rsp.rect);
        let [r, gc, b] = g.rgb;
        painter.circle(
            g.start,
            8.,
            Color32::from_rgb(r, gc, b),
            (2., Color32::WHITE),
        );
        painter.circle_stroke(g.start, 10., (1., Color32::BLACK));
    }
}

#[cfg(test)]
mod tests;
