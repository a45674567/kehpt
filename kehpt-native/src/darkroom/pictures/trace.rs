//! Join local UI edits, render requests and externally captured Fit frames.
//! Never print the recipe, image path, project revision or pixel values.
pub(super) mod engine;
use super::*;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    OnceLock,
};

fn sequence() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn clock_us() -> u128 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros()
}

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("KEHPT_PREVIEW_TRACE").is_some())
}

pub(super) struct Trace {
    target: Option<Target>,
    marker: bool,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            target: None,
            marker: enabled() && std::env::var_os("KEHPT_PREVIEW_MARKER").is_some(),
        }
    }
}

struct Target {
    version: usize,
    settings: String,
    revision: u64,
    start: Instant,
    drawn: Option<(egui::TextureId, bool, u32, u64)>,
    exposure: Exposure,
}

enum Exposure {
    Idle,
    Held,
    Released(Instant),
}

impl Target {
    fn matches(&self, version: usize, settings: &str) -> bool {
        self.version == version && self.settings == settings
    }

    fn finish(&self, reason: &str) {
        if matches!(self.exposure, Exposure::Released(_)) {
            eprintln!(
                "unsettled revision={} reason={reason} t_us={}",
                self.revision,
                clock_us()
            );
        }
        if !matches!(self.drawn, Some((_, true, _, _))) {
            eprintln!(
                "unmatched revision={} reason={reason} t_us={}",
                self.revision,
                clock_us()
            );
        }
    }

    fn release(&mut self) {
        if matches!(self.exposure, Exposure::Held) {
            self.exposure = Exposure::Released(Instant::now());
            eprintln!(
                "release revision={} version={} t_us={}",
                self.revision,
                self.version,
                clock_us()
            );
            self.settle(true);
        }
    }

    fn settle(&mut self, already_drawn: bool) {
        // A full Fit cache hit may have appeared before pointer-up. A
        // matching draft is never a settled frame, even on a small source.
        if let (Exposure::Released(start), Some((_, true, 1600, frame))) =
            (&self.exposure, self.drawn)
        {
            let elapsed = if already_drawn {
                0
            } else {
                start.elapsed().as_micros()
            };
            eprintln!(
                "settled revision={} frame={frame} already_drawn={already_drawn} release_to_paint_us={elapsed} t_us={}",
                self.revision, clock_us()
            );
            self.exposure = Exposure::Idle;
        }
    }

    fn record(&mut self, texture: egui::TextureId, exact: bool, edge: u32) -> u64 {
        if let Some((id, matched, size, frame)) = self.drawn {
            if (texture, exact, edge) == (id, matched, size) {
                return frame;
            }
        }
        let frame = sequence();
        self.drawn = Some((texture, exact, edge, frame));
        eprintln!("paint frame={frame} revision={} version={} texture={texture:?} exact={exact} edge={edge} input_to_paint_us={} t_us={}",
            self.revision, self.version, self.start.elapsed().as_micros(), clock_us());
        self.settle(false);
        frame
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        if let Some(old) = self.target.take() {
            old.finish("closed");
        }
    }
}

impl Trace {
    fn begin(&mut self, version: usize, settings: String, kind: &'static str) {
        if let Some(old) = self.target.take() {
            old.finish("superseded");
        }
        let revision = sequence();
        let start = Instant::now();
        eprintln!(
            "input revision={revision} version={version} kind={kind} t_us={}",
            clock_us()
        );
        self.target = Some(Target {
            version,
            settings,
            revision,
            start,
            drawn: None,
            exposure: Exposure::Idle,
        });
    }

    pub(super) fn request(&self, key: &ImageKey, worker: Option<u64>) -> u64 {
        let request = sequence();
        let revision = self
            .target
            .as_ref()
            .filter(|t| t.matches(key.0, &key.2) && key.3.is_none() && key.1.fit())
            .map_or(0, |t| t.revision);
        eprintln!(
            "queue request={request} revision={revision} version={} edge={} worker={} t_us={}",
            key.0,
            key.1.edge(),
            worker.unwrap_or_default(),
            clock_us()
        );
        request
    }

    pub(super) fn paint(
        &mut self,
        paint: &egui::Painter,
        key: &ImageKey,
        texture: egui::TextureId,
        exact: bool,
    ) {
        if !self
            .target
            .as_ref()
            .is_some_and(|t| t.matches(key.0, &key.2))
        {
            self.begin(key.0, key.2.clone(), "view");
        }
        let frame = self
            .target
            .as_mut()
            .unwrap()
            .record(texture, exact, key.1.edge());
        if self.marker {
            marker(paint, frame);
        }
    }
}

impl Cache {
    pub(in crate::darkroom) fn trace_grade_drag(&mut self, version: usize) {
        if let Some(target) = self.trace.target.as_mut().filter(|t| t.version == version) {
            target.exposure = Exposure::Held;
        }
    }

    pub(in crate::darkroom) fn trace_release(&mut self, ctx: &Context) {
        if enabled() && ctx.input(|i| i.pointer.primary_released()) {
            if let Some(target) = self.trace.target.as_mut() {
                target.release();
            }
        }
    }

    pub(in crate::darkroom) fn trace_input(
        &mut self,
        version: usize,
        settings: &Value,
        kind: &'static str,
    ) {
        if enabled() {
            self.trace.begin(version, settings.to_string(), kind);
        }
    }
}

// A separate capture process can read the marker and photo in one scanline.
// Paint the same code on every redraw until the photo or requested edit changes.
fn marker_bits(frame: u64) -> u64 {
    0xA5u64 | ((frame & 0xffff_ffff) << 8) | (0x5A << 40)
}

fn marker(paint: &egui::Painter, frame: u64) {
    let bounds = paint.clip_rect();
    let scale = paint.ctx().pixels_per_point();
    let x = (bounds.left() * scale).ceil() + 4.;
    let y = (bounds.center().y * scale).round() - 4.;
    if bounds.width() * scale < 152. || bounds.height() * scale < 8. {
        return;
    }
    let bits = marker_bits(frame);
    for bit in 0..48 {
        let colour = if bits & (1 << bit) != 0 {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let origin = pos2(x + 3. * bit as f32, y) / scale;
        paint.rect_filled(
            Rect::from_min_size(origin, vec2(3., 8.) / scale),
            0.,
            colour,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraws_share_a_marker_but_a_new_target_or_texture_does_not() {
        let mut trace = Trace::default();
        let texture = egui::TextureId::Managed(18);
        trace.begin(2, "a".into(), "edit");
        let target = trace.target.as_mut().unwrap();
        assert!(target.matches(2, "a"));
        assert!(!target.matches(2, "b"));
        assert!(!target.matches(1, "a"));
        let held = target.record(texture, false, 1600);
        assert_eq!(target.record(texture, false, 1600), held);
        let exact = target.record(egui::TextureId::Managed(22), true, 1600);
        assert_ne!(held, exact);
        assert_eq!(
            target.record(egui::TextureId::Managed(22), true, 1600),
            exact
        );
        trace.begin(3, "a".into(), "select");
        assert_ne!(
            trace.target.as_mut().unwrap().record(texture, false, 1600),
            held
        );
    }

    #[test]
    fn only_the_released_edit_can_settle_and_only_at_full_size() {
        let mut cache = Cache::default();
        let texture = egui::TextureId::Managed(17);
        cache.trace.begin(2, "one".into(), "edit");
        cache.trace_grade_drag(2);
        let target = cache.trace.target.as_mut().unwrap();
        let draft = target.record(texture, true, 800);
        target.release();
        let Exposure::Released(start) = target.exposure else {
            panic!()
        };
        target.release();
        assert!(matches!(target.exposure, Exposure::Released(t) if t == start));
        let waiting = target.record(texture, false, 1600);
        assert_ne!(draft, waiting);
        assert!(matches!(target.exposure, Exposure::Released(_)));
        let exact = target.record(texture, true, 1600);
        assert_ne!(waiting, exact);
        assert!(matches!(target.exposure, Exposure::Idle));
        assert_eq!(exact, target.record(texture, true, 1600));

        cache.trace.begin(2, "two".into(), "edit");
        cache.trace_grade_drag(2);
        let target = cache.trace.target.as_mut().unwrap();
        target.record(texture, true, 1600);
        target.release();
        assert!(matches!(target.exposure, Exposure::Idle));

        cache.trace.begin(2, "three".into(), "edit");
        cache.trace_grade_drag(2);
        cache.trace.target.as_mut().unwrap().release();
        cache.trace.begin(3, "four".into(), "select");
        let target = cache.trace.target.as_mut().unwrap();
        assert!(matches!(target.exposure, Exposure::Idle));
    }

    #[test]
    fn scanline_code_has_distinct_guards_and_little_endian_frame() {
        let bits = marker_bits(0x8123_45fe);
        assert_eq!(
            bits.to_le_bytes()[..6],
            [0xa5, 0xfe, 0x45, 0x23, 0x81, 0x5a]
        );
    }
}
