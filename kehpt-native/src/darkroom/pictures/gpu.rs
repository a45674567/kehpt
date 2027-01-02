//! Opt-in exposure prototype. Keep an 800 px ungraded linear image for
//! one selection. The worker verifies each change, including texture hits.
mod shader;
use super::*;
use std::io::{self, Read};
use std::sync::{Arc, Mutex};

pub(crate) use shader::Device;
pub(super) fn available(ctx: &Context) -> bool {
    Device::get(ctx).is_some()
}

pub(super) fn read_base(output: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0; 12];
    output.read_exact(&mut header)?;
    let [w, h] = dimensions(&header);
    if &header[..4] != b"KHL1" || w.min(h) < 1 || w.max(h) > 800 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; 12 + 12 * w * h];
    bytes[..12].copy_from_slice(&header);
    output.read_exact(&mut bytes[12..])?;
    Ok(bytes)
}

fn dimensions(header: &[u8]) -> [usize; 2] {
    [4, 8].map(|i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()) as usize)
}

#[derive(Clone)]
pub(super) struct Request {
    pub(super) base: u64,
    source: Value,
    gain: f32,
    result: Arc<Mutex<Option<Vec<u8>>>>,
}

impl Request {
    pub(super) fn publish(&self, bytes: Vec<u8>) {
        if let Ok(mut slot) = self.result.lock() {
            *slot = Some(bytes);
        }
    }
}

fn source(row: &Value) -> Value {
    json!([row["path"], row["stamp"], row["source"], row["id"]])
}

fn exposure(row: &Value) -> Option<f32> {
    let s = &row["settings"];
    if !row["stamp"].is_array()
        || s["linear"] != json!({})
        || !s
            .as_object()?
            .keys()
            .all(|k| matches!(k.as_str(), "linear" | "exposure"))
    {
        return None;
    }
    let ev = match s.get("exposure") {
        Some(v) => v.as_f64()? as f32,
        None => 0.,
    };
    ev.is_finite().then(|| ev.exp2())
}

struct Frame {
    base: u64,
    key: ImageKey,
    source: Value,
    gain: f32,
    data: Arc<Vec<u8>>,
}

#[derive(Default)]
pub(super) struct Draft(Option<Frame>);

impl Draft {
    // Only warm an eligible idle loupe after its real photo and scopes are
    // available. Never schedule a speculative command on the CLI path.
    pub(super) fn needs_base(&self, painter: &egui::Painter, rect: Rect, row: &Value) -> bool {
        let Some(device) = Device::get(painter.ctx()) else {
            return false;
        };
        if let Some(frame) = &self.0 {
            if source(row) == frame.source {
                device.paint(painter, rect, frame.data.clone(), None);
            }
            return false;
        }
        exposure(row).is_some()
            && preview::Preferences::get(painter.ctx()).scope == scopes::Mode::Histogram
            && std::env::var_os("KEHPT_DISABLE_PREVIEW_WORKER").is_none()
            && std::env::var("KEHPT_DRAG_EDGE").map_or(true, |v| v == "800")
    }

    pub(super) fn request(&self, ctx: &Context, key: &ImageKey, row: &Value) -> Option<Request> {
        if key.1 != Size::HistogramDraft(800) || key.3.is_some() || !available(ctx) {
            return None;
        }
        let gain = exposure(row)?;
        let source = source(row);
        let base = self
            .0
            .as_ref()
            .filter(|f| f.key.0 == key.0 && f.source == source)
            .map_or(0, |f| f.base);
        Some(Request {
            base,
            source,
            gain,
            result: Default::default(),
        })
    }

    pub(super) fn complete(&mut self, ticket: &worker::Ticket, key: &ImageKey) {
        let Some(req) = &ticket.gpu else { return };
        let Some(bytes) = req.result.lock().ok().and_then(|mut r| r.take()) else {
            return;
        };
        if bytes.is_empty() {
            if let Some(frame) = &mut self.0 {
                if frame.base == req.base && frame.source == req.source && frame.key.0 == key.0 {
                    frame.key = key.clone();
                    frame.gain = req.gain;
                }
            }
        } else {
            self.0 = Some(Frame {
                base: ticket.id,
                key: key.clone(),
                source: req.source.clone(),
                gain: req.gain,
                data: Arc::new(bytes),
            });
        }
    }

    pub(super) fn matches(&self, ctx: &Context, key: &ImageKey, row: &Value) -> bool {
        self.0
            .as_ref()
            .is_some_and(|f| &f.key == key && f.source == source(row))
            && available(ctx)
    }

    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        key: &ImageKey,
        row: &Value,
        placement: Placement,
        trace: &mut trace::Trace,
    ) -> bool {
        let Some(frame) = &self.0 else { return false };
        let held = key.1 == Size::HistogramDraft(800);
        let same = key.2 == frame.key.2;
        // Keep the last confirmed draft visible as the Fit result settles.
        if !(held || key.1 == Direct(1600) && same)
            || key.0 != frame.key.0
            || exposure(row).is_none()
            || source(row) != frame.source
        {
            return false;
        }
        let Some(device) = Device::get(painter.ctx()) else {
            return false;
        };
        let [w, h] = dimensions(&frame.data);
        let size = vec2(w as f32, h as f32);
        let fit = (rect.width() / size.x).min(rect.height() / size.y);
        let target = Rect::from_center_size(rect.center(), size * fit);
        if !target.intersects(painter.clip_rect()) {
            return false;
        }
        device.paint(painter, target, frame.data.clone(), Some(frame.gain));
        if trace::enabled() && matches!(placement, Placement::Loupe { .. }) {
            trace.paint(
                painter,
                key,
                egui::TextureId::User(frame.base),
                held && same,
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redrawing_fit_keeps_the_matching_idle_upload_and_a_switch_drops_it() {
        let ctx = Context::default();
        let row =
            json!({"path":"sample.dng","id":"master","stamp":[120,49],"settings":{"linear":{}}});
        let mut cache = Cache::default();
        let key = (0, Direct(1600), row["settings"].to_string(), None);
        let image = ctx.load_texture(
            "Fit",
            egui::ColorImage::new([1, 1], Color32::WHITE),
            Default::default(),
        );
        cache.order.push_back(key.clone());
        cache.ready.insert(key.clone(), Ok((image, None)));
        let mut ticket = cache.worker.ticket();
        let req = Request {
            base: 0,
            source: source(&row),
            gain: 1.,
            result: Default::default(),
        };
        ticket.gpu = Some(req.clone());
        let (tx, rx) = mpsc::channel();
        let draft = (0, Size::HistogramDraft(800), key.2.clone(), None);
        cache.live.push(Render {
            thumbnail_path: None,
            measuring: None,
            superseded: false,
            key: draft,
            ticket: Some(ticket),
            rx,
        });
        for _ in 0..3 {
            assert!(cache
                .fetch(&ctx, "", 0, &row, Direct(1600), false, None)
                .1
                .is_some());
            assert!(!cache.live[0].superseded);
        }
        req.publish(vec![1; 24]);
        drop(tx);
        cache.fetch(&ctx, "", 0, &row, Direct(1600), false, None);
        assert!(cache.live.is_empty() && cache.gpu.0.is_some());
        cache.select_loupe(Some(&row), Some(&row));
        assert!(cache.gpu.0.is_none());
    }
    #[test]
    fn base_reader_checks_format_size_and_every_byte_before_upload() {
        let linear = b"KHL1\x01\0\0\0\x01\0\0\0abcdefghijkl";
        for n in 0..linear.len() {
            assert!(read_base(&mut &linear[..n]).is_err());
        }
        assert_eq!(read_base(&mut linear.as_slice()).unwrap(), linear);
        for (index, value) in [(2, b'P'), (4, 0), (5, 4), (8, 0), (10, 1)] {
            let mut bytes = *linear;
            bytes[index] = value;
            assert_eq!(
                read_base(&mut bytes.as_slice()).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn exposure_is_limited_to_the_unmodified_linear_pipeline() {
        let mut row = json!({"stamp":[20,123],"settings":{"linear":{}}});
        assert_eq!(exposure(&row), Some(1.));
        row["settings"]["exposure"] = json!(-2.);
        assert_eq!(exposure(&row), Some(0.25));
        for (key, value) in [
            ("contrast", json!(1.2)),
            ("linear", json!({"tint":10})),
            ("gradients", json!([])),
            ("crop", json!([0., 0., 1., 1.])),
        ] {
            let mut changed = row.clone();
            changed["settings"][key] = value;
            assert_eq!(exposure(&changed), None);
        }
        row["stamp"] = Value::Null;
        assert_eq!(exposure(&row), None);
    }

    #[test]
    fn acknowledgement_cannot_apply_a_gain_to_another_base_or_selection() {
        let mut session = worker::Session::default();
        let mut draft = Draft::default();
        let make = |session: &mut worker::Session, base, source: Value, gain, bytes: Vec<u8>| {
            let mut t = session.ticket();
            let r = Request {
                base,
                source,
                gain,
                result: Default::default(),
            };
            r.publish(bytes);
            t.gpu = Some(r);
            t
        };
        let key = (0, Size::HistogramDraft(800), "first".to_owned(), None);
        let seed = make(&mut session, 0, json!("master"), 1., vec![1; 24]);
        draft.complete(&seed, &key);
        let original = draft.0.as_ref().unwrap().data.clone();
        let mut next = key.clone();
        next.2 = "second".into();
        let wrong = make(&mut session, 99, json!("master"), 2., vec![]);
        draft.complete(&wrong, &next);
        let other = make(&mut session, seed.id, json!("copy"), 2., vec![]);
        draft.complete(&other, &next);
        assert_eq!(draft.0.as_ref().unwrap().gain, 1.);
        let ok = make(&mut session, seed.id, json!("master"), 2., vec![]);
        draft.complete(&ok, &next);
        assert_eq!(draft.0.as_ref().unwrap().key, next);
        assert_eq!(draft.0.as_ref().unwrap().gain, 2.);
        assert!(Arc::ptr_eq(&original, &draft.0.as_ref().unwrap().data));
    }
}
