//! Session-only reference points in uncropped, camera-oriented coordinates.
//! The UI never samples an interpolated screen texture or warning colour.
use super::*;
use egui::{pos2, vec2, Pos2, Rect, Response, Sense, Stroke};

const LIMIT: usize = 4;
type Rgb = [u8; 3];
type Pixel = (u32, u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reading {
    Pending,
    Outside,
    Ready(Rgb),
}

struct Pin {
    source: [f64; 2],
    first: Option<Rgb>,
    current: Reading,
}

#[derive(Default)]
pub(super) struct Pins {
    pub(super) enabled: bool,
    points: Vec<Pin>,
    centre_requested: bool,
}

struct Geometry {
    full: Rect,
    visible: Rect,
    map: kehpt_render::framing::Mapping,
}
impl Geometry {
    fn new(visible: Rect, settings: &Value) -> Self {
        let full = crop::original_rect(visible, settings);
        let map = crop::mapping(settings, f64::from(full.width()) / f64::from(full.height()));
        Self { full, visible, map }
    }
    fn source(&self, pos: Pos2) -> [f64; 2] {
        let p = (pos - self.full.min) / self.full.size();
        self.map
            .source([p.x.into(), p.y.into()])
            .map(|v| v.clamp(0., 1.))
    }
    fn position(&self, source: [f64; 2]) -> Option<Pos2> {
        let [x, y] = self.map.display(source);
        let p = self.full.min + self.full.size() * vec2(x as f32, y as f32);
        self.visible.contains(p).then_some(p)
    }
}

impl Pins {
    pub(super) fn has_points(&self) -> bool {
        !self.points.is_empty()
    }
    fn add(&mut self, source: [f64; 2]) {
        if self.points.len() < LIMIT && !self.points.iter().any(|p| p.source == source) {
            self.points.push(Pin {
                source,
                first: None,
                current: Reading::Pending,
            });
        }
    }
    fn refresh(&mut self) {
        for p in &mut self.points {
            p.current = Reading::Pending;
        }
    }
    pub(super) fn measure(
        &mut self,
        settings: &Value,
        [w, h]: [u32; 2],
        readings: &[(Pixel, Rgb)],
    ) -> Vec<Pixel> {
        let geometry = Geometry::new(
            Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32)),
            settings,
        );
        let mut wanted = Vec::with_capacity(self.points.len());
        let mut pending = false;
        for pin in &mut self.points {
            let Some(pos) = geometry.position(pin.source) else {
                pin.current = Reading::Outside;
                continue;
            };
            let pixel = ((pos.x as u32).min(w - 1), (pos.y as u32).min(h - 1));
            wanted.push(pixel);
            if let Some((_, rgb)) = readings.iter().find(|(p, _)| *p == pixel) {
                if pin.first.is_none() {
                    // Anchor at the measured pixel centre. In particular, a
                    // click on an even-width centre line must flip by one pixel.
                    pin.source = geometry.source(pos2(pixel.0 as f32 + 0.5, pixel.1 as f32 + 0.5));
                    pin.first = Some(*rgb);
                }
                pin.current = Reading::Ready(*rgb);
            } else {
                pending = true;
                pin.current = Reading::Pending;
            }
        }
        // Request all visible points together. A late reply for a removed
        // point must never supply a different pin's value.
        if pending {
            wanted
        } else {
            Vec::new()
        }
    }
    pub(super) fn on_photo(&mut self, ui: &Ui, frame: Rect, rsp: &Response, settings: &Value) {
        let visible = ui.clip_rect().intersect(frame);
        if !visible.is_positive() {
            return;
        }
        let geometry = Geometry::new(frame, settings);
        if self.centre_requested {
            self.centre_requested = false;
            self.add(geometry.source(visible.center()));
            ui.ctx().request_repaint();
        }
        if let Some(pos) = rsp.hover_pos().filter(|p| visible.contains(*p)) {
            if self.points.len() < LIMIT && !rsp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                if rsp.clicked() && !rsp.double_clicked() {
                    self.add(geometry.source(pos));
                    ui.ctx().request_repaint();
                }
            }
        }
        let painter = ui.painter().with_clip_rect(visible);
        for (i, pin) in self.points.iter().enumerate() {
            let Some(pos) = geometry
                .position(pin.source)
                .filter(|p| visible.contains(*p))
            else {
                continue;
            };
            for (width, colour) in [(3_f32, Color32::BLACK), (1_f32, Color32::WHITE)] {
                painter.circle_stroke(pos, 5., Stroke::new(width, colour));
            }
            if visible.width().min(visible.height()) < 18. {
                continue;
            }
            let label = visible.shrink(9.).clamp(pos + vec2(12., -12.));
            painter.circle_filled(label, 8., Color32::from_black_alpha(215));
            painter.text(
                label,
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::proportional(11.),
                Color32::WHITE,
            );
        }
    }
    fn panel(&mut self, ui: &mut Ui) {
        if self.points.is_empty() {
            ui.weak("Click up to four points to track full-resolution RGB as you edit.");
        } else {
            ui.weak("RGB   ·   Reference → Current");
        }
        let mut remove = None;
        for (i, pin) in self.points.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.strong((i + 1).to_string());
                    swatch(ui, pin.first);
                    ui.weak("→");
                    match pin.current {
                        Reading::Pending => {
                            ui.weak("Reading…");
                        }
                        Reading::Outside => {
                            ui.weak("Cropped");
                        }
                        Reading::Ready(rgb) => swatch(ui, Some(rgb)),
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(format!("Remove pin {}", i + 1))
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.points.remove(i);
        }
        ui.horizontal_wrapped(|ui| {
            if self.points.len() < LIMIT
                && ui
                    .small_button("Pin centre")
                    .on_hover_text("Add a point at the centre of the visible photo")
                    .clicked()
            {
                self.centre_requested = true;
            }
            if !self.points.is_empty() {
                let ready = self
                    .points
                    .iter()
                    .all(|p| matches!(p.current, Reading::Ready(_)));
                if ui
                    .add_enabled(ready, egui::Button::new("Set reference").small())
                    .on_hover_text("Use the current values for the next comparison")
                    .clicked()
                {
                    for pin in &mut self.points {
                        if let Reading::Ready(rgb) = pin.current {
                            pin.first = Some(rgb);
                        }
                    }
                }
                if ui.small_button("Clear").clicked() {
                    self.points.clear();
                }
            }
        });
    }
}

fn swatch(ui: &mut Ui, value: Option<Rgb>) {
    let Some([r, g, b]) = value else {
        ui.weak("—");
        return;
    };
    let (rect, rsp) = ui.allocate_exact_size(vec2(12., 12.), Sense::hover());
    ui.painter().rect(
        rect,
        2.,
        Color32::from_rgb(r, g, b),
        (1., ui.visuals().weak_text_color()),
        egui::StrokeKind::Outside,
    );
    rsp.on_hover_text(format!("#{r:02X}{g:02X}{b:02X}"));
    ui.label(RichText::new(format!("{r} {g} {b}")).monospace().size(10.5));
}

impl Room {
    pub(super) fn pinning(&self) -> bool {
        self.pins.enabled
            && self.pins_available()
            && self.right
            && !self.layout.inspector_folded
            && !self.hidden
    }
    pub(super) fn pins_available(&self) -> bool {
        self.clipping_available()
            && !self.info_open
            && self
                .photos
                .get(self.active)
                .is_some_and(|row| row["legacy"] != true)
    }
    pub(super) fn pin_controls(&mut self, ui: &mut Ui) {
        if !self.pins_available() {
            self.pins.centre_requested = false;
            return;
        }
        if self.pins.enabled {
            if self.pins.has_points() {
                self.pins.refresh();
                if let Err(error) = self.sample_pins(ui.ctx()) {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            }
            self.pins.panel(ui);
            ui.separator();
        } else {
            self.pins.centre_requested = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_follow_flips_turns_and_crops_and_keep_the_first_value() {
        let mut pins = Pins::default();
        pins.add([0.5, 0.25]);
        let settings = json!({});
        let size = [100, 80];
        assert_eq!(pins.measure(&settings, size, &[]), [(50, 20)]);
        pins.measure(&settings, size, &[((50, 20), [12, 33, 251])]);
        assert_eq!(pins.points[0].current, Reading::Ready([12, 33, 251]));
        let flip = json!({"rotation":[0,0,true]});
        assert_eq!(pins.measure(&flip, size, &[]), [(49, 20)]);
        let turn = json!({"rotation":[1,0]});
        assert_eq!(pins.measure(&turn, [80, 100], &[]), [(59, 50)]);
        let crop = json!({"crop":[0.0,0.5,1.0,1.0]});
        assert!(pins.measure(&crop, [100, 40], &[]).is_empty());
        assert_eq!(pins.points[0].current, Reading::Outside);
        let crop = json!({"crop":[0.2,0.1,0.9,0.9]});
        assert_eq!(pins.measure(&crop, [70, 64], &[]), [(30, 12)]);
        pins.measure(&crop, [70, 64], &[((30, 12), [73, 96, 255])]);
        assert_eq!(pins.points[0].current, Reading::Ready([73, 96, 255]));
        assert_eq!(pins.points[0].first, Some([12, 33, 251]));
    }

    #[test]
    fn corrected_pins_stay_on_the_same_source_or_leave_the_frame() {
        let mut pins = Pins::default();
        pins.add([0.75, 0.5]);
        pins.add([0.999, 0.001]);
        let corrected = json!({"distortion":100});
        assert_eq!(pins.measure(&corrected, [1000, 1000], &[]), [(756, 500)]);
        assert_eq!(pins.points[1].current, Reading::Outside);
        let geometry = Geometry::new(
            Rect::from_min_size(Pos2::ZERO, vec2(440., 270.)),
            &json!({"distortion":-75,"rotation":[3,800,true],"crop":[0.14,0.2,0.9,0.7]}),
        );
        let p = pos2(156., 77.);
        assert!(geometry.position(geometry.source(p)).unwrap().distance(p) < 0.001);
    }

    #[test]
    fn removed_or_outdated_points_cannot_replace_live_readings() {
        let mut pins = Pins::default();
        for i in 0..6 {
            pins.add([i as f64 / 10., 0.5]);
        }
        assert_eq!(pins.points.len(), LIMIT);
        pins.points.remove(1);
        pins.refresh();
        let missing = pins.measure(
            &json!({}),
            [100, 80],
            &[((10, 40), [1, 2, 3]), ((20, 40), [50, 60, 70])],
        );
        assert_eq!(missing, [(0, 40), (20, 40), (30, 40)]);
        assert_eq!(pins.points[0].current, Reading::Pending);
        assert_eq!(pins.points[1].current, Reading::Ready([50, 60, 70]));
        assert_eq!(pins.points[2].current, Reading::Pending);
    }

    #[test]
    fn narrow_and_wide_inspectors_fit_four_reference_and_current_values() {
        for (width, mode, high) in [
            (225., egui::Theme::Light, true),
            (360., egui::Theme::Dark, false),
        ] {
            let ctx = Context::default();
            theme::install(&ctx);
            ctx.set_theme(mode);
            theme::appearance(&ctx, high);
            let mut pins = Pins::default();
            for i in 1..=4 {
                pins.add([i as f64 / 5., 0.5]);
            }
            for p in &mut pins.points {
                p.first = Some([255; 3]);
                p.current = Reading::Ready([123, 210, 190]);
            }
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 480.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        pins.panel(ui);
                        assert!(ui.min_rect().width() <= available + 1.);
                    });
                });
            }
            assert_eq!(pins.points.len(), 4);
        }
    }

    #[test]
    #[ignore = "requires the kehpt engine beside the desktop test executable"]
    fn rgb_pins_across_full_renders() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("sample.jpg");
        image::RgbImage::from_fn(96, 64, |x, _| {
            image::Rgb(if x < 48 {
                [50, 80, 100]
            } else {
                [130, 150, 165]
            })
        })
        .save(&path)
        .unwrap();
        let original = std::fs::read(&path).unwrap();
        let data = engine()
            .unwrap()
            .args(["project", "open"])
            .arg(root.path())
            .output()
            .unwrap();
        assert!(
            data.status.success(),
            "{}",
            String::from_utf8_lossy(&data.stderr)
        );
        let row = serde_json::from_slice::<Value>(&data.stdout).unwrap()["photos"][0].clone();
        let mut room = Room {
            module: Module::Develop,
            view: View::Loupe,
            root: root.path().display().to_string(),
            visible: vec![0],
            photos: vec![row],
            right: true,
            ..Default::default()
        };
        room.pins.enabled = true;
        room.pins.add([0.25, 0.5]);
        room.pins.add([0.75, 0.5]);
        let ctx = Context::default();
        let wait = |room: &mut Room| {
            let deadline = Instant::now() + Duration::from_secs(25);
            loop {
                room.pins.refresh();
                room.sample_pins(&ctx).unwrap();
                if room
                    .pins
                    .points
                    .iter()
                    .all(|p| p.current != Reading::Pending)
                {
                    break;
                }
                assert!(Instant::now() < deadline, "timed out reading pins");
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        wait(&mut room);
        let first = room.pins.points[0].first.unwrap();
        assert!(first[0].abs_diff(50) < 4);
        assert!(room.pins.points[1].first.unwrap()[0].abs_diff(130) < 4);
        room.photos[0]["settings"] = json!({"exposure":1.0});
        room.last_change = Some(Instant::now());
        room.pins.refresh();
        room.sample_pins(&ctx).unwrap();
        assert_eq!(room.pins.points[0].current, Reading::Pending);
        wait(&mut room);
        let args = vec!["project".into(), "detail".into(), room.root.clone()];
        let bytes = call(
            &args,
            Some(&room.photos[0]),
            &progress::Progress::new(&args),
            None,
        )
        .unwrap();
        let offset = 12 + 3 * (32 * 96 + 24);
        let expected: Rgb = bytes[offset..offset + 3].try_into().unwrap();
        assert!(expected[0] > first[0]);
        assert_eq!(room.pins.points[0].current, Reading::Ready(expected));
        room.clipping = true;
        room.detail.toggle(None);
        wait(&mut room);
        assert_eq!(room.pins.points[0].current, Reading::Ready(expected));
        assert_eq!(room.pins.points[0].first, Some(first));
        room.detail.toggle(None);
        room.photos[0]["settings"] = json!({"crop":[0.5,0.0,1.0,1.0]});
        wait(&mut room);
        assert_eq!(room.pins.points[0].current, Reading::Outside);
        assert!(matches!(room.pins.points[1].current, Reading::Ready(_)));
        room.photos[0]["settings"] = json!({});
        wait(&mut room);
        assert_eq!(room.pins.points[0].current, Reading::Ready(first));
        assert!(room.pending.is_empty() && room.changes.is_empty());
        assert!(!root.path().join("sample.jpg.kehpt.json").exists());
        assert_eq!(original, std::fs::read(path).unwrap());
    }

    #[test]
    fn keyboard_and_pointer_place_session_points_without_a_save() {
        let ctx = Context::default();
        let mut room = Room {
            module: Module::Develop,
            view: View::Loupe,
            photos: vec![json!({"settings":{}}), json!({"settings":{}})],
            visible: vec![0, 1],
            ..Default::default()
        };
        let before = room.photos.clone();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |room: &mut Room, events| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    room.shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let rect = Rect::from_min_max(pos2(40., 60.), pos2(440., 260.));
                        let rsp = ui.interact(rect, ui.id().with("pins"), Sense::click());
                        if room.pinning() {
                            room.pins.on_photo(ui, rect, &rsp, &json!({}));
                        }
                    });
                },
            );
        };
        frame(&mut room, vec![key(Key::I)]);
        assert!(room.pinning());
        let point = pos2(140., 210.);
        frame(
            &mut room,
            vec![egui::Event::PointerMoved(point), button(point, true)],
        );
        frame(&mut room, vec![button(point, false)]);
        assert_eq!(room.pins.points[0].source, [0.25, 0.75]);
        room.pins.centre_requested = true;
        frame(&mut room, vec![]);
        assert_eq!(room.pins.points[1].source, [0.5, 0.5]);
        frame(&mut room, vec![key(Key::Escape)]);
        assert!(!room.pinning());
        assert_eq!(room.pins.points.len(), 2);
        room.select(1);
        assert!(!room.pins.has_points());
        assert_eq!(before, room.photos);
        assert!(room.pending.is_empty() && room.changes.is_empty());
    }
}
