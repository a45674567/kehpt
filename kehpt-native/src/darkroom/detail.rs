//! Pixel-accurate loupe. A worker owns an anonymous RGB file for each
//! visible version. Only the visible tiles cross into the texture cache.
use super::*;
use egui::{pos2, vec2, Pos2, Rect, Sense, TextureHandle, Vec2};
use std::{
    fs::File,
    io::{self, Read, SeekFrom},
    sync::mpsc::{Sender, TryRecvError},
};

const TILE: u32 = 512;
type Origin = (u32, u32);
type Size = [u32; 2];

fn dimensions(file: &mut File) -> io::Result<Size> {
    file.rewind()?;
    let mut bytes = [0u8; 12];
    file.read_exact(&mut bytes)?;
    let w = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let h = u32::from_le_bytes(bytes[8..].try_into().unwrap());
    let area = u64::from(w) * u64::from(h);
    if &bytes[..4] != b"KHP1"
        || !(1..=250_000_000).contains(&area)
        || file.metadata()?.len() != 12 + area * 3
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Incomplete detail image",
        ));
    }
    Ok([w, h])
}

fn tile(
    file: &mut File,
    [w, h]: Size,
    (x, y): Origin,
    clipping: bool,
) -> io::Result<egui::ColorImage> {
    let cols = (w - x).min(TILE);
    let rows = (h - y).min(TILE);
    let mut bytes = vec![0; (cols * rows * 3) as usize];
    for (i, line) in bytes.chunks_exact_mut(cols as usize * 3).enumerate() {
        let offset = (u64::from(y) + i as u64) * u64::from(w) + u64::from(x);
        file.seek(SeekFrom::Start(12 + offset * 3))?;
        file.read_exact(line)?;
    }
    if clipping {
        scopes::mark(&mut bytes);
    }
    Ok(egui::ColorImage::from_rgb(
        [cols as usize, rows as usize],
        &bytes,
    ))
}

type Readings = Vec<(Origin, [u8; 3])>;

enum Request {
    Tiles(bool, Vec<Origin>),
    Samples(Vec<Origin>),
}

// Read the unmarked frame even when clipping warnings cover the pixel.
// All file seeks stay on the same worker as tile requests.
fn samples(file: &mut File, [w, h]: Size, points: Vec<Origin>) -> io::Result<Readings> {
    points
        .into_iter()
        .map(|(x, y)| {
            if x >= w || y >= h {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Point outside the photograph",
                ));
            }
            let index = u64::from(y) * u64::from(w) + u64::from(x);
            file.seek(SeekFrom::Start(12 + 3 * index))?;
            let mut rgb = [0; 3];
            file.read_exact(&mut rgb)?;
            Ok(((x, y), rgb))
        })
        .collect()
}

enum Event {
    Ready(Size),
    Samples(Readings),
    Tiles(bool, Vec<(Origin, TextureHandle)>),
    Error(String),
}
type Key = (usize, String, Option<usize>);

type Tiles = BTreeMap<Origin, TextureHandle>;
fn paint(ui: &Ui, frame: Rect, ppp: f32, (x, y): Origin, texture: &TextureHandle) {
    let rect = Rect::from_min_size(
        frame.min + vec2(x as f32, y as f32) / ppp,
        texture.size_vec2() / ppp,
    );
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
}
struct Pane {
    key: Key,
    send: Sender<Request>,
    sampling: bool,
    readings: Readings,
    events: Receiver<Event>,
    size: Option<Size>,
    error: Option<String>,
    tiles: Tiles,
    reading: bool,
    clipping: bool,
}

fn worker(
    ctx: &Context,
    args: Vec<String>,
    row: Value,
    requests: Receiver<Request>,
    send: &Sender<Event>,
) -> io::Result<()> {
    let mut input = tempfile::tempfile()?;
    serde_json::to_writer(&mut input, &row)?;
    input.rewind()?;
    let frame = tempfile::tempfile()?;
    let mut errors = tempfile::tempfile()?;
    let mut child = engine()?
        .args(args)
        .stdin(input)
        .stdout(frame.try_clone()?)
        .stderr(errors.try_clone()?)
        .spawn()?;
    // Changing photos or leaving 1:1 drops the request sender. Stop the
    // read-only render promptly, even while LibRaw is still decoding.
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                errors.rewind()?;
                let mut message = String::new();
                errors.take(4096).read_to_string(&mut message)?;
                return Err(io::Error::other(if message.trim().is_empty() {
                    "Could not render this photo"
                } else {
                    message.trim().trim_start_matches("Error: ")
                }));
            }
            break;
        }
        if matches!(
            requests.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
    }
    serve(ctx, frame, requests, send)
}

fn serve(
    ctx: &Context,
    mut frame: File,
    requests: Receiver<Request>,
    send: &Sender<Event>,
) -> io::Result<()> {
    let size = dimensions(&mut frame)?;
    if send.send(Event::Ready(size)).is_err() {
        return Ok(());
    }
    ctx.request_repaint();
    while let Ok(request) = requests.recv() {
        let (clipping, batch) = match request {
            Request::Tiles(marked, batch) => (marked, batch),
            Request::Samples(points) => {
                if send
                    .send(Event::Samples(samples(&mut frame, size, points)?))
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
                continue;
            }
        };
        let mut tiles = Vec::new();
        for origin in batch {
            let image = tile(&mut frame, size, origin, clipping)?;
            tiles.push((
                origin,
                ctx.load_texture("Photo detail", image, egui::TextureOptions::NEAREST),
            ));
        }
        if send.send(Event::Tiles(clipping, tiles)).is_err() {
            break;
        }
        ctx.request_repaint();
    }
    Ok(())
}

impl Pane {
    fn new(ctx: &Context, key: Key, root: &str, row: Value) -> Self {
        let (send, requests) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let mut args = vec!["project".into(), "detail".into(), root.to_owned()];
        if let Some(n) = key.2 {
            args.extend(["--overlay".into(), n.to_string()]);
        }
        let wake = ctx.clone();
        std::thread::spawn(move || {
            if let Err(e) = worker(&wake, args, row, requests, &tx) {
                let _ = tx.send(Event::Error(e.to_string()));
                wake.request_repaint();
            }
        });
        Self {
            key,
            send,
            sampling: false,
            readings: vec![],
            events,
            size: None,
            error: None,
            tiles: BTreeMap::new(),
            reading: false,
            clipping: false,
        }
    }
    fn poll(&mut self, clipping: bool) {
        // Toggling warnings only rereads visible tiles. The unmarked render
        // stays in the anonymous file, including when a request is in flight.
        if clipping != self.clipping {
            self.tiles.clear();
            self.clipping = clipping;
        }
        loop {
            match self.events.try_recv() {
                Ok(Event::Ready(size)) => self.size = Some(size),
                Ok(Event::Samples(values)) => {
                    self.readings = values;
                    self.sampling = false;
                }
                Ok(Event::Tiles(marked, batch)) => {
                    if marked == clipping {
                        self.tiles.extend(batch);
                    }
                    self.reading = false;
                }
                Ok(Event::Error(message)) => self.error = Some(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.error
                        .get_or_insert_with(|| "Detail preview stopped".into());
                    break;
                }
            }
        }
    }
    fn draw(&mut self, ui: &Ui, frame: Rect, view: Rect, ppp: f32) -> bool {
        let visible = frame.intersect(view);
        let start = (visible.min - frame.min) * ppp;
        let end = (visible.max - frame.min) * ppp;
        let range = |left: f32, right: f32| {
            (left.floor() as u32 / TILE)..(right.ceil() as u32).div_ceil(TILE)
        };
        let mut missing = vec![];
        let [w, h] = self.size.unwrap();
        let xs = range(start.x, end.x.min(w as f32));
        let ys = range(start.y, end.y.min(h as f32));
        self.tiles
            .retain(|&(x, y), _| xs.contains(&(x / TILE)) && ys.contains(&(y / TILE)));
        for y in ys {
            for x in xs.clone() {
                let origin = (x * TILE, y * TILE);
                if let Some(texture) = self.tiles.get(&origin) {
                    paint(ui, frame, ppp, origin, texture);
                } else if missing.len() < 8 {
                    missing.push(origin);
                }
            }
        }
        if missing.is_empty() {
            return true;
        }
        if !self.reading {
            self.reading = self
                .send
                .send(Request::Tiles(self.clipping, missing))
                .is_ok();
        }
        false
    }
}

#[derive(Default)]
pub(super) struct Detail {
    pub(super) enabled: bool,
    centre: Option<Vec2>,
    panes: [Option<Pane>; 2],
    // Keep only the visible textures while the same photo is adjusted.
    // The superseded worker and its full frame can be released immediately.
    previous: Option<(usize, Size, Tiles, bool)>,
    window: Option<Rect>,
}

fn layout(view: Rect, size: Size, ppp: f32, focus: Vec2) -> Rect {
    // Round the origin in physical pixels so each texel maps to one
    // device pixel even under fractional system scaling.
    let extent = vec2(size[0] as f32, size[1] as f32) / ppp;
    let margin = ((extent - view.size()) * 0.5).max(Vec2::ZERO);
    let offset = ((Vec2::splat(0.5) - focus) * extent).clamp(-margin, margin);
    let min = view.center() + offset - extent * 0.5;
    Rect::from_min_size(
        pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp),
        extent,
    )
}

impl Detail {
    pub(super) fn toggle(&mut self, centre: Option<Vec2>) {
        let active = self.panes[0].take();
        *self = Self {
            panes: [active, None],
            enabled: !self.enabled,
            centre,
            ..Default::default()
        };
    }
    pub(super) fn sync(&mut self, view: View, empty: bool, measuring: bool) {
        if empty || !matches!(view, View::Loupe | View::Compare) {
            *self = Self::default();
        } else if !self.enabled {
            // In Fit an active set of pins can still use the RGB file.
            let frame = if measuring {
                self.panes[0].take()
            } else {
                None
            };
            *self = Self::default();
            self.panes[0] = frame;
        }
    }
    pub(super) fn single(&mut self) {
        self.panes[1] = None;
    }

    pub(super) fn navigator(&mut self, ui: &mut Ui, rect: Rect) {
        let rsp = ui
            .interact(rect, ui.id().with("navigator"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Crosshair);
        if rsp.dragged() || rsp.clicked() {
            if let Some(p) = rsp.interact_pointer_pos() {
                self.centre =
                    Some(((p - rect.min) / rect.size()).clamp(Vec2::ZERO, Vec2::splat(1.)));
            }
        }
        if let Some(window) = self.window {
            let point = |p: Pos2| rect.min + rect.size() * p.to_vec2();
            let visible = Rect::from_min_max(point(window.min), point(window.max)).intersect(rect);
            for (width, colour) in [(3., Color32::BLACK), (1.5, Color32::WHITE)] {
                ui.painter()
                    .rect_stroke(visible, 0., (width, colour), egui::StrokeKind::Middle);
            }
        }
    }
}

impl Room {
    // In 1:1 the normal detail view owns the frame. In Fit, start a full
    // render only while the inspector actually needs readings. Superseded
    // requests are dropped with their pane and cannot reach the new edit.
    pub(super) fn sample_pins(&mut self, ctx: &Context) -> Result<(), String> {
        let row = &self.photos[self.active];
        let settings = &row["settings"];
        let key = (self.active, settings.to_string(), None);
        let slot = &mut self.detail.panes[0];
        if slot.as_ref().is_none_or(|p| p.key != key) {
            if self.detail.enabled {
                return Ok(());
            }
            *slot = None;
            if self
                .last_change
                .is_some_and(|t| t.elapsed() < Duration::from_millis(450))
            {
                ctx.request_repaint_after(Duration::from_millis(60));
                return Ok(());
            }
            let data = json!({"path":row["path"],"stamp":row["stamp"],"source":row["source"],"settings":settings});
            *slot = Some(Pane::new(ctx, key, &self.root, data));
        }
        let p = slot.as_mut().unwrap();
        p.poll(self.clipping);
        if !self.detail.enabled {
            p.tiles.clear();
        }
        if let Some(e) = &p.error {
            return Err(e.clone());
        }
        if let Some(size) = p.size {
            let missing = self.pins.measure(settings, size, &p.readings);
            if !missing.is_empty() && !p.sampling {
                p.send
                    .send(Request::Samples(missing))
                    .map_err(|_| "Detail preview stopped")?;
                p.sampling = true;
            }
        }
        Ok(())
    }
    pub(super) fn detail_view(
        &mut self,
        ui: &mut Ui,
        pane: usize,
        i: usize,
        view: Rect,
        rsp: &egui::Response,
        editing: bool,
    ) {
        let row = &self.photos[i];
        let before = self.before && i == self.active;
        let settings = if before {
            json!({})
        } else {
            row["settings"].clone()
        };
        let overlay = if editing {
            self.local.overlay(&settings)
        } else {
            None
        };
        let clipping = self.clipping && self.clipping_available();
        let pinning = self.pinning();
        let key = (i, settings.to_string(), overlay);
        let ppp = ui.ctx().pixels_per_point();
        let centre = self.detail.centre.unwrap_or(Vec2::splat(0.5));
        let waiting = |previous: &Option<(usize, Size, Tiles, bool)>, label: &str| {
            if let Some((_, size, tiles, _)) = previous
                .as_ref()
                .filter(|(id, _, _, marked)| pane == 0 && *id == i && *marked == clipping)
            {
                let frame = layout(view, *size, ppp, centre);
                for (origin, texture) in tiles {
                    paint(ui, frame, ppp, *origin, texture);
                }
                let corner = view.min + vec2(10., 10.);
                ui.painter().rect_filled(
                    Rect::from_min_size(corner, vec2(150., 29.)),
                    6.,
                    Color32::from_black_alpha(210),
                );
                egui::Spinner::new().paint_at(
                    ui,
                    Rect::from_min_size(corner + vec2(7., 6.), vec2(17., 17.)),
                );
                ui.painter().text(
                    corner + vec2(32., 14.),
                    egui::Align2::LEFT_CENTER,
                    "Updating detail…",
                    egui::FontId::proportional(13.),
                    Color32::WHITE,
                );
                return;
            }
            let rect = Rect::from_center_size(view.center(), vec2(23., 23.));
            egui::Spinner::new().paint_at(ui, rect);
            ui.painter().text(
                view.center() + vec2(0., 25.),
                egui::Align2::CENTER_TOP,
                label,
                egui::FontId::proportional(13.),
                Color32::LIGHT_GRAY,
            );
        };
        let slot = &mut self.detail.panes[pane];
        if slot.as_ref().is_none_or(|p| p.key != key) {
            let old = slot.take();
            if pane == 0 {
                if before
                    || overlay.is_some()
                    || self
                        .detail
                        .previous
                        .as_ref()
                        .is_some_and(|(id, _, _, _)| *id != i)
                {
                    self.detail.previous = None;
                } else if let Some(old) =
                    old.filter(|p| p.key.0 == i && p.key.2.is_none() && !p.tiles.is_empty())
                {
                    self.detail.previous = old.size.map(|size| (i, size, old.tiles, old.clipping));
                }
                if self.detail.previous.is_none() {
                    self.detail.window = None;
                }
            }
            if self
                .last_change
                .is_some_and(|t| t.elapsed() < Duration::from_millis(240))
            {
                ui.ctx().request_repaint_after(Duration::from_millis(50));
                waiting(&self.detail.previous, "Updating detail…");
                return;
            }
            let data = json!({"path":row["path"],"stamp":row["stamp"],"source":row["source"],"settings":settings});
            *slot = Some(Pane::new(ui.ctx(), key, &self.root, data));
        }
        let p = slot.as_mut().unwrap();
        p.poll(clipping);
        if let Some(err) = &p.error {
            ui.scope_builder(egui::UiBuilder::new().max_rect(view.shrink(16.)), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(view.height() * 0.25);
                    ui.strong("Detail unavailable");
                    ui.label(err);
                    if ui.button("Return to Fit").clicked() {
                        self.detail.enabled = false;
                    }
                });
            });
            return;
        }
        let Some(size) = p.size else {
            waiting(&self.detail.previous, "Rendering at 1:1…");
            return;
        };
        if pane == 0 {
            self.detail.previous = None;
        }
        let mut frame = layout(view, size, ppp, centre);
        if !editing {
            if rsp.dragged() {
                let movement = rsp.drag_delta();
                let focus = (view.center() - frame.min - movement) / frame.size();
                frame = layout(view, size, ppp, focus);
                self.detail.centre = Some((view.center() - frame.min) / frame.size());
                ui.ctx().request_repaint();
            }
            if rsp.hovered() || rsp.dragged() {
                ui.ctx().set_cursor_icon(if rsp.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            }
            if rsp.double_clicked() && !pinning {
                self.detail.enabled = false;
                self.zoom = 1.;
            }
        }
        if pane == 0 {
            let normal = |point: Pos2| ((point - frame.min) / frame.size()).to_pos2();
            let next = Rect::from_min_max(normal(view.min), normal(view.max));
            if self.detail.window != Some(next) {
                self.detail.window = Some(next);
                ui.ctx().request_repaint();
            }
        }
        let complete = p.draw(ui, frame, view, ppp);
        if !complete {
            egui::Spinner::new().paint_at(
                ui,
                Rect::from_min_size(view.min + vec2(8., 8.), vec2(18., 18.)),
            );
        } else if editing {
            self.on_photo(ui, frame, rsp);
        } else if pinning {
            self.pins
                .on_photo(ui, frame, rsp, &self.photos[i]["settings"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_loupe_clamps_panning_and_aligns_physical_pixels() {
        let view = Rect::from_min_size(pos2(41., 33.), vec2(389., 271.));
        for ppp in [1., 1.25, 1.5, 2.] {
            let frame = layout(view, [4103, 3007], ppp, Vec2::splat(0.5));
            assert!((frame.width() * ppp - 4103.).abs() < 0.001);
            assert!((frame.min.x * ppp).fract().abs() < 0.001);
            for focus in [Vec2::ZERO, Vec2::splat(1.)] {
                let frame = layout(view, [4103, 3007], ppp, focus);
                assert!(frame.expand(0.51 / ppp).contains_rect(view));
            }
            let small = layout(view, [32, 26], ppp, Vec2::ZERO);
            assert!(small.center().distance(view.center()) < 1. / ppp);
        }
    }
    #[test]
    fn worker_reads_unmarked_rgb_in_request_order_while_clipping_is_visible() {
        let mut f = tempfile::tempfile().unwrap();
        f.write_all(b"KHP1").unwrap();
        f.write_all(&3u32.to_le_bytes()).unwrap();
        f.write_all(&2u32.to_le_bytes()).unwrap();
        let bytes = [
            0, 60, 77, 4, 5, 6, 8, 9, 10, 33, 44, 55, 7, 51, 109, 250, 99, 255,
        ];
        f.write_all(&bytes).unwrap();
        assert!(samples(&mut f, [3, 2], vec![(3, 0)]).is_err());
        let (tx, requests) = mpsc::channel();
        let (send, events) = mpsc::channel();
        tx.send(Request::Tiles(true, vec![(0, 0)])).unwrap();
        tx.send(Request::Samples(vec![(2, 1), (0, 0), (1, 1)]))
            .unwrap();
        tx.send(Request::Samples(vec![(1, 0)])).unwrap();
        drop(tx);
        serve(&Context::default(), f, requests, &send).unwrap();
        assert!(matches!(events.recv().unwrap(), Event::Ready([3, 2])));
        assert!(matches!(events.recv().unwrap(), Event::Tiles(true, _)));
        let Event::Samples(readings) = events.recv().unwrap() else {
            panic!()
        };
        assert_eq!(
            readings,
            [
                ((2, 1), [250, 99, 255]),
                ((0, 0), [0, 60, 77]),
                ((1, 1), [7, 51, 109])
            ]
        );
        let Event::Samples(readings) = events.recv().unwrap() else {
            panic!()
        };
        assert_eq!(readings, [((1, 0), [4, 5, 6])]);
    }

    #[test]
    fn read_only_the_partial_tile_at_an_odd_edge() {
        let mut f = tempfile::tempfile().unwrap();
        f.write_all(b"KHP1").unwrap();
        for v in [515_u32, 513] {
            f.write_all(&v.to_le_bytes()).unwrap();
        }
        assert!(dimensions(&mut f).is_err());
        let mut bytes = vec![0u8; 515 * 513 * 3];
        let end = bytes.len();
        bytes[end - 3..].copy_from_slice(&[11, 95, 151]);
        f.write_all(&bytes).unwrap();
        let size = dimensions(&mut f).unwrap();
        let corner = tile(&mut f, size, (512, 512), false).unwrap();
        assert_eq!(corner.size, [3, 1]);
        assert_eq!(corner[(2, 0)], Color32::from_rgb(11, 95, 151));
        let marked = tile(&mut f, size, (512, 512), true).unwrap();
        assert_eq!(marked[(0, 0)], Color32::from_rgb(29, 111, 255));
        assert_eq!(marked[(2, 0)], corner[(2, 0)]);
        assert_eq!(
            tile(&mut f, size, (512, 512), false).unwrap()[(0, 0)],
            Color32::BLACK
        );
        f.write_all(&[0]).unwrap();
        assert!(dimensions(&mut f).is_err());
    }
}
