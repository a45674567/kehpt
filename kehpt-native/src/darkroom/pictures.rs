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
    aspects: HashMap<usize, f32>,
    grid: GridLayout,
}
const GUTTER: f32 = 5.;
#[derive(Default)]
struct GridLayout {
    width: f32,
    cell: f32,
    rows: Vec<GridRow>,
    height: f32,
}
#[derive(Clone)]
struct GridRow {
    span: std::ops::Range<usize>,
    top: f32,
    height: f32,
}
impl GridLayout {
    fn rebuild(&mut self, indices: &[usize], aspects: &HashMap<usize, f32>, width: f32, cell: f32) {
        self.rows.clear();
        self.width = width;
        self.cell = cell;
        self.height = 0.;
        let mut start = 0;
        let mut sum = 0.;
        for (i, k) in indices.iter().enumerate() {
            sum += aspects.get(k).copied().unwrap_or(1.);
            let height = (width - GUTTER * (i - start) as f32) / sum;
            if height <= cell * 1.16 || i + 1 == indices.len() {
                let height = height.min(cell * 1.16);
                self.rows.push(GridRow {
                    span: start..i + 1,
                    top: self.height,
                    height,
                });
                self.height += height + GUTTER;
                sum = 0.;
                start = i + 1;
            }
        }
    }
}
impl Cache {
    pub(super) fn invalidate_grid(&mut self) {
        self.grid.width = 0.;
    }
    fn aspect(&self, i: usize) -> f32 {
        self.aspects.get(&i).copied().unwrap_or(1.)
    }
}
struct Render {
    key: ImageKey,
    rx: Receiver<Tile>,
}
impl Cache {
    // Browsing in the loupe should not evict the contact sheet just because
    // its thumbnails were loaded before the oldest full preview.
    fn trim_cache(&mut self) {
        let mut large = self.order.iter().filter(|k| k.1 > 400).count();
        if large > 6 {
            self.order.retain(|key| {
                if large > 6 && key.1 > 400 {
                    large -= 1;
                    self.ready.remove(key);
                    return false;
                }
                true
            });
        }
        while self.order.len() > 180 {
            if let Some(key) = self.order.pop_front() {
                self.ready.remove(&key);
            }
        }
    }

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
        let previous_len = self.order.len();
        self.live.retain(|r| match r.rx.try_recv() {
            Ok(image) => {
                // Keep geometry after the bounded texture cache evicts a thumbnail.
                if let Ok((texture, _)) = &image {
                    let [w, h] = texture.size();
                    self.aspects.entry(r.key.0).or_insert_with(|| {
                        self.grid.width = 0.;
                        (w as f32 / h as f32).clamp(0.12, 8.)
                    });
                }
                self.order.push_back(r.key.clone());
                self.ready.insert(r.key.clone(), image);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        if self.order.len() > previous_len {
            self.trim_cache();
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
    pub(super) fn comparison_preview(
        &mut self,
        ui: &mut Ui,
        root: &str,
        index: usize,
        row: &Value,
        height: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        ui.painter().rect_filled(rect, 4., Color32::from_gray(25));
        if ui.is_rect_visible(rect) && !root.is_empty() {
            self.image(
                ui,
                root,
                index,
                row,
                rect.shrink(4.),
                Placement::Grid,
                false,
                None,
            );
        }
    }

    pub(super) fn thumbnail(&mut self, ui: &mut Ui, root: &str, index: usize, path: &str) {
        let (rect, _) = ui.allocate_exact_size(vec2(98., 78.), Sense::hover());
        if ui.is_rect_visible(rect) {
            self.image(
                ui,
                root,
                index,
                &json!({"path":path}),
                rect,
                Placement::Grid,
                true,
                None,
            );
        }
    }
    pub(super) fn histogram(&self, ui: &mut Ui, i: usize) {
        let (bounds, _) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                if ui.ctx().screen_rect().height() < 720. {
                    78.
                } else {
                    112.
                },
            ),
            Sense::hover(),
        );
        let r = bounds.expand2(vec2(21., 0.));
        // Bleed into the inspector padding, keeping the scroll area's vertical clip.
        let mut p = ui.painter().clone();
        p.set_clip_rect(
            egui::Rect::from_x_y_ranges(r.x_range(), ui.clip_rect().y_range()).intersect(r),
        );
        p.rect_filled(r, 0., theme::raised(ui));
        let Some((_, bins)) = self
            .order
            .iter()
            .rev()
            .find(|k| k.0 == i && k.3.is_none())
            .and_then(|k| self.ready.get(k)?.as_ref().ok())
        else {
            return;
        };
        let smoothed: Vec<_> = (0..bins.len())
            .map(|j| {
                let left = bins[j.saturating_sub(1)] as f32;
                let right = bins[(j + 1).min(bins.len() - 1)] as f32;
                (left + 2. * bins[j] as f32 + right).sqrt()
            })
            .collect();
        let peak = smoothed.iter().copied().fold(1., f32::max);
        let mut mesh = egui::Mesh::default();
        let mut line = Vec::with_capacity(bins.len());
        let bottom = r.bottom() - 14.;
        for (j, n) in smoothed.iter().enumerate() {
            let x = egui::lerp(r.x_range(), j as f32 / (bins.len() - 1) as f32);
            let pt = pos2(x, bottom - n / peak * (r.height() - 24.));
            line.push(pt);
            let fill = theme::sub(ui).gamma_multiply(0.27);
            mesh.colored_vertex(pt, fill);
            mesh.colored_vertex(pos2(x, bottom), fill);
            if j > 0 {
                let k = 2 * j as u32;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k, k - 1, k + 1);
            }
        }
        p.add(egui::Shape::mesh(mesh));
        p.add(egui::Shape::line(line, (1.35, theme::paper(ui))));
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
            ui.visuals().widgets.active.bg_fill
        } else if response.hovered() {
            ui.visuals().widgets.hovered.bg_fill
        } else if compact {
            Color32::TRANSPARENT
        } else {
            theme::raised(ui)
        };
        ui.painter().rect_filled(rect, 1., bg);
        let mut photo = rect;
        if compact {
            photo = photo.shrink(7.);
            photo.min.y += 14.;
        }
        // The filmstrip is built before the canvas. Share its active
        // texture with the loupe instead of demosaicing the same file twice.
        let placement = if active && compact && self.view == View::Loupe {
            Placement::ActiveStrip
        } else {
            Placement::Grid
        };
        let target = self
            .pictures
            .image(ui, &self.root, i, v, photo, placement, false, None);
        if active || response.hovered() {
            ui.painter().rect_stroke(
                target.unwrap_or(photo),
                0.,
                Stroke::new(if active { 2_f32 } else { 1_f32 }, accent(ui)),
                StrokeKind::Outside,
            );
        }
        let name = base(string(v, "path"));
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(rect.shrink(3.)));
        if compact {
            let mut job = egui::text::LayoutJob::simple_singleline(
                name.to_owned(),
                egui::FontId::proportional(10.5),
                if active { accent(ui) } else { theme::sub(ui) },
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 14.);
            painter.galley(
                rect.min + vec2(7., 3.),
                ui.fonts(|f| f.layout_job(job)),
                theme::sub(ui),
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
        if (!compact || response.hovered()) && !rating.is_empty() {
            let label =
                painter.layout_no_wrap(rating, egui::FontId::proportional(11.), Color32::WHITE);
            let anchor = rect.left_bottom() + vec2(6., -6. - label.size().y);
            painter.rect_filled(
                Rect::from_min_size(anchor, label.size()).expand(3.),
                2.,
                Color32::from_black_alpha(130),
            );
            painter.galley(anchor, label, Color32::WHITE);
        }
        let mut title = format!(
            "{}  ·  {}  ·  {}",
            name,
            string(v, "name"),
            conflict::decision_summary(v)
        );
        let label = string(v, "label");
        if !label.is_empty() {
            title.push_str("  ·  ");
            title.push_str(label);
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                active,
                &title,
            )
        });
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.),
                2.,
                Stroke::new(2.0_f32, theme::accent_bg(ui)),
                StrokeKind::Inside,
            );
        }
        if response.clicked() {
            self.select(i)
        }
        if response.double_clicked() {
            self.select(i);
            self.view = View::Loupe;
        }
        response.on_hover_text(title);
    }
    // Use the actual tile centres. Portrait and landscape frames can make
    // adjacent rows have different numbers of photos.
    pub(super) fn step_row(&mut self, delta: isize) {
        let Ok(pos) = self.visible.binary_search(&self.active) else {
            return;
        };
        let rows = &self.pictures.grid.rows;
        let index = rows.partition_point(|row| row.span.end <= pos);
        let Some(target) = index.checked_add_signed(delta).and_then(|i| rows.get(i)) else {
            return;
        };
        let Some(row) = rows.get(index) else { return };
        if row.span.end > self.visible.len() || target.span.end > self.visible.len() {
            return;
        }
        let pictures = &self.pictures;
        let visible = &self.visible;
        let centres = |r: &GridRow| {
            let height = r.height;
            r.span.clone().scan(0., move |x, i| {
                let width = pictures.aspect(visible[i]) * height;
                let centre = *x + width * 0.5;
                *x += width + GUTTER;
                Some((i, centre))
            })
        };
        let Some((_, x)) = centres(row).find(|(i, _)| *i == pos) else {
            return;
        };
        if let Some((i, _)) =
            centres(target).min_by(|(_, a), (_, b)| (a - x).abs().total_cmp(&(b - x).abs()))
        {
            self.select(self.visible[i]);
        }
    }
    pub(super) fn filmstrip(&mut self, ui: &mut Ui) {
        let h = ui.available_height().clamp(48., 165.);
        let w = (h - 6.).max(76.);
        let stride = w + 5.;
        let selected = self.visible.binary_search(&self.active).unwrap_or_default();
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
            if self.photos.is_empty() && val(&self.info, "damaged") > 0 {
                ui.add_space((ui.available_height() / 2. - 54.).max(0.));
                ui.vertical_centered(|ui| {
                    ui.heading("Kehpt couldn’t read the photo edits");
                    ui.label("Check the project for a saved copy of your work.");
                    ui.add_space(8.);
                    if theme::action(ui, "Restore Edits…", self.ready(), true) {
                        self.scan_backups(ui.ctx());
                    }
                });
                return;
            }
            ui.add_space((ui.available_height() / 2. - 54.).max(0.));
            ui.vertical_centered(|ui| {
                if self.photos.is_empty() {
                    ui.label("No readable photographs in this folder");
                } else {
                    ui.heading("No photos match these filters");
                    ui.add_space(6.);
                    if !self.query.is_empty() {
                        if theme::action(ui, "Clear search", true, false) {
                            self.query.clear();
                            self.filter();
                        }
                    } else if self.min_star > 0 {
                        if theme::action(ui, "Show all ratings", true, false) {
                            self.min_star = 0;
                            self.filter();
                        }
                    } else if theme::action(ui, "Show all photos", true, false) {
                        self.source = Source::All;
                        self.filter();
                    }
                }
            });
            return;
        }
        if self.view == View::Grid {
            ui.horizontal(|ui| {
                let title = match &self.source {
                    Source::All => "All photos",
                    Source::Picked => "Picks",
                    Source::Rejected => "Rejected",
                    Source::Review => "Check imported edits",
                    Source::Suggested => "Suggested picks",
                    Source::SecondLook => "Second Look",
                    Source::Client => "Client favourites",
                    Source::Burst(_) => "Burst",
                    Source::Folder(f) | Source::Album(f) => f,
                };
                ui.add_space(6.);
                ui.allocate_ui_with_layout(
                    vec2((ui.available_width() - 156.).max(10.), 32.),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(title).font(theme::bold(15.)))
                                .truncate(),
                        );
                    },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.);
                    let n = self.visible.len();
                    let total = self.photos.len();
                    let count = if n < total {
                        format!("{n} of {total} photos")
                    } else if n == 1 {
                        "1 photo".to_owned()
                    } else {
                        format!("{n} photos")
                    };
                    ui.label(RichText::new(count).color(theme::sub(ui)).size(12.));
                });
            });
            let width = ui.available_width();
            let cell = self.cell.max(120.);
            let layout = &mut self.pictures.grid;
            if layout.width != width || layout.cell != cell {
                layout.rebuild(&self.visible, &self.pictures.aspects, width, cell);
            }
            ui.spacing_mut().item_spacing = vec2(GUTTER, GUTTER);
            let mut grid = egui::ScrollArea::vertical().id_salt("library-grid");
            if self.grid_scroll {
                if let Ok(index) = self.visible.binary_search(&self.active) {
                    let pos = layout.rows.partition_point(|row| row.span.end <= index);
                    if let Some(row) = layout.rows.get(pos) {
                        grid = grid.vertical_scroll_offset(
                            (row.top - (ui.available_height() - row.height) * 0.5).max(0.),
                        );
                    }
                }
                self.grid_scroll = false;
            }
            grid.show_viewport(ui, |ui, view| {
                let rows = &self.pictures.grid.rows;
                let start = rows.partition_point(|r| r.top + r.height < view.top());
                let end = rows.partition_point(|r| r.top <= view.bottom());
                // Loading one tile can complete another preview. Freeze widths for the
                // visible rows so a new aspect ratio can't widen a half-drawn row.
                let visible: Vec<Vec<_>> = rows[start..end]
                    .iter()
                    .map(|row| {
                        row.span
                            .clone()
                            .map(|k| {
                                let i = self.visible[k];
                                (i, vec2(self.pictures.aspect(i) * row.height, row.height))
                            })
                            .collect()
                    })
                    .collect();
                ui.set_min_height(self.pictures.grid.height);
                if let Some(first) = rows.get(start) {
                    ui.add_space(first.top);
                }
                for row in visible {
                    ui.horizontal(|ui| {
                        for (index, size) in row {
                            self.tile(ui, index, size, false);
                        }
                    });
                }
            });
            return;
        }
        let pos = self.visible.binary_search(&self.active).unwrap_or_default();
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
            let show_caption = self.view != View::Loupe || before;
            if show_caption {
                picture.max.y -= 22.;
            }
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
            if show_caption {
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
            }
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
    fn grid_fits_mixed_orientations_without_stretching_the_last_row() {
        let mut layout = GridLayout::default();
        let aspects = HashMap::from([(7, 0.5), (2, 1.5), (3, 1.)]);
        layout.rebuild(&[7, 2, 3], &aspects, 405., 200.);
        assert_eq!(layout.rows.len(), 2);
        assert_eq!(layout.rows[0].span, 0..2);
        assert_eq!(layout.rows[0].height, 200.);
        assert_eq!(layout.rows[1].top, 205.);
        assert!(layout.rows[1].height < 233.);
        layout.rebuild(&[3], &aspects, 405., 200.);
        assert_eq!(layout.rows[0].span, 0..1);
    }
    #[test]
    fn row_keys_choose_the_closest_tile_in_a_filtered_grid() {
        let mut room = Room {
            visible: vec![0, 2, 5, 6, 9],
            active: 2,
            ..Default::default()
        };
        room.pictures.aspects = HashMap::from([(0, 0.5), (2, 1.5), (5, 1.), (6, 1.), (9, 1.)]);
        room.pictures
            .grid
            .rebuild(&room.visible, &room.pictures.aspects, 405., 200.);
        room.step_row(-1);
        assert_eq!(room.active, 2);
        room.step_row(1);
        assert_eq!(room.active, 6);
        room.step_row(1);
        assert_eq!(room.active, 9);
        room.step_row(1);
        assert_eq!(room.active, 9);
        room.step_row(-1);
        assert_eq!(room.active, 5);
    }

    #[test]
    fn loupe_eviction_keeps_older_grid_previews_within_the_total_budget() {
        let mut cache = Cache::default();
        for i in 0..183 {
            let edge = if i < 175 { 300 } else { 1600 };
            let key = (i, edge, String::new(), None);
            cache.order.push_back(key.clone());
            cache.ready.insert(key, Err("fixture".into()));
        }
        cache.trim_cache();
        assert_eq!(cache.ready.len(), 180);
        assert_eq!(cache.order.len(), 180);
        assert_eq!(cache.order.front().unwrap().0, 1);
        assert_eq!(cache.order[174].0, 177);
        assert!(cache.order.iter().all(|key| cache.ready.contains_key(key)));
    }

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
