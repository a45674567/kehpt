//! Opt-in linear colour prototype. Keep an 800 px ungraded linear image for
//! one selection. The worker verifies each change, including texture hits.
mod shader;
use super::*;
use kehpt_render::{
    colour::{mixer_slot, MixerParams},
    linear::Grade,
};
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
    grade: PreviewGrade,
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

// Reject every stage that the shader cannot reproduce. The engine also
// validates the complete recipe before an upload or acknowledgement.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Controls {
    #[serde(default)]
    warmth: i16,
    #[serde(default)]
    tint: i16,
    #[serde(default)]
    rolloff: u8,
    #[serde(default = "unity")]
    gains: [f32; 3],
}

fn unity() -> [f32; 3] {
    [1.; 3]
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PreviewGrade {
    linear: Grade,
    mixer: Option<MixerParams>,
}

fn parameters(settings: &Value) -> Option<PreviewGrade> {
    let mut bands = [[0.; 3]; 8];
    let mut vibrance = 0.;
    let mut enabled = true;
    for (key, value) in settings.as_object()? {
        match key.as_str() {
            "linear" | "exposure" => continue,
            "enable_mixer" => enabled = value.as_bool()?,
            field => {
                let n = value.as_f64()?;
                if n.fract() != 0. || !(-100.0..=100.).contains(&n) {
                    return None;
                }
                if field == "vibrance" {
                    vibrance = n as f32;
                } else {
                    let (band, component) = mixer_slot(field)?;
                    bands[band][component] = n as f32;
                }
            }
        }
    }
    if !settings["linear"].is_object() {
        return None;
    }
    let ev = match settings.get("exposure") {
        Some(v) => v.as_f64()?,
        None => 0.,
    };
    let v = <Controls as serde::Deserialize>::deserialize(&settings["linear"]).ok()?;
    if !(-4.0..=4.0).contains(&ev)
        || !(-100..=100).contains(&v.warmth)
        || !(-100..=100).contains(&v.tint)
        || v.rolloff > 100
        || !v.gains.iter().all(|x| (0.25..=4.).contains(x))
    {
        return None;
    }
    Some(PreviewGrade {
        linear: Grade::new(ev as f32, v.gains, v.warmth, v.tint, v.rolloff),
        mixer: MixerParams::new(vibrance, if enabled { bands } else { [[0.; 3]; 8] }),
    })
}

fn grade_for(row: &Value) -> Option<PreviewGrade> {
    row["stamp"].as_array()?;
    parameters(&row["settings"])
}

pub(in crate::darkroom) fn colour_drag(ctx: &Context, row: &Value, next: &Value) -> bool {
    let prior = &row["settings"];
    if !prior["linear"].is_object() || !row["stamp"].is_array() || prior == next || !available(ctx)
    {
        return false;
    }
    let Some(grade) = parameters(next) else {
        return false;
    };
    let balance = ["warmth", "tint", "rolloff"]
        .iter()
        .any(|&k| prior["linear"][k] != next["linear"][k]);
    balance || parameters(prior).is_some_and(|old| old.mixer != grade.mixer)
}

struct Frame {
    base: u64,
    key: ImageKey,
    source: Value,
    grade: PreviewGrade,
    data: Arc<Vec<u8>>,
    // A displayed draft never advances the worker's confirmed key.
    pending: Option<String>,
}

impl Frame {
    fn preview(&mut self, key: &ImageKey, row: &Value) -> Option<(PreviewGrade, bool)> {
        if key.0 != self.key.0 || key.3.is_some() || source(row) != self.source {
            return None;
        }
        let held = key.1 == Size::HistogramDraft(800);
        let confirmed = key.2 == self.key.2;
        // Keep an immediate release from jumping back to a previous edit.
        // A regular Fit request for a different recipe cannot borrow a draft.
        let settling = key.1.full_fit() && (confirmed || self.pending.as_ref() == Some(&key.2));
        if !held && !settling {
            return None;
        }
        let grade = grade_for(row)?;
        if held {
            self.pending = (!confirmed).then(|| key.2.clone());
        }
        // Render from the already verified texture now, while the worker
        // checks the source again. Only complete() can confirm the new edit.
        Some((
            if confirmed { self.grade } else { grade },
            held && confirmed,
        ))
    }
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
        grade_for(row).is_some()
            && preview::Preferences::get(painter.ctx()).scope == scopes::Mode::Histogram
            && std::env::var_os("KEHPT_DISABLE_PREVIEW_WORKER").is_none()
            && std::env::var("KEHPT_DRAG_EDGE").map_or(true, |v| v == "800")
    }

    pub(super) fn request(&self, ctx: &Context, key: &ImageKey, row: &Value) -> Option<Request> {
        if key.1 != Size::HistogramDraft(800) || key.3.is_some() || !available(ctx) {
            return None;
        }
        let grade = grade_for(row)?;
        let source = source(row);
        let base = self
            .0
            .as_ref()
            .filter(|f| f.key.0 == key.0 && f.source == source)
            .map_or(0, |f| f.base);
        Some(Request {
            base,
            source,
            grade,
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
                    frame.grade = req.grade;
                }
            }
        } else {
            self.0 = Some(Frame {
                base: ticket.id,
                key: key.clone(),
                source: req.source.clone(),
                grade: req.grade,
                data: Arc::new(bytes),
                pending: None,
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
        &mut self,
        painter: &egui::Painter,
        rect: Rect,
        key: &ImageKey,
        row: &Value,
        placement: Placement,
        trace: &mut trace::Trace,
    ) -> bool {
        let Some(frame) = &mut self.0 else {
            return false;
        };
        let Some((grade, exact)) = frame.preview(key, row) else {
            return false;
        };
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
        device.paint(painter, target, frame.data.clone(), Some(grade));
        if trace::enabled() && matches!(placement, Placement::Loupe { .. }) {
            let source = if exact {
                trace::Source::GpuConfirmed
            } else {
                trace::Source::GpuDraft
            };
            trace.paint(painter, key, egui::TextureId::User(frame.base), source);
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
            grade: grade_for(&row).unwrap(),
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
    fn grade_requires_valid_supported_controls_and_a_stamped_image() {
        let mut row = json!({"stamp":[20,123],"settings":{"linear":{}}});
        assert_eq!(grade_for(&row).unwrap().linear.gain, [1.; 3]);
        row["settings"]["exposure"] = json!(-2.);
        assert_eq!(grade_for(&row).unwrap().linear.gain, [0.25; 3]);
        row["settings"]["linear"] =
            json!({"gains":[1.25,0.75,1.],"tint":-22,"warmth":16,"rolloff":88});
        assert_eq!(
            grade_for(&row),
            Some(PreviewGrade {
                linear: Grade::new(-2., [1.25, 0.75, 1.], 16, -22, 88),
                mixer: None
            })
        );
        for (key, value) in [
            ("contrast", json!(1.2)),
            ("hue_red", json!(-101)),
            ("hue_blue", json!(0.5)),
            ("hue_unknown", json!(0)),
            ("hue_blue_extra", json!(1)),
            ("saturation", json!(1)),
            ("enable_mixer", json!(0)),
            ("vibrance", json!("12")),
            ("linear", json!({"tint":101})),
            ("linear", json!({"warmth":-101})),
            ("linear", json!({"rolloff":101})),
            ("linear", json!({"gains":[0.,1.,1.]})),
            ("linear", json!({"gains":[1.,2.]})),
            ("linear", json!({"negative":{"enabled":false}})),
            ("linear", json!({"unknown":1})),
            ("exposure", json!(5.)),
            ("gradients", json!([])),
            ("crop", json!([0., 0., 1., 1.])),
        ] {
            let mut changed = row.clone();
            changed["settings"][key] = value;
            assert_eq!(grade_for(&changed), None);
        }
        row["stamp"] = Value::Null;
        assert_eq!(grade_for(&row), None);
    }

    #[test]
    fn pending_drag_draws_the_new_grade_without_confirming_or_changing_the_base() {
        let mut row = json!({"id":"master","path":"chart.tif","stamp":[123,45],
            "source":"first","settings":{"linear":{}}});
        let mut key = (
            0,
            Size::HistogramDraft(800),
            row["settings"].to_string(),
            None,
        );
        let initial = grade_for(&row).unwrap();
        let mut frame = Frame {
            key: key.clone(),
            source: source(&row),
            grade: initial,
            base: 3,
            data: Arc::new(vec![]),
            pending: None,
        };
        assert_eq!(frame.preview(&key, &row), Some((initial, true)));
        row["settings"]["linear"]["warmth"] = json!(45);
        key.2 = row["settings"].to_string();
        let next = grade_for(&row).unwrap();
        assert_ne!(initial, next);
        assert_eq!(frame.preview(&key, &row), Some((next, false)));
        assert_ne!(frame.key, key);
        assert_eq!(frame.grade, initial);
        for field in ["stamp", "source", "path", "id"] {
            let mut other = row.clone();
            other[field] = json!("changed");
            assert_eq!(frame.preview(&key, &other), None);
        }
        key.1 = Size::Draft(800);
        assert_eq!(frame.preview(&key, &row), None);
        for size in [Direct(1600), Size::HistogramFit] {
            key.1 = size;
            assert_eq!(frame.preview(&key, &row), Some((next, false)));
        }
        row["settings"]["exposure"] = json!(1);
        key.2 = row["settings"].to_string();
        assert_eq!(frame.preview(&key, &row), None);
        key.1 = Size::HistogramDraft(800);
        row["settings"]["crop"] = json!([0.1, 0.1, 0.8, 0.8]);
        key.2 = row["settings"].to_string();
        assert_eq!(frame.preview(&key, &row), None);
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
                grade: PreviewGrade {
                    linear: Grade::new(0., [gain; 3], 0, 0, 0),
                    mixer: None,
                },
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
        assert_eq!(draft.0.as_ref().unwrap().grade.linear.gain, [1.; 3]);
        let ok = make(&mut session, seed.id, json!("master"), 2., vec![]);
        draft.complete(&ok, &next);
        assert_eq!(draft.0.as_ref().unwrap().key, next);
        assert_eq!(draft.0.as_ref().unwrap().grade.linear.gain, [2.; 3]);
        assert!(Arc::ptr_eq(&original, &draft.0.as_ref().unwrap().data));
    }
}
