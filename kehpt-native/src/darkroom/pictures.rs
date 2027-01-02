mod drag;
pub(crate) mod gpu;
mod grid;
mod mixer;
mod trace;
mod worker;
use super::*;
use drag::{Size, Size::Direct};
use egui::{pos2, vec2, Rect, Sense, Stroke, StrokeKind, TextureHandle};
use grid::{Aspects, GridLayout};
use kehpt_render::framing::{Distortion, Rotation};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Grid(u32),
    Comparison,
    Variation,
    Crop(Rotation, Distortion),
    ActiveStrip,
    Loupe { clipping: bool, developing: bool },
}
impl Placement {
    fn needs_clipping(self) -> bool {
        matches!(self, Self::Loupe { clipping: true, .. })
    }

    fn size(self) -> Size {
        Direct(match self {
            Self::Grid(edge) => edge,
            Self::Comparison => 800,
            Self::ActiveStrip | Self::Loupe { .. } | Self::Variation | Self::Crop(..) => 1600,
        })
    }
}

type ImageKey = (usize, Size, String, Option<local::Overlay>);
// A Fit texture can arrive before its measurements. Never borrow a scope
// from a different edit while waiting for the second message.
type Preview = (TextureHandle, Option<std::sync::Arc<scopes::Histogram>>);
type Tile = Result<Preview, String>;

fn fit_frame(bytes: &[u8], edge: u32) -> Result<([usize; 2], &[u8]), String> {
    if bytes.len() < 12 || &bytes[..4] != b"KHP1" {
        return Err("Missing preview header".into());
    }
    let w = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let h = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    if w.min(h) == 0
        || w.max(h) > edge
        || bytes.len() as u64 != 12 + 3 * u64::from(w) * u64::from(h)
    {
        return Err("Incomplete preview".into());
    }
    Ok(([w as usize, h as usize], &bytes[12..]))
}

#[derive(Default)]
pub(super) struct Cache {
    ready: HashMap<ImageKey, Tile>,
    retained: usize,
    order: VecDeque<ImageKey>,
    live: Vec<Render>,
    worker: worker::Session,
    sampling: std::sync::Weak<()>,
    drag: Option<drag::Drag>,
    gpu: gpu::Draft,
    trace: trace::Trace,
    tick: Option<Instant>,
    aspects: Aspects,
    grid: GridLayout,
    warnings: scopes::Layer,
    pub(super) board: scopes::Board,
}
struct Render {
    thumbnail_path: Option<String>,
    measuring: Option<egui::TextureId>,
    superseded: bool,
    key: ImageKey,
    ticket: Option<worker::Ticket>,
    rx: Receiver<Tile>,
}
impl Cache {
    fn can_start(&self, index: usize, size: Size, path: &str) -> bool {
        let edge = size.edge();
        let limit = if edge > 400 { 3 } else { 2 };
        self.live.len() < limit
            && !self.live.iter().any(|r| {
                // An active drag needs only its latest edit. A finished texture
                // whose scopes are still being measured no longer holds this slot.
                let same_version =
                    r.measuring.is_none() && r.key.0 == index && r.key.1.same_slot(size);
                // Virtual copies can start identical cold RAW decodes before the
                // first thumbnail writes its reduced base. Let it finish, then
                // render each version with its own settings and source checks.
                let same_thumbnail = edge <= 400
                    && !path.is_empty()
                    && r.key.1 == size
                    && r.thumbnail_path.as_deref() == Some(path);
                same_version || same_thumbnail
            })
    }

    fn tile_bytes(tile: &Tile) -> usize {
        match tile {
            Ok((texture, histogram)) => {
                texture.byte_size() + histogram.as_ref().map_or(0, |h| h.bytes())
            }
            Err(_) => 0,
        }
    }

    pub(super) fn usage(&self) -> (usize, usize) {
        (
            self.ready.values().filter(|t| t.is_ok()).count(),
            self.retained,
        )
    }

    pub(super) fn select_loupe(&mut self, current: Option<&Value>, next: Option<&Value>) {
        // This is a scheduling hint only. The engine independently rechecks
        // source identity, approvals and the exact base key on each request.
        let compatible = current.zip(next).is_some_and(|(a, b)| {
            let old = &a["settings"];
            let new = &b["settings"];
            !string(a, "path").is_empty()
                && a["path"] == b["path"]
                && a["stamp"].is_array()
                && a["stamp"] == b["stamp"]
                && a["source"] == b["source"]
                && new.as_object().is_some_and(|o| !o.is_empty())
                && old["linear"].is_object() == new["linear"].is_object()
                && old["linear"]["negative"] == new["linear"]["negative"]
        });
        if compatible {
            self.drag = None;
            self.gpu = Default::default();
            self.worker.switch_copy();
        } else {
            self.cancel_loupe();
        }
    }

    pub(super) fn cancel_loupe(&mut self) {
        self.drag = None;
        self.gpu = Default::default();
        self.worker.cancel();
    }

    pub(super) fn clear_previews(&mut self) {
        self.drag = None;
        self.gpu = Default::default();
        self.worker = worker::Session::default();
        self.trace = Default::default();
        self.live.clear();
        self.ready.clear();
        self.order.clear();
        self.warnings = Default::default();
        self.board.clear();
        self.retained = 0;
    }

    pub(super) fn trim_cache(&mut self, budget: preview::Budget) {
        self.trim_to(budget.bytes(), budget.large_limit(), 4096);
    }

    fn trim_to(&mut self, bytes: usize, large_limit: usize, entries: usize) {
        // Keep space for the filmstrip while scrubbing through full-size previews.
        let mut large = self.order.iter().filter(|k| k.1.edge() > 400).count();
        if large > large_limit {
            self.order.retain(|key| {
                if large > large_limit && key.1.edge() > 400 {
                    large -= 1;
                    if let Some(tile) = self.ready.remove(key) {
                        self.retained -= Self::tile_bytes(&tile);
                    }
                    return false;
                }
                true
            });
        }
        // Also bound tiny previews and failed requests, which have little or no pixel data.
        while self.order.len() > entries || self.retained > bytes {
            let Some(key) = self.order.pop_front() else {
                break;
            };
            if let Some(tile) = self.ready.remove(&key) {
                self.retained -= Self::tile_bytes(&tile);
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
        size: Size,
        before: bool,
        overlay: Option<local::Overlay>,
    ) -> (ImageKey, Option<&Tile>) {
        let settings = if before { &json!({}) } else { &row["settings"] };
        let edge = size.edge();
        let mut key = (i, size, settings.to_string(), overlay);
        self.fit_measurements(&mut key);
        if size.draft() {
            key.1 = self.scope_size(&key, self.board.mode(ctx));
        }
        let size = key.1;
        let mut grew = false;
        self.live.retain_mut(|r| match r.rx.try_recv() {
            // After publication the render thread only fills that texture's
            // measurements. Eviction, a new texture or a new project wins.
            Ok(reply) if r.measuring.is_some() => {
                if let (Ok((texture, Some(reading))), Some(Ok((cached, slot)))) =
                    (reply, self.ready.get_mut(&r.key))
                {
                    if Some(texture.id()) == r.measuring
                        && texture.id() == cached.id()
                        && slot.is_none()
                    {
                        self.retained += reading.bytes();
                        *slot = Some(reading);
                        ctx.request_repaint();
                        grew = true;
                    }
                }
                false
            }
            // Selection can change after the producer's final check and
            // before the UI drains the frame.
            Ok(_) if r.superseded && r.key != key => false,
            Ok(_) if r.ticket.as_ref().is_some_and(|t| !t.current()) => false,
            Ok(image) => {
                if image.is_err() && r.key.1.fit() {
                    self.gpu = Default::default();
                }
                // Keep geometry after the bounded texture cache evicts a thumbnail.
                if let Ok((texture, reading)) = &image {
                    let [w, h] = texture.size();
                    let i = r.key.0;
                    if self
                        .grid
                        .observe_preview(&mut self.aspects, i, w as f32 / h as f32)
                    {
                        ctx.request_repaint();
                    }
                    // Upgrading the same pixels to full scopes must not cost
                    // another Fit cache slot. Late readings for the retired
                    // texture will fail the exact-key check above.
                    if r.key.1 == Direct(1600) && r.key.3.is_none() {
                        let previous = (i, Size::HistogramFit, r.key.2.clone(), None);
                        if let Some(tile) = self.ready.remove(&previous) {
                            self.retained -= Self::tile_bytes(&tile);
                            self.order.retain(|key| *key != previous);
                        }
                    }
                    if reading.is_none() {
                        r.measuring = Some(texture.id());
                        // Both messages may already be queued in this repaint.
                        ctx.request_repaint();
                    }
                }
                self.retained += Self::tile_bytes(&image);
                self.order.push_back(r.key.clone());
                self.ready.insert(r.key.clone(), image);
                grew = true;
                r.measuring.is_some()
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => {
                if !r.superseded {
                    if let Some(ticket) = r.ticket.as_ref().filter(|t| t.current()) {
                        self.gpu.complete(ticket, &r.key);
                    }
                }
                false
            }
        });
        if grew {
            self.trim_cache(preview::Preferences::get(ctx).budget);
        }
        if self.ready.contains_key(&key) {
            // A cached Fit adjustment can overtake an in-flight render during
            // a drag. Keep the slot occupied, but never let its late reply
            // displace the newer texture as the next slider placeholder.
            if size.fit()
                && !before
                && overlay.is_none()
                && key.2 != "{}"
                && self.ready[&key].is_ok()
            {
                for pending in &mut self.live {
                    if pending.measuring.is_none()
                        && pending.key.0 == i
                        && pending.key.1.same_slot(size)
                        && pending.key.3.is_none()
                        && pending.key.2 != "{}"
                        // An idle GPU upload belongs to the very Fit frame
                        // being shown. Redrawing it must not cancel that work.
                        && (pending.key.2 != key.2 || !pending.ticket.as_ref().is_some_and(|t|t.gpu.is_some()))
                    {
                        pending.superseded = true;
                    }
                }
            }
            if self.order.back() != Some(&key) {
                // Grid hits usually visit the oldest entries in order.
                if let Some(position) = self.order.iter().position(|k| k == &key) {
                    self.order.remove(position);
                }
                self.order.push_back(key.clone());
            }
            let tile = self.ready.get(&key);
            return (key, tile);
        }
        if self.gpu.matches(ctx, &key, row) {
            return (key, None);
        }
        let path = string(row, "path");
        if self.can_start(i, size, path) {
            let (tx, rx) = mpsc::channel();
            let wake = ctx.clone();
            // Keep the direct JPEG route for grid cells and neutral display
            // files. A RAW Fit request can also deliver a camera preview.
            let camera = size.full_fit()
                && !before
                && overlay.is_none()
                && std::path::Path::new(path)
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|ext| {
                        !matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "tif" | "tiff"
                        )
                    });
            let stream_rgb = edge > 400
                && (camera
                    || overlay.is_some()
                    || settings.as_object().is_some_and(|s| !s.is_empty()));
            let ticket = (stream_rgb
                && size.fit()
                && overlay.is_none()
                && std::env::var_os("KEHPT_DISABLE_PREVIEW_WORKER").is_none())
            .then(|| {
                let mut ticket = self.worker.ticket();
                ticket.gpu = self.gpu.request(ctx, &key, row);
                if camera {
                    ticket.allow_camera(ctx);
                }
                ticket
            });
            let request = (trace::enabled() && edge > 400)
                .then(|| self.trace.request(&key, ticket.as_ref().map(|t| t.id)));
            // Keep each render in the bounded live queue until both messages
            // arrive. A previous frame's measurements must never force a new
            // drag or the full-quality release to wait for its own scopes.
            let early = size.fit()
                && stream_rgb
                && overlay.is_none()
                && std::env::var_os("KEHPT_SYNC_SCOPES").is_none();
            self.live.push(Render {
                thumbnail_path: (edge <= 400).then(|| path.to_owned()),
                measuring: None,
                superseded: false,
                key: key.clone(),
                ticket: ticket.clone(),
                rx,
            });
            let spatial = size.spatial() && overlay.is_none();
            let queued = Instant::now();
            let payload = json!({"path":row["path"],"source":row["source"],"stamp":row["stamp"],
                "id":row["id"],"revision":row["revision"],"settings":settings});
            let mut args = vec![
                "project".into(),
                if stream_rgb { "detail" } else { "preview" }.into(),
                root.to_owned(),
                "--edge".into(),
                edge.to_string(),
            ];
            if let Some(view) = overlay {
                view.arguments(&mut args);
            }
            std::thread::spawn(move || {
                let current = || ticket.as_ref().is_none_or(worker::Ticket::current);
                let started = Instant::now();
                let Some(response) =
                    worker::render(ticket.as_ref(), &args[2], size, &payload, engine, || {
                        call(&args, Some(&payload), &progress::Progress::new(&args), None)
                    })
                else {
                    if let Some(id) = request {
                        eprintln!("discard request={id} reason=cancelled");
                    }
                    // A cancelled request releases a queue slot even if it
                    // has no image to send. Disconnect before waking the UI.
                    drop(tx);
                    wake.request_repaint();
                    return;
                };
                if let (Some(gpu), Ok(bytes)) =
                    (ticket.as_ref().and_then(|t| t.gpu.as_ref()), &response)
                {
                    // A transport failure may have retried through the CLI.
                    // Its regular RGB frame still goes through the CPU path.
                    if bytes.is_empty() || bytes.starts_with(b"KHL1") {
                        if current() {
                            gpu.publish(response.unwrap());
                        }
                        drop(tx);
                        wake.request_repaint();
                        return;
                    }
                }
                let mut published = false;
                let result = response.and_then(|bytes| {
                    if !current() {
                        return Err("Preview cancelled".into());
                    }
                    let received = Instant::now();
                    let decoded;
                    let (size, pixels) = if stream_rgb {
                        fit_frame(&bytes, edge)?
                    } else {
                        decoded = image::load_from_memory(&bytes)
                            .map_err(|e| e.to_string())?
                            .into_rgb8();
                        ([decoded.width() as usize, decoded.height() as usize], decoded.as_raw().as_slice())
                    };
                    let data = egui::ColorImage::from_rgb(size, pixels);
                    let texture = wake.load_texture("Kehpt photograph", data, egui::TextureOptions::LINEAR);
                    let submitted = Instant::now();
                    if early {
                        if !current() || tx.send(Ok((texture.clone(), None))).is_err() {
                            return Err("Preview cancelled".into());
                        }
                        published = true;
                        wake.request_repaint();
                    }
                    let histogram = scopes::Histogram::measure(
                        pixels,
                        spatial.then_some(size[0]),
                    );
                    if let Some(id) = request {
                        eprintln!("fit request={id} texture={:?} edge={edge} queue_us={} render_us={} histogram_us={} texture_submit_us={} early={published} spatial={spatial}",
                            texture.id(),(started-queued).as_micros(),(received-started).as_micros(),
                            submitted.elapsed().as_micros(),(submitted-received).as_micros());
                    }
                    if let Some(ticket) = &ticket {
                        ticket.recycle(bytes);
                    }
                    Ok((texture, Some(std::sync::Arc::new(histogram))))
                });
                if let Some(id) = request {
                    if result.is_err() || (!published && !current()) {
                        let reason = if current() { "failed" } else { "cancelled" };
                        eprintln!("discard request={id} reason={reason}");
                    }
                }
                if published || current() {
                    let _ = tx.send(result);
                }
                drop(tx);
                wake.request_repaint();
            });
        }
        // Successful replies wake the UI immediately. Keep a slow backstop
        // for interrupted jobs without redrawing a stationary photo at 20 Hz.
        ctx.request_repaint_after(Duration::from_millis(500));
        (key, None)
    }

    fn matching_preview(
        &self,
        i: usize,
        settings: &str,
        overlay: Option<local::Overlay>,
        allow_draft: bool,
    ) -> Option<&Preview> {
        self.order
            .iter()
            .filter(|k| k.0 == i && k.2 == settings && k.3 == overlay)
            .filter(|k| allow_draft || !k.1.draft())
            .filter_map(|k| Some((k.1, self.ready.get(k)?.as_ref().ok()?)))
            // A direct Compare frame can have the same edge as the active
            // draft but different pixels. Prefer the matching Fit path.
            .max_by_key(|(size, _)| (size.fit(), size.edge(), size.spatial()))
            .map(|(_, preview)| preview)
    }

    fn placeholder(&self, key: &ImageKey, placement: Placement) -> Option<TextureHandle> {
        let allow_draft = matches!(
            placement,
            Placement::Loupe {
                developing: true,
                clipping: false
            } | Placement::ActiveStrip
        );
        if let Some((texture, _)) = self.matching_preview(key.0, key.2.as_str(), key.3, allow_draft)
        {
            return Some(texture.clone());
        }
        // Hold the previous adjustment during Develop slider updates only.
        // A comparison, original or mask must never borrow another recipe.
        if !matches!(
            placement,
            Placement::Loupe {
                developing: true,
                ..
            }
        ) || key.3.is_some()
            || key.2 == "{}"
        {
            return None;
        }
        self.order
            .iter()
            .rev()
            .filter(|k| {
                k.0 == key.0
                    && k.1.same_slot(key.1)
                    && (allow_draft || !k.1.draft())
                    && k.2 != "{}"
                    && k.3.is_none()
            })
            .find_map(|k| {
                self.ready
                    .get(k)?
                    .as_ref()
                    .ok()
                    .map(|(texture, _)| texture.clone())
            })
    }
    fn camera_preview(&self, key: &ImageKey) -> Option<TextureHandle> {
        self.live
            .iter()
            .find(|r| &r.key == key && r.measuring.is_none() && !r.superseded)?
            .ticket
            .as_ref()?
            .camera_preview()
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
        overlay: Option<local::Overlay>,
    ) -> Option<Rect> {
        let mut displayed = None;
        let size = if self.drag.is_some() && !original && overlay.is_none() {
            self.drag_size(
                i,
                v,
                placement,
                ui.input(|input| input.pointer.primary_down()),
            )
        } else {
            placement.size()
        };
        let detail = matches!(
            placement,
            Placement::Loupe { .. }
                | Placement::Comparison
                | Placement::Variation
                | Placement::Crop(..)
        );
        let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        if offline_original(v) {
            let message = if detail && rect.width() >= 340. {
                "Original offline
Reconnect the drive and reload the project."
            } else {
                "Offline"
            };
            paint.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                message,
                egui::FontId::proportional(12.),
                Color32::LIGHT_GRAY,
            );
            return None;
        }
        let size = if size.full_fit()
            && overlay.is_none()
            && !placement.needs_clipping()
            && self.board.mode(ui.ctx()) == scopes::Mode::Histogram
        {
            Size::HistogramFit
        } else {
            size
        };
        let (key, tile) = self.fetch(ui.ctx(), dir, i, v, size, original, overlay);
        let tile_ready = tile.is_some();
        let measured = matches!(tile, Some(Ok((_, Some(_)))));
        let mut loading = !tile_ready;
        let mut warnings = None;
        let image = match tile {
            Some(Ok((texture, histogram))) => {
                if placement.needs_clipping() && overlay.is_none() && !original {
                    warnings = histogram.clone();
                    loading |= warnings.is_none();
                }
                Some(texture.clone())
            }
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
        // With the strip hidden, a mask overlay may be the only image
        // requested. Keep the scopes on clean pixels in this case too.
        if tile_ready && overlay.is_some() && self.board.needs_clean_photo() {
            let clean = if self.board.mode(ui.ctx()) == scopes::Mode::Histogram {
                Size::HistogramFit
            } else {
                Direct(1600)
            };
            self.fetch(ui.ctx(), dir, i, v, clean, original, None);
        }
        if measured
            && size.full_fit()
            && !original
            && overlay.is_none()
            && matches!(
                placement,
                Placement::Loupe {
                    developing: true,
                    clipping: false
                }
            )
            && self.live.is_empty()
            && !ui.input(|i| i.pointer.primary_down())
            && self.board.mode(ui.ctx()) == scopes::Mode::Histogram
            && self.gpu.needs_base(&paint, rect, v)
        {
            self.fetch(ui.ctx(), dir, i, v, Size::Draft(800), false, None);
        }
        if !tile_ready
            && !original
            && overlay.is_none()
            && matches!(
                placement,
                Placement::Loupe {
                    developing: true,
                    clipping: false
                } | Placement::ActiveStrip
            )
            && self
                .gpu
                .paint(&paint, rect, &key, v, placement, &mut self.trace)
        {
            // As for the CPU draft, local tools must wait for settled pixels.
            return None;
        }
        let mut image = image.or_else(|| self.placeholder(&key, placement));
        let mut camera = false;
        if image.is_none()
            && !original
            && overlay.is_none()
            && matches!(
                placement,
                Placement::Loupe {
                    clipping: false,
                    ..
                }
            )
        {
            image = self.camera_preview(&key);
            camera = image.is_some();
        }
        if let Some(texture) = image {
            let mut size = texture.size_vec2();
            if let Placement::Crop(rotation, _) = placement {
                if rotation.swaps_axes() {
                    size = vec2(size.y, size.x);
                }
            }
            let fit = (rect.width() / size.x).min(rect.height() / size.y);
            let target = Rect::from_center_size(rect.center(), size * fit);
            displayed = Some(target);
            if let Placement::Crop(rotation, distortion) = placement {
                crop::paint(&paint, texture.id(), target, rotation, distortion);
            } else {
                paint.image(
                    texture.id(),
                    target,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            if let Some(hist) = warnings {
                if let Some(layer) = self.warnings.get(ui.ctx(), &texture, &hist) {
                    paint.image(
                        layer.id(),
                        target,
                        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        Color32::WHITE,
                    );
                } else {
                    loading |= hist.has_clipping();
                }
            }
            if trace::enabled()
                && matches!(
                    placement,
                    Placement::Loupe {
                        developing: true,
                        ..
                    }
                )
                && !original
                && overlay.is_none()
                && target.intersects(paint.clip_rect())
            {
                let source = if camera {
                    trace::Source::Quick
                } else if tile_ready {
                    trace::Source::Cpu
                } else {
                    trace::Source::Placeholder
                };
                self.trace.paint(&paint, &key, texture.id(), source);
            }
            loading &= detail;
        }
        if loading {
            // Only the moving indicator needs periodic frames while decoding.
            ui.ctx().request_repaint_after(Duration::from_millis(125));
            let tick = self
                .tick
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_secs_f32();
            let center = if detail && displayed.is_some() {
                let corner = paint.clip_rect().left_top() + vec2(16., 16.);
                if camera {
                    let label = paint.layout_no_wrap(
                        "Quick preview".into(),
                        egui::FontId::proportional(12.),
                        Color32::WHITE,
                    );
                    let badge = Rect::from_min_size(
                        corner - vec2(12., 12.),
                        vec2(label.size().x + 38., 24.),
                    );
                    paint.rect_filled(badge, 12., Color32::from_black_alpha(205));
                    let pos = corner + vec2(16., -label.size().y * 0.5);
                    paint.galley(pos, label, Color32::WHITE);
                } else {
                    paint.circle_filled(corner, 12., Color32::from_black_alpha(188));
                }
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
        // Avoid accepting local gestures on a stale fallback thumbnail.
        displayed.filter(|_| tile_ready)
    }
    pub(super) fn crop_preview(
        &mut self,
        ui: &Ui,
        root: &str,
        row: &Value,
        area: Rect,
        rotation: Rotation,
        distortion: Distortion,
    ) -> Option<Rect> {
        if root.is_empty() {
            return None;
        }
        self.image(
            ui,
            root,
            0,
            row,
            area,
            Placement::Crop(rotation, distortion),
            false,
            None,
        )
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
                Placement::Comparison,
                false,
                None,
            );
        }
    }

    pub(super) fn stack_cover(
        &mut self,
        ui: &Ui,
        root: &str,
        index: usize,
        row: &Value,
        rect: Rect,
    ) {
        ui.painter().rect_filled(rect, 3., Color32::from_gray(22));
        if ui.is_rect_visible(rect) && !root.is_empty() {
            self.image(
                ui,
                root,
                index,
                row,
                rect,
                Placement::Grid(300),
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
                Placement::Grid(300),
                true,
                None,
            );
        }
    }
    // Read only the measurement paired with the current clean preview.
    // A thumbnail or a previous draft cannot stand in for a pending Fit frame.
    fn scope_reading(
        &self,
        i: usize,
        row: &Value,
        before: bool,
    ) -> Option<std::sync::Arc<scopes::Histogram>> {
        let settings = if before {
            "{}".to_owned()
        } else {
            row["settings"].to_string()
        };
        if !self.board.active {
            return self
                .matching_preview(i, &settings, None, self.dragging(i, &settings))?
                .1
                .clone();
        }
        let dragging = !before && self.dragging(i, &settings);
        let (_, (_, reading)) = self
            .order
            .iter()
            .filter(|k| {
                k.0 == i
                    && k.2 == settings
                    && k.3.is_none()
                    && k.1.fit()
                    && (dragging || !k.1.draft())
            })
            .filter_map(|k| Some((k.1, self.ready.get(k)?.as_ref().ok()?)))
            .max_by_key(|(size, _)| (size.edge(), size.spatial()))?;
        reading.clone()
    }
}
impl Room {
    pub(super) fn develop_scopes(&self) -> bool {
        self.module == Module::Develop
            && self.view == View::Loupe
            && !self.detail.enabled
            && !self.info_open
            && !self.visible.is_empty()
    }
    pub(super) fn show_scopes(&mut self, ui: &mut Ui, area: Option<Rect>) {
        let i = self.active;
        if area.is_some() && !self.pictures.board.floating() {
            return;
        }
        let before = self.original_view(i);
        let row = self.colour.preview_row(i, &self.photos[i]);
        let mask = if self.develop_scopes() && !before {
            self.local
                .scope_mask(i, &row["settings"])
                .map(|index| (self.root.as_str(), index))
        } else {
            None
        };
        let input = scopes::Input {
            tile: self.pictures.scope_reading(i, row, before),
            row,
            mask,
            before,
            grid: self.view == View::Grid,
        };
        if let Some(area) = area {
            self.pictures.board.overlay(ui.ctx(), area, input);
            if !self.pictures.board.floating() {
                self.hidden = false;
                self.set_sidebar(sidebars::Side::Inspector, true);
            }
        } else {
            self.pictures.board.dock(ui, input);
        }
    }
    fn tile(&mut self, ui: &mut Ui, i: usize, size: egui::Vec2, grid_edge: Option<u32>) {
        let compact = grid_edge.is_none();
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
            Placement::Grid(grid_edge.unwrap_or(300))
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
        let pinned = self.is_reference(i);
        if compact {
            let mut job = egui::text::LayoutJob::simple_singleline(
                if pinned {
                    format!("REF  ·  {name}")
                } else {
                    name.to_owned()
                },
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
        if let Some(color) = filters::swatch(filters::label(string(v, "label"))) {
            painter.circle_filled(rect.right_bottom() - vec2(11., 11.), 4., color);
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
        if !compact {
            if let Some(issue) = self.import_check.badge(string(v, "path")) {
                let text = if rect.width() < 110. { "!" } else { issue };
                let galley = painter.layout_no_wrap(
                    text.into(),
                    egui::FontId::proportional(11.),
                    Color32::BLACK,
                );
                let origin = rect.min + vec2(8., 8.);
                painter.rect_filled(
                    Rect::from_min_size(origin, galley.size()).expand(3.),
                    3.,
                    Color32::from_rgb(255, 191, 123),
                );
                painter.galley(origin, galley, Color32::BLACK);
                title.push_str(&format!("  ·  {issue} at last import check"));
            }
        }
        if let Some(id) = v["stack"].as_i64() {
            let members = self.index.stacks.members(id);
            if let Ok(pos) = stacks::find(&self.photos, members, i) {
                title.push_str(&format!(
                    "  ·  Stack {id}  ·  {} of {}",
                    pos + 1,
                    members.len()
                ));
                if !compact
                    && rect.width() >= 100.
                    && self.import_check.badge(string(v, "path")).is_none()
                {
                    let caption = if matches!(self.source, Source::Stack(_)) {
                        format!("{} / {}", pos + 1, members.len())
                    } else {
                        format!("Stack  ·  {}", members.len())
                    };
                    let label = painter.layout_no_wrap(caption, theme::bold(11.), Color32::WHITE);
                    let origin = rect.min + vec2(9., 8.);
                    painter.rect_filled(
                        Rect::from_min_size(origin, label.size()).expand(3.),
                        3.,
                        Color32::from_black_alpha(180),
                    );
                    painter.galley(origin, label, Color32::WHITE);
                }
            }
        }
        let label = string(v, "label");
        if !label.is_empty() {
            title.push_str("  ·  ");
            title.push_str(label);
        }
        if pinned {
            title.push_str("  ·  Pinned reference");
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
        if !pinned && response.clicked() {
            self.select(i)
        }
        if !pinned && response.double_clicked() {
            self.select(i);
            self.view = View::Loupe;
        }
        response.on_hover_text(title);
    }
    pub(super) fn filmstrip(&mut self, ui: &mut Ui) {
        let h = ui.available_height().clamp(48., 165.);
        let w = (h - 6.).max(76.);
        let stride = w + 5.;
        let selected = self.visible_position(self.active).unwrap_or_default();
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
                    self.tile(ui, self.visible[n], vec2(w, h), None);
                }
            });
        });
    }
    pub(super) fn detail_navigator(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 108.), Sense::hover());
        ui.painter().rect_filled(rect, 3., Color32::from_gray(23));
        let i = self.active;
        let placement = if self.variation_reference().is_some() {
            Placement::Variation
        } else if self.view == View::Loupe {
            Placement::ActiveStrip
        } else {
            Placement::Grid(300)
        };
        if let Some(target) = self.pictures.image(
            ui,
            &self.root,
            i,
            &self.photos[i],
            rect.shrink(3.),
            placement,
            self.original_view(i),
            None,
        ) {
            self.detail.navigator(ui, target);
        }
        ui.horizontal_wrapped(|ui| {
            ui.weak("1:1");
            self.peaking_control(ui);
        });
        self.peaking_sensitivity(ui);
    }
    pub(super) fn canvas(&mut self, ui: &mut Ui) {
        let targeting = self.targeting(ui);
        let pinning = self.pinning();
        self.detail.sync(
            self.view,
            self.visible.is_empty(),
            pinning && self.pins.has_points(),
        );
        let actual = self.detail.enabled;
        if self.visible.is_empty() {
            if self.photos.is_empty() && val(&self.info, "damaged") > 0 && !self.copy_incomplete() {
                ui.add_space((ui.available_height() / 2. - 54.).max(0.));
                ui.vertical_centered(|ui| {
                    ui.heading("Kehpt couldn’t read the photo edits");
                    if self.linked_project() {
                        ui.label("Open a backup of the project folder to recover these edits.");
                        if theme::action(ui, "Open Folder…", self.ready(), true) {
                            self.choose_folder(ui.ctx());
                        }
                        return;
                    }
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
                if self.photos.is_empty() && self.copy_incomplete() {
                    ui.heading("Lightroom migration incomplete");
                    ui.add_space(6.);
                    ui.label("Reconnect the source drives to check the files and resume.");
                    ui.add_space(10.);
                    self.resume_button(ui);
                } else if self.photos.is_empty() {
                    ui.heading("No supported photos found");
                    ui.add_space(6.);
                    ui.label("Choose a folder with JPEG, TIFF or supported camera RAW files.");
                    ui.add_space(10.);
                    if theme::action(ui, "Open Folder…", self.ready(), true) {
                        self.choose_folder(ui.ctx());
                    }
                } else {
                    ui.heading("No photos match these filters");
                    ui.add_space(6.);
                    if !self.query.is_empty() && theme::action(ui, "Clear search", true, false) {
                        self.query.clear();
                        self.filter();
                    }
                    if self.filters.active() {
                        if theme::action(ui, "Clear photo filters", true, false) {
                            self.clear_filters();
                        }
                    } else if self.query.is_empty()
                        && theme::action(ui, "Show all photos", true, false)
                    {
                        self.source = Source::All;
                        self.filter();
                    }
                }
            });
            return;
        }
        if self.view == View::Grid {
            self.photo_grid(ui);
            return;
        }
        let pos = self.visible_position(self.active).unwrap_or_default();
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
        let variation = paired && self.variation_reference().is_some();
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
            let sense = if targeting || editing || actual {
                Sense::click_and_drag()
            } else {
                Sense::click()
            };
            let rsp = ui.interact(rect, ui.id().with(("photo", n)), sense);
            let before = self.original_view(i);
            let zoom = self.zoom.max(1.);
            let mut picture = rect;
            let show_caption = self.view != View::Loupe || before;
            if show_caption {
                picture.max.y -= 22.;
            }
            let anchor = if editing || targeting {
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
                    self.local.inspection(&self.photos[i]["settings"])
                } else {
                    None
                };
                if let Some(target) = self.pictures.image(
                    ui,
                    &self.root,
                    i,
                    self.colour.preview_row(i, &self.photos[i]),
                    big,
                    if variation {
                        Placement::Variation
                    } else {
                        Placement::Loupe {
                            clipping: self.clipping && self.clipping_available(),
                            developing: self.module == Module::Develop
                                && self.view == View::Loupe
                                && !before,
                        }
                    },
                    before,
                    overlay,
                ) {
                    displayed = Some(target);
                    if editing {
                        self.on_photo(ui, target, &rsp);
                    } else if pinning {
                        self.pins
                            .on_photo(ui, target, &rsp, &self.photos[i]["settings"]);
                    }
                }
            });
            if targeting {
                self.target_photo(ui, displayed, &rsp);
                continue;
            }
            let v = &self.photos[i];
            if show_caption {
                let caption = if variation {
                    let role = if n == 0 {
                        "Reference"
                    } else {
                        self.assisted.variations.label(i)
                    };
                    let mode = if before { "Original" } else { "Edited view" };
                    format!("{role}  ·  {mode}  ·  {}", base(string(v, "path")))
                } else {
                    format!(
                        "{}     ·     {}",
                        if matches!(self.source, Source::Copies(_)) {
                            string(v, "path")
                        } else {
                            base(string(v, "path"))
                        },
                        if before {
                            "Before"
                        } else if self.is_reference(i) {
                            "Reference"
                        } else if paired && self.reference.is_some() {
                            "Candidate"
                        } else {
                            string(v, "name")
                        }
                    )
                };
                ui.painter().with_clip_rect(rect).text(
                    rect.center_bottom(),
                    egui::Align2::CENTER_BOTTOM,
                    caption,
                    egui::FontId::proportional(12.),
                    Color32::from_gray(192),
                );
            }
            if editing || pinning {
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
            } else if rsp.clicked() && !(self.is_reference(i) || variation && n == 0) {
                self.select(i)
            }
        }
    }
}

// Exercise the desktop transport with the temporary home and approval from
// the linked reopen fixture. A restart or CLI fallback invalidates the run.
#[cfg(test)]
pub(super) fn linked_trial(
    root: &str,
    command: std::process::Command,
) -> impl FnMut(&Value) -> Vec<u8> + '_ {
    let mut session = worker::Session::default();
    let mut launch = Some(command);
    move |row| {
        worker::render(
            Some(&session.ticket()),
            root,
            Direct(96),
            row,
            || Ok(launch.take().expect("Unexpected second worker launch")),
            || panic!("Unexpected linked preview fallback"),
        )
        .unwrap()
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clicking_a_reference_outside_the_queue_cannot_redirect_a_rating() {
        let room = Room {
            module: Module::Cull,
            view: View::Compare,
            photos: vec![
                json!({"path":"a","settings":{}}),
                json!({"path":"b","settings":{}}),
            ],
            active: 1,
            visible: vec![1],
            reference: Some(0),
            ..Default::default()
        };
        check_reference_click(room);
    }

    #[test]
    fn clicking_the_left_variation_does_not_change_the_candidate() {
        let mut room = Room {
            module: Module::Cull,
            photos: vec![
                json!({"path":"a","stamp":1,"settings":{"exposure":0.25}}),
                json!({"path":"b","stamp":2,"settings":{"exposure":-0.5}}),
            ],
            ..Default::default()
        };
        room.receive_suggestions(json!({"analysis":[
            {"path":"b","stamp":2,"group":2,"variation":{"reference":"a","kind":"brightness","delta":45}},
            {"path":"a","stamp":1,"group":1}
        ]}));
        room.review_set(Source::Variations(None));
        assert_eq!(room.comparison(0), [0, 1]);
        assert_eq!(room.visible, [1]);
        assert!(room.reference.is_none());
        check_reference_click(room);
    }

    fn check_reference_click(mut room: Room) {
        let ctx = Context::default();
        for i in 0..2 {
            room.pictures.ready.insert(
                (i, Placement::ActiveStrip.size(), "{}".into(), None),
                Err("fixture".into()),
            );
        }
        let pos = egui::pos2(130., 100.);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![click(true)],
            vec![click(false)],
        ] {
            let input = egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600., 320.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| room.canvas(ui));
            });
        }
        assert!(room.pictures.live.is_empty());
        room.decision("flag", json!(1));
        assert_eq!(room.active, 1);
        assert_eq!(room.pending, [1]);
        assert!(room.photos[0].get("flag").is_none());
    }

    #[test]
    fn fit_pixels_require_a_complete_bounded_frame() {
        let bytes = [
            b"KHP1".as_slice(),
            &2u32.to_le_bytes(),
            &1u32.to_le_bytes(),
            &[0, 1, 255, 3, 4, 5],
        ]
        .concat();
        assert_eq!(fit_frame(&bytes, 2).unwrap(), ([2, 1], &bytes[12..]));
        assert!(fit_frame(&bytes, 1).is_err());
        assert!(fit_frame(&bytes[..17], 2).is_err());
        assert!(fit_frame(&bytes[4..], 2).is_err());
    }
    #[test]
    fn loupe_eviction_keeps_older_grid_previews_within_the_total_budget() {
        let mut cache = Cache::default();
        for i in 0..183 {
            let edge = if i < 175 { 300 } else { 1600 };
            let key = (i, Direct(edge), String::new(), None);
            cache.order.push_back(key.clone());
            cache.ready.insert(key, Err("fixture".into()));
        }
        cache.trim_to(128 << 20, 6, 180);
        assert_eq!(cache.ready.len(), 180);
        assert_eq!(cache.order.len(), 180);
        assert_eq!(cache.order.front().unwrap().0, 1);
        assert_eq!(cache.order[174].0, 177);
        assert!(cache.order.iter().all(|key| cache.ready.contains_key(key)));
    }

    #[test]
    fn waiting_photo_only_ticks_for_the_indicator_and_accepts_a_ready_frame() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let row = json!({"path":"photo.dng","settings":{"linear":{}}});
        let key = (0, Direct(300), row["settings"].to_string(), None);
        let (tx, rx) = mpsc::channel();
        cache.live.push(Render {
            thumbnail_path: Some("photo.dng".into()),
            measuring: None,
            superseded: false,
            key: key.clone(),
            ticket: None,
            rx,
        });
        let draw = |cache: &mut Cache| {
            let mut ready = false;
            let output = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let rect = Rect::from_min_size(ui.min_rect().min, vec2(160., 120.));
                    ready = cache
                        .image(ui, "", 0, &row, rect, Placement::Grid(300), false, None)
                        .is_some();
                });
            });
            (
                ready,
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            )
        };
        // Discard egui's start-up repaints before measuring the idle timer.
        for _ in 0..4 {
            assert!(!draw(&mut cache).0);
        }
        let (_, delay) = draw(&mut cache);
        assert!(
            (Duration::from_millis(90)..=Duration::from_millis(125)).contains(&delay),
            "{delay:?}"
        );
        let texture = ctx.load_texture(
            "ready",
            egui::ColorImage::new([40, 30], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        tx.send(Ok((
            texture.clone(),
            Some(std::sync::Arc::new(scopes::Histogram::measure(
                &[255; 3], None,
            ))),
        )))
        .unwrap();
        assert!(draw(&mut cache).0);
        assert_eq!(cache.ready[&key].as_ref().unwrap().0.id(), texture.id());
        assert!(cache.live.is_empty());
    }

    #[test]
    fn virtual_copies_wait_for_a_shared_thumbnail_base_only_while_it_is_loading() {
        let mut cache = Cache::default();
        let ctx = Context::default();
        let path = "Trip/Frame.dng";
        let (tx, rx) = mpsc::channel();
        let settings = json!({"linear":{}});
        let row = json!({"path":path,"settings":settings});
        let copy = json!({"path":path,"settings":{"linear":{},"exposure":1}});
        cache.live.push(Render {
            thumbnail_path: Some(path.into()),
            measuring: None,
            superseded: false,
            key: (0, Direct(300), settings.to_string(), None),
            ticket: None,
            rx,
        });
        assert!(cache
            .fetch(&ctx, "", 1, &copy, Direct(300), false, None)
            .1
            .is_none());
        assert_eq!(cache.live.len(), 1);
        assert!(!cache.can_start(1, Direct(300), path));
        assert!(cache.can_start(1, Direct(300), "Other/Frame.dng"));
        assert!(cache.can_start(1, Direct(1600), path));
        assert!(cache.can_start(1, Direct(200), path));
        // Failure must also release the slot. Never copy a version's error
        // to another version or reuse its developed thumbnail.
        tx.send(Err("decode failed".into())).unwrap();
        assert!(cache
            .fetch(&ctx, "", 0, &row, Direct(300), false, None)
            .1
            .unwrap()
            .is_err());
        assert!(cache.can_start(1, Direct(300), path));
        assert!(!cache.ready.keys().any(|key| key.0 == 1));
    }

    #[test]
    fn byte_budget_counts_masks_and_evicts_the_least_recently_viewed_photo() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let key = |i| (i, Direct(1600), "{}".to_owned(), None);
        let row = json!({"settings":{}});
        let mut total = 0;
        let mut costs = vec![];
        for (i, width) in [100, 20, 50].into_iter().enumerate() {
            let len = width * 10;
            let data = egui::ColorImage::new([width, 10], Color32::BLACK);
            let tex = ctx.load_texture("test", data, egui::TextureOptions::LINEAR);
            let h = scopes::Histogram::measure(&vec![0; len * 3], Some(width));
            costs.push(4 * len + h.bytes());
            total += costs[i];
            let (tx, rx) = mpsc::channel();
            tx.send(Ok((tex, Some(std::sync::Arc::new(h))))).unwrap();
            cache.live.push(Render {
                thumbnail_path: None,
                measuring: None,
                superseded: false,
                key: key(i),
                ticket: None,
                rx,
            });
            assert!(cache
                .fetch(&ctx, "", i, &row, Direct(1600), false, None)
                .1
                .is_some());
        }
        assert_eq!(cache.usage(), (3, total));
        assert!(cache
            .fetch(&ctx, "", 0, &row, Direct(1600), false, None)
            .1
            .is_some());
        let remaining = total - costs[1];
        cache.trim_to(remaining, 6, 180);
        assert_eq!(cache.usage(), (2, remaining));
        assert_eq!(cache.order, [key(2), key(0)]);
        assert!(!cache.ready.contains_key(&key(1)));
        cache.trim_to(remaining, 1, 180);
        assert_eq!(cache.usage(), (1, costs[0]));
        cache.clear_previews();
        assert_eq!(cache.usage(), (0, 0));
        assert!(cache.order.is_empty());
    }

    #[test]
    fn loading_original_and_edit_views_use_the_largest_matching_success() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let row = json!({"settings":{"exposure":1}});
        let edited = row["settings"].to_string();
        let mut add = |i, edge, settings: &str| {
            let key = (i, Direct(edge), settings.to_string(), None);
            let data = egui::ColorImage::new([1, 1], Color32::WHITE);
            let tex = ctx.load_texture("fixture", data, egui::TextureOptions::LINEAR);
            let id = tex.id();
            let hist = scopes::Histogram::measure(&[255; 3], None);
            cache.order.push_back(key.clone());
            cache
                .ready
                .insert(key, Ok((tex, Some(std::sync::Arc::new(hist)))));
            id
        };
        let original = add(0, 300, "{}");
        let adjusted = add(0, 800, &edited);
        add(0, 112, &edited);
        add(1, 1600, &edited);
        let broken = (0, Direct(1024), edited.clone(), None);
        cache.order.push_back(broken.clone());
        cache.ready.insert(broken, Err("thumbnail failed".into()));

        // Hold a render open so neither request can complete during the test.
        let (_tx, rx) = mpsc::channel();
        cache.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: (0, Direct(1600), edited, None),
            ticket: None,
            rx,
        });
        for (before, id) in [(true, original), (false, adjusted), (true, original)] {
            let (key, ready) = cache.fetch(&ctx, "", 0, &row, Direct(1600), before, None);
            assert!(ready.is_none());
            for view in [
                Placement::Grid(300),
                Placement::Comparison,
                Placement::Variation,
                Placement::Loupe {
                    clipping: false,
                    developing: false,
                },
            ] {
                assert_eq!(cache.placeholder(&key, view).unwrap().id(), id);
            }
        }
        assert_eq!(cache.live.len(), 1);
    }

    #[test]
    fn previous_adjustments_stay_out_of_comparisons_originals_and_overlays() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let key = (0, Direct(1600), json!({"exposure":1}).to_string(), None);
        let data = egui::ColorImage::new([1, 1], Color32::WHITE);
        let tex = ctx.load_texture("fixture", data, egui::TextureOptions::LINEAR);
        let hist = scopes::Histogram::measure(&[255; 3], None);
        cache.order.push_back(key.clone());
        cache
            .ready
            .insert(key, Ok((tex, Some(std::sync::Arc::new(hist)))));
        let new = (0, Direct(1600), json!({"exposure":2}).to_string(), None);
        let edit = Placement::Loupe {
            clipping: false,
            developing: true,
        };
        assert!(cache.placeholder(&new, edit).is_some());
        for view in [
            Placement::ActiveStrip,
            Placement::Grid(300),
            Placement::Comparison,
            Placement::Variation,
            Placement::Loupe {
                clipping: false,
                developing: false,
            },
        ] {
            assert!(cache.placeholder(&new, view).is_none());
        }
        assert!(cache
            .placeholder(&(0, Direct(1600), "{}".to_owned(), None), edit)
            .is_none());
        let mut room = Room {
            module: Module::Develop,
            photos: vec![json!({"settings":{"gradients":[{}]}})],
            visible: vec![0],
            ..Default::default()
        };
        room.display_mask(0);
        let overlay = room.local.inspection(&room.photos[0]["settings"]).unwrap();
        assert!(cache
            .placeholder(&(0, Direct(1600), new.2, Some(overlay)), edit)
            .is_none());
    }

    #[test]
    fn develop_scopes_reject_thumbnails_stale_versions_and_pending_measurements() {
        use std::sync::Arc;
        let ctx = Context::default();
        let mut cache = Cache::default();
        cache.board.active = true;
        let row = json!({"settings":{"exposure":0.75}});
        let texture = ctx.load_texture(
            "chart",
            egui::ColorImage::new([1, 1], Color32::WHITE),
            Default::default(),
        );
        let measurements = Arc::new(scopes::Histogram::measure(&[22, 80, 91], Some(1)));
        let current = row["settings"].to_string();
        for (i, size, edit) in [
            (0, Direct(300), current.clone()),
            (1, Direct(1600), current.clone()),
            (0, Direct(1600), "{}".to_owned()),
            (0, Size::Draft(800), current.clone()),
        ] {
            let k = (i, size, edit, None);
            cache.order.push_back(k.clone());
            cache
                .ready
                .insert(k, Ok((texture.clone(), Some(measurements.clone()))));
        }
        assert!(cache.scope_reading(0, &row, false).is_none());
        assert!(Arc::ptr_eq(
            &measurements,
            &cache.scope_reading(0, &row, true).unwrap()
        ));
        let k = (0, Direct(1600), current, None);
        cache.order.push_back(k.clone());
        cache.ready.insert(k.clone(), Ok((texture.clone(), None)));
        assert!(cache.scope_reading(0, &row, false).is_none());
        cache
            .ready
            .insert(k, Ok((texture, Some(measurements.clone()))));
        assert!(Arc::ptr_eq(
            &measurements,
            &cache.scope_reading(0, &row, false).unwrap()
        ));
        assert!(cache.live.is_empty());
    }

    #[test]
    fn a_fit_texture_can_be_displayed_before_its_own_measurements_arrive() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let row = json!({"settings":{"exposure":0.8}});
        let key = (0, Direct(1600), row["settings"].to_string(), None);
        let (tx, rx) = mpsc::channel();
        let texture = ctx.load_texture(
            "early",
            egui::ColorImage::new([1, 1], Color32::WHITE),
            Default::default(),
        );
        let histogram = std::sync::Arc::new(scopes::Histogram::measure(&[255; 3], Some(1)));
        cache.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: key.clone(),
            ticket: Some(cache.worker.ticket()),
            rx,
        });
        tx.send(Ok((texture.clone(), None))).unwrap();
        let (_, tile) = cache.fetch(&ctx, "", 0, &row, Direct(1600), false, None);
        let (early, reading) = tile.unwrap().as_ref().unwrap();
        assert_eq!(early.id(), texture.id());
        assert!(reading.is_none());
        assert_eq!(cache.usage(), (1, texture.byte_size()));
        assert_eq!(cache.live[0].measuring, Some(texture.id()));
        // Navigation after publication must not leave a permanently unmeasured
        // cache hit, or attach the late reading to the next version.
        cache.cancel_loupe();
        tx.send(Ok((texture.clone(), Some(histogram.clone()))))
            .unwrap();
        let (_, tile) = cache.fetch(&ctx, "", 0, &row, Direct(1600), false, None);
        let (_, reading) = tile.unwrap().as_ref().unwrap();
        assert!(std::sync::Arc::ptr_eq(
            reading.as_ref().unwrap(),
            &histogram
        ));
        assert_eq!(cache.usage(), (1, texture.byte_size() + histogram.bytes()));
        assert_eq!(cache.order, [key]);
        assert!(cache.live.is_empty());
        cache.trim_to(texture.byte_size(), 2, 20);
        assert_eq!(cache.usage(), (0, 0));
    }

    #[test]
    fn overlapping_scopes_are_bounded_and_can_finish_in_reverse_order() {
        use std::sync::Arc;
        let ctx = Context::default();
        let mut cache = Cache::default();
        let mut replies = Vec::new();
        let mut retained = 0;
        let released = json!({"settings":{"exposure":2}});
        for (size, ev) in [
            (Size::Draft(800), 1),
            (Size::Draft(800), 2),
            (Direct(1600), 2),
        ] {
            assert!(cache.can_start(0, size, "a.tif"));
            let row = json!({"settings":{"exposure":ev}});
            // This test profile starts with Histogram selected.
            let measured = if size.draft() {
                Size::HistogramDraft(800)
            } else {
                size
            };
            let key = (0, measured, row["settings"].to_string(), None);
            let (tx, rx) = mpsc::channel();
            cache.live.push(Render {
                thumbnail_path: None,
                measuring: None,
                superseded: false,
                key: key.clone(),
                ticket: Some(cache.worker.ticket()),
                rx,
            });
            let grey = [0, 127, 255][replies.len()];
            let texture = ctx.load_texture(
                "fixture",
                egui::ColorImage::new([1, 1], Color32::from_gray(grey)),
                Default::default(),
            );
            let scope = Arc::new(scopes::Histogram::measure(
                &[grey; 3],
                measured.spatial().then_some(1),
            ));
            retained += texture.byte_size();
            tx.send(Ok((texture.clone(), None))).unwrap();
            let (requested, tile) = cache.fetch(&ctx, "", 0, &row, size, false, None);
            assert_eq!(requested, key);
            let (shown, reading) = tile.unwrap().as_ref().unwrap();
            assert_eq!(shown.id(), texture.id());
            assert!(reading.is_none());
            replies.push((tx, texture, key, scope));
        }
        // Three unfinished readings still consume all three render slots.
        assert!(!cache.can_start(0, Direct(1600), "a.tif"));
        assert_eq!(cache.usage(), (3, retained));
        let settled = replies[2].3.clone();
        for (tx, texture, key, scope) in replies.into_iter().rev() {
            tx.send(Ok((texture, Some(scope.clone())))).unwrap();
            let (_, tile) = cache.fetch(&ctx, "", 0, &released, Direct(1600), false, None);
            let (_, Some(shown)) = tile.unwrap().as_ref().unwrap() else {
                panic!()
            };
            assert!(Arc::ptr_eq(shown, &settled));
            let (_, Some(measured)) = cache.ready[&key].as_ref().unwrap() else {
                panic!()
            };
            assert!(Arc::ptr_eq(measured, &scope));
            retained += scope.bytes();
            assert_eq!(cache.usage(), (3, retained));
            assert!(cache.can_start(0, Direct(1600), "a.tif"));
        }
        assert!(cache.live.is_empty());
    }

    #[test]
    fn delayed_measurement_cannot_revive_or_overwrite_an_evicted_frame() {
        let ctx = Context::default();
        let row = json!({"settings":{"exposure":1}});
        let key = (0, Direct(1600), row["settings"].to_string(), None);
        let make = |colour| {
            ctx.load_texture(
                "fixture",
                egui::ColorImage::new([1, 1], colour),
                Default::default(),
            )
        };
        let old = make(Color32::BLACK);
        let fresh = make(Color32::WHITE);
        let mut cache = Cache::default();
        let (tx, rx) = mpsc::channel();
        cache.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: key.clone(),
            ticket: None,
            rx,
        });
        tx.send(Ok((old.clone(), None))).unwrap();
        cache.fetch(&ctx, "", 0, &row, Direct(1600), false, None);
        cache.trim_to(0, 0, 0);
        assert_eq!(cache.usage(), (0, 0));
        cache.order.push_back(key.clone());
        cache.retained = fresh.byte_size();
        cache.ready.insert(key.clone(), Ok((fresh.clone(), None)));
        tx.send(Ok((
            old,
            Some(std::sync::Arc::new(scopes::Histogram::measure(
                &[0; 3],
                Some(1),
            ))),
        )))
        .unwrap();
        let (_, tile) = cache.fetch(&ctx, "", 0, &row, Direct(1600), false, None);
        let (shown, reading) = tile.unwrap().as_ref().unwrap();
        assert_eq!(shown.id(), fresh.id());
        assert!(reading.is_none());
        assert!(cache.live.is_empty());
        assert_eq!(cache.order, [key]);
        assert_eq!(cache.usage(), (1, fresh.byte_size()));
    }

    #[test]
    fn cached_adjustment_cannot_be_replaced_by_an_older_slider_reply() {
        let ctx = Context::default();
        let key = |ev| (0, Direct(1600), json!({"exposure":ev}).to_string(), None);
        let frame = |colour: Color32| {
            let data = egui::ColorImage::new([1, 1], colour);
            let texture = ctx.load_texture("drag", data, egui::TextureOptions::LINEAR);
            let histogram = scopes::Histogram::measure(&colour.to_array()[..3], Some(1));
            (texture, Some(std::sync::Arc::new(histogram)))
        };
        for worker in [false, true] {
            let mut cache = Cache::default();
            let (tx, rx) = mpsc::channel();
            cache.live.push(Render {
                thumbnail_path: None,
                measuring: None,
                superseded: false,
                key: key(1),
                ticket: worker.then(|| cache.worker.ticket()),
                rx,
            });
            let bright = frame(Color32::WHITE);
            cache.order.push_back(key(2));
            cache.ready.insert(key(2), Ok(bright.clone()));
            let row = json!({"settings":{"exposure":2}});
            assert!(cache
                .fetch(&ctx, "", 0, &row, Direct(1600), false, None)
                .1
                .is_some());
            assert_eq!(cache.live.len(), 1);
            tx.send(Ok(frame(Color32::BLACK))).unwrap();
            // Drain the old reply while painting another cached size, as
            // happens when the filmstrip repaints before the next loupe.
            let thumb = (0, Direct(112), key(2).2, None);
            cache.order.push_back(thumb.clone());
            cache.ready.insert(thumb, Ok(frame(Color32::GRAY)));
            cache.fetch(&ctx, "", 0, &row, Direct(112), false, None);
            assert!(cache.live.is_empty());
            let view = Placement::Loupe {
                clipping: false,
                developing: true,
            };
            assert_eq!(
                cache.placeholder(&key(3), view).unwrap().id(),
                bright.0.id()
            );
            assert!(!cache.ready.contains_key(&key(1)));
            assert!(std::sync::Arc::ptr_eq(
                cache.ready[&key(2)].as_ref().unwrap().1.as_ref().unwrap(),
                bright.1.as_ref().unwrap()
            ));
        }
    }

    #[test]
    fn late_worker_reply_cannot_restore_a_cancelled_texture_or_histogram() {
        let ctx = Context::default();
        let mut room = Room::default();
        let edited = json!({"exposure":0.3});
        let row = json!({"settings":edited});
        let key = |i| (i, Direct(1600), edited.to_string(), None);
        let frame = |colour: Color32| {
            let data = egui::ColorImage::new([1, 1], colour);
            let texture = ctx.load_texture("version", data, egui::TextureOptions::LINEAR);
            let histogram = scopes::Histogram::measure(&colour.to_array()[..3], Some(1));
            (texture, Some(std::sync::Arc::new(histogram)))
        };
        let (old_tx, rx) = mpsc::channel();
        room.pictures.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: key(0),
            ticket: Some(room.pictures.worker.ticket()),
            rx,
        });
        room.select(1);
        let (new_tx, rx) = mpsc::channel();
        room.pictures.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: key(1),
            ticket: Some(room.pictures.worker.ticket()),
            rx,
        });
        let (tex, hist) = frame(Color32::WHITE);
        new_tx.send(Ok((tex.clone(), hist.clone()))).unwrap();
        old_tx.send(Ok(frame(Color32::BLACK))).unwrap();
        let cache = &mut room.pictures;
        let (_, tile) = cache.fetch(&ctx, "", 1, &row, Direct(1600), false, None);
        let (displayed, measured) = tile.unwrap().as_ref().unwrap();
        assert_eq!(displayed.id(), tex.id());
        assert!(std::sync::Arc::ptr_eq(
            hist.as_ref().unwrap(),
            measured.as_ref().unwrap()
        ));
        assert!(!cache.ready.contains_key(&key(0)));
        assert!(cache.live.is_empty());
        assert_eq!(cache.usage().0, 1);
    }

    #[test]
    fn slider_changes_wait_for_the_current_loupe_render() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let (_tx, rx) = mpsc::channel();
        cache.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: (2, Placement::ActiveStrip.size(), "{}".into(), None),
            ticket: None,
            rx,
        });
        let row = json!({"settings":{"linear":{"warmth":42}}});
        assert!(cache
            .fetch(
                &ctx,
                "",
                2,
                &row,
                Placement::Loupe {
                    clipping: false,
                    developing: true
                }
                .size(),
                false,
                None
            )
            .1
            .is_none());
        assert_eq!(cache.live.len(), 1);
        assert_eq!(cache.live[0].key.2, "{}");
    }
}
