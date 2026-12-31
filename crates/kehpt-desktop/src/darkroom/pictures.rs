use super::*;
use egui::{pos2, vec2, Rect, Sense, Stroke, StrokeKind, TextureHandle};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Grid,
    ActiveStrip,
    Loupe,
}
impl Placement {
    fn edge(self) -> u32 {
        match self {
            Self::Grid => 300,
            Self::ActiveStrip | Self::Loupe => 1600,
        }
    }
}

type ImageKey = (usize, u32, String, Option<usize>);
type Tile = Result<(TextureHandle, [u32; 128]), String>;
#[derive(Default)]
pub(super) struct Cache {
    ready: HashMap<ImageKey, Tile>,
    order: VecDeque<ImageKey>,
    live: Vec<Render>,
    tick: Option<Instant>,
}
struct Render {
    key: ImageKey,
    rx: Receiver<Tile>,
}
impl Cache {
    #[allow(clippy::too_many_arguments)]
    fn fetch(
        &mut self,
        ctx: &Context,
        root: &str,
        i: usize,
        row: &Value,
        edge: u32,
        before: bool,
        overlay: Option<usize>,
    ) -> Option<&Tile> {
        let settings = if before {
            json!({})
        } else {
            row["settings"].clone()
        };
        let key = (i, edge, settings.to_string(), overlay);
        self.live.retain(|r| match r.rx.try_recv() {
            Ok(image) => {
                self.order.push_back(r.key.clone());
                self.ready.insert(r.key.clone(), image);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        while self.order.len() > 180 || self.order.iter().filter(|k| k.1 > 400).count() > 6 {
            if let Some(k) = self.order.pop_front() {
                self.ready.remove(&k);
            }
        }
        if self.ready.contains_key(&key) {
            if self.order.back() != Some(&key) {
                self.order.retain(|k| k != &key);
                self.order.push_back(key.clone());
            }
            return self.ready.get(&key);
        }
        if self.live.len() < if edge > 400 { 3 } else { 2 }
            // A drag may change settings every frame. Let the in-flight
            // render finish, then request only the latest settings for this
            // version and size. Never queue a backlog of full RAW decodes.
            && !self.live.iter().any(|r| r.key.0 == i && r.key.1 == edge)
        {
            let (tx, rx) = mpsc::channel();
            self.live.push(Render {
                key: key.clone(),
                rx,
            });
            let wake = ctx.clone();
            let payload = json!({"path":row["path"],"source":row["source"],"settings":settings});
            let mut args = vec![
                "project".into(),
                "preview".into(),
                root.to_owned(),
                "--edge".into(),
                edge.to_string(),
            ];
            if let Some(index) = overlay {
                args.extend(["--overlay".into(), index.to_string()]);
            }
            std::thread::spawn(move || {
                let result = call(&args, Some(&payload), &progress::Progress::new(&args), None)
                    .and_then(|bytes| {
                        let rgb = image::load_from_memory(&bytes)
                            .map_err(|e| e.to_string())?
                            .into_rgb8();
                        let mut bins = [0u32; 128];
                        for p in rgb.pixels() {
                            let [r, g, b] = p.0;
                            bins[(r as usize * 54 + g as usize * 183 + b as usize * 19) >> 9] += 1;
                        }
                        let data = egui::ColorImage::from_rgb(
                            [rgb.width() as usize, rgb.height() as usize],
                            rgb.as_raw(),
                        );
                        Ok((
                            wake.load_texture(
                                "Kehpt photograph",
                                data,
                                egui::TextureOptions::LINEAR,
                            ),
                            bins,
                        ))
                    });
                let _ = tx.send(result);
                wake.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        None
    }
    #[allow(clippy::too_many_arguments)]
    fn image(
        &mut self,
        ui: &Ui,
        dir: &str,
        i: usize,
        v: &Value,
        rect: Rect,
        placement: Placement,
        original: bool,
        overlay: Option<usize>,
    ) -> Option<Rect> {
        let mut displayed = None;
        let edge = placement.edge();
        let detail = placement == Placement::Loupe;
        let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let tile = self.fetch(ui.ctx(), dir, i, v, edge, original, overlay);
        let mut loading = tile.is_none();
        let image = match tile {
            Some(Ok((texture, _))) => Some(texture.clone()),
            Some(Err(message)) => {
                paint.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if detail {
                        message.as_str()
                    } else {
                        "Unavailable"
                    },
                    egui::FontId::proportional(12.),
                    Color32::LIGHT_GRAY,
                );
                return None;
            }
            None => None,
        };
        let image = image.or_else(|| {
            self.order
                .iter()
                .rev()
                .find(|k| {
                    k.0 == i && k.3.is_none() && (k.1 == edge || placement != Placement::Grid)
                })
                .and_then(|k| self.ready.get(k)?.as_ref().ok().map(|(t, _)| t.clone()))
        });
        if let Some(texture) = image {
            let size = texture.size_vec2();
            let fit = (rect.width() / size.x).min(rect.height() / size.y);
            let target = Rect::from_center_size(rect.center(), size * fit);
            displayed = Some(target);
            paint.image(
                texture.id(),
                target,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            loading &= detail;
        }
        if loading {
            let tick = self
                .tick
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f32();
            let center = if detail && displayed.is_some() {
                let corner = paint.clip_rect().left_top() + vec2(16., 16.);
                paint.circle_filled(corner, 12., Color32::from_black_alpha(188));
                corner
            } else {
                rect.center()
            };
            paint.circle_stroke(center, 8., Stroke::new(1_f32, Color32::from_gray(110)));
            paint.circle_filled(
                center + egui::Vec2::angled(tick * 4.) * 8.,
                2.,
                Color32::WHITE,
            );
        }
        displayed
    }
    pub(super) fn histogram(&self, ui: &mut Ui, i: usize) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.), Sense::hover());
        ui.painter().rect_filled(r, 3., Color32::from_gray(23));
        for j in 1..4 {
            ui.painter().vline(
                r.left() + r.width() * j as f32 / 4.,
                r.y_range(),
                (1., Color32::from_gray(50)),
            );
        }
        let Some((_, bins)) = self
            .order
            .iter()
            .rev()
            .find(|k| k.0 == i && k.3.is_none())
            .and_then(|k| self.ready.get(k)?.as_ref().ok())
        else {
            return;
        };
        let high = (*bins.iter().max().unwrap()).max(1) as f32;
        let w = r.width() / 128.;
        for (j, n) in bins.iter().enumerate() {
            let h = (*n as f32 / high).sqrt() * (r.height() - 4.);
            let x = r.left() + (j as f32 + 0.5) * w;
            ui.painter()
                .vline(x, r.bottom() - h..=r.bottom(), (w, Color32::from_gray(188)));
        }
    }
}
impl Room {
    fn tile(&mut self, ui: &mut Ui, i: usize, size: egui::Vec2, compact: bool) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if i == self.active && self.scroll && compact {
            response.scroll_to_me(Some(egui::Align::Center));
            self.scroll = false
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        let v = &self.photos[i];
        let active = i == self.active;
        let bg = if active {
            if ui.visuals().dark_mode {
                Color32::from_rgb(52, 66, 81)
            } else {
                Color32::from_rgb(198, 222, 248)
            }
        } else if response.hovered() {
            ui.visuals().widgets.hovered.bg_fill
        } else {
            ui.visuals().widgets.inactive.bg_fill
        };
        ui.painter().rect_filled(rect, 3., bg);
        if active {
            ui.painter()
                .rect_stroke(rect, 3., Stroke::new(2_f32, accent(ui)), StrokeKind::Inside);
        }
        let mut photo = rect.shrink(if compact { 5. } else { 10. });
        photo.max.y -= if compact { 14. } else { 34. };
        // The filmstrip is built before the canvas. Share its active
        // texture with the loupe instead of demosaicing the same file twice.
        let placement = if active && compact && self.view == View::Loupe {
            Placement::ActiveStrip
        } else {
            Placement::Grid
        };
        self.pictures
            .image(ui, &self.root, i, v, photo, placement, false, None);
        let name = base(string(v, "path"));
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(rect.shrink(3.)));
        if !compact {
            painter.text(
                rect.left_bottom() + vec2(10., -36.),
                egui::Align2::LEFT_TOP,
                name,
                egui::FontId::proportional(12.),
                ui.visuals().text_color(),
            );
        }
        if let Some(label) = v["label"].as_str() {
            let color = match label {
                "Red" => Some([242, 97, 93]),
                "Yellow" => Some([244, 199, 86]),
                "Green" => Some([120, 208, 127]),
                "Blue" => Some([102, 172, 247]),
                "Purple" => Some([196, 142, 232]),
                _ => None,
            };
            if let Some([r, g, b]) = color {
                painter.circle_filled(
                    rect.right_bottom() - vec2(11., 11.),
                    4.,
                    Color32::from_rgb(r, g, b),
                );
            }
        }
        let mut rating = "★".repeat(val(v, "star").clamp(0, 5) as usize);
        if val(v, "flag") == 1 {
            rating.push_str("  P")
        } else if val(v, "flag") == -1 {
            rating.push_str("  ×")
        }
        if v["status"].is_string() {
            rating.push_str("   LR")
        }
        painter.text(
            rect.left_bottom() + vec2(7., -4.),
            egui::Align2::LEFT_BOTTOM,
            rating,
            egui::FontId::proportional(11.),
            accent(ui),
        );
        let title = format!("{}  ·  {}", name, string(v, "name"));
        if response.clicked() {
            self.select(i)
        }
        if response.double_clicked() {
            self.select(i);
            self.view = View::Loupe;
        }
        response.on_hover_text(title);
    }
    pub(super) fn filmstrip(&mut self, ui: &mut Ui) {
        let h = ui.available_height().clamp(48., 165.);
        let w = h * 1.27;
        let stride = w + 5.;
        let selected = self
            .visible
            .iter()
            .position(|i| *i == self.active)
            .unwrap_or_default();
        let mut area = egui::ScrollArea::horizontal().id_salt("filmstrip");
        if self.scroll {
            area = area.horizontal_scroll_offset(
                (selected as f32 * stride - ui.available_width() * 0.5 + w * 0.5).max(0.),
            )
        }
        area.show_viewport(ui, |ui, view| {
            ui.set_min_width(self.visible.len() as f32 * stride);
            let first = (view.left() / stride).floor() as usize;
            let end = (view.right() / stride).ceil() as usize;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                ui.add_space(first as f32 * stride);
                for n in first..end.min(self.visible.len()) {
                    self.tile(ui, self.visible[n], vec2(w, h), true);
                }
            });
        });
    }
    pub(super) fn detail_navigator(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 108.), Sense::hover());
        ui.painter().rect_filled(rect, 3., Color32::from_gray(23));
        let i = self.active;
        let placement = if self.view == View::Loupe {
            Placement::ActiveStrip
        } else {
            Placement::Grid
        };
        if let Some(target) = self.pictures.image(
            ui,
            &self.root,
            i,
            &self.photos[i],
            rect.shrink(3.),
            placement,
            false,
            None,
        ) {
            self.detail.navigator(ui, target);
        }
        ui.weak("1:1   ·   Drag above to move");
    }
    pub(super) fn canvas(&mut self, ui: &mut Ui) {
        self.detail.sync(self.view, self.visible.is_empty());
        let actual = self.detail.enabled;
        if self.visible.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(if self.photos.is_empty() {
                    "No readable photographs in this folder"
                } else {
                    "No photographs match these filters"
                })
            });
            return;
        }
        if self.view == View::Grid {
            let n = ((ui.available_width() + 6.) / (self.cell + 6.))
                .floor()
                .max(1.) as usize;
            let w = (ui.available_width() - 6. * (n as f32 - 1.)) / n as f32;
            let h = (w * 0.78 + 32.).floor();
            ui.spacing_mut().item_spacing = vec2(6., 6.);
            let mut grid = egui::ScrollArea::vertical().id_salt("library-grid");
            if self.grid_scroll {
                let row = self
                    .visible
                    .iter()
                    .position(|&i| i == self.active)
                    .unwrap_or_default()
                    / n;
                grid = grid.vertical_scroll_offset(
                    (row as f32 * (h + 6.) - (ui.available_height() - h) * 0.5).max(0.),
                );
                self.grid_scroll = false;
            }
            grid.show_rows(ui, h, self.visible.len().div_ceil(n), |ui, rows| {
                for r in rows {
                    ui.horizontal(|ui| {
                        for k in r * n..((r + 1) * n).min(self.visible.len()) {
                            self.tile(ui, self.visible[k], vec2(w, h), false)
                        }
                    });
                }
            });
            return;
        }
        let pos = self
            .visible
            .iter()
            .position(|i| *i == self.active)
            .unwrap_or_default();
        let ids = match self.view {
            View::Compare => self.comparison(pos),
            View::Survey => self
                .visible
                .iter()
                .cycle()
                .skip(pos)
                .take(4.min(self.visible.len()))
                .copied()
                .collect(),
            _ => vec![self.active],
        };
        let area = ui.available_rect_before_wrap();
        let paired = self.view == View::Compare && ids.len() == 2;
        if !paired && actual {
            self.detail.single();
        }
        let cols = ids.len().min(2);
        let size = vec2(
            area.width() / cols as f32,
            area.height() / ids.len().div_ceil(cols) as f32,
        );
        for (n, i) in ids.into_iter().enumerate() {
            let rect = Rect::from_min_size(
                area.min + vec2(size.x * (n % cols) as f32, size.y * (n / cols) as f32),
                size,
            )
            .shrink(4.);
            let editing = self.module == Module::Develop
                && self.view == View::Loupe
                && !self.before
                && self.local.drawing(i)
                && self.photos[i]["legacy"] != true;
            let sense = if editing || actual {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let rsp = ui.interact(rect, ui.id().with(("photo", n)), sense);
            let before = self.before && i == self.active;
            let zoom = self.zoom.max(1.);
            let mut picture = rect;
            picture.max.y -= 22.;
            let anchor = if editing {
                picture.center()
            } else {
                rsp.hover_pos().unwrap_or(picture.center())
            };
            let big = Rect::from_center_size(
                picture.center() + (picture.center() - anchor) * (zoom - 1.),
                picture.size() * zoom,
            );
            let mut displayed = None;
            ui.scope(|ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(picture));
                if actual {
                    // Keep the active photo in slot zero across Loupe and Compare.
                    let pane = usize::from(paired && n == 0);
                    self.detail_view(ui, pane, i, picture, &rsp, editing);
                    return;
                }
                let overlay = if editing {
                    self.local.overlay(&self.photos[i]["settings"])
                } else {
                    None
                };
                if let Some(target) = self.pictures.image(
                    ui,
                    &self.root,
                    i,
                    &self.photos[i],
                    big,
                    Placement::Loupe,
                    before,
                    overlay,
                ) {
                    displayed = Some(target);
                    if editing {
                        self.on_photo(ui, target, &rsp);
                    }
                }
            });
            let v = &self.photos[i];
            let caption = format!(
                "{}     ·     {}",
                base(string(v, "path")),
                if before {
                    "Before"
                } else if paired && n == 0 && self.reference == Some(i) {
                    "Reference"
                } else {
                    string(v, "name")
                }
            );
            ui.painter().text(
                rect.center_bottom(),
                egui::Align2::CENTER_BOTTOM,
                caption,
                egui::FontId::proportional(12.),
                Color32::from_gray(192),
            );
            if editing {
                continue;
            }
            if rsp.double_clicked() {
                if !actual && self.view != View::Survey {
                    let centre = displayed
                        .zip(rsp.interact_pointer_pos())
                        .filter(|(r, p)| r.contains(*p))
                        .map(|(r, p)| (p - r.min) / r.size());
                    self.detail.toggle(centre);
                    self.zoom = 1.;
                } else if !actual {
                    self.zoom = if self.zoom > 1. { 1. } else { 2. };
                }
            } else if rsp.clicked() {
                self.select(i)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slider_changes_wait_for_the_current_loupe_render() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let (_tx, rx) = mpsc::channel();
        cache.live.push(Render {
            key: (2, Placement::ActiveStrip.edge(), "{}".into(), None),
            rx,
        });
        let row = json!({"settings":{"linear":{"warmth":42}}});
        assert!(cache
            .fetch(&ctx, "", 2, &row, Placement::Loupe.edge(), false, None)
            .is_none());
        assert_eq!(cache.live.len(), 1);
        assert_eq!(cache.live[0].key.2, "{}");
    }
}
