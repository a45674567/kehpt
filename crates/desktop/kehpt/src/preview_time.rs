//! Per-request counters for the desktop worker. Keep diagnostics separate
//! from the RGB protocol and never include a filename, error or recipe.
use std::io::Write;
use std::time::Instant;

#[derive(Default, serde::Serialize)]
pub(crate) struct Stages {
    #[serde(skip)]
    last: Option<Instant>,
    id: u64,
    pub verify_us: u64,
    pub lookup_us: u64,
    pub disk_hit: bool,
    pub decoded: bool,
    pub decode_us: u64,
    pub resize_us: u64,
    pub store_us: u64,
    pub prepare_us: u64,
    pub draft_us: u64,
    pub vector_pixels: usize,
    pub adjust_us: u64,
    pub send_us: u64,
}

impl Stages {
    pub fn start(id: u64) -> Self {
        Self {
            last: Some(Instant::now()),
            id,
            ..Self::default()
        }
    }

    // Capture disjoint intervals. An unused stage costs no clock read.
    pub fn lap(&mut self) -> u64 {
        let Some(last) = &mut self.last else {
            return 0;
        };
        let now = Instant::now();
        let elapsed = now.duration_since(*last).as_micros();
        *last = now;
        elapsed as u64
    }

    pub fn report(&mut self) {
        if self.last.is_some() {
            self.send_us = self.lap();
            if let Ok(record) = serde_json::to_string(self) {
                let _ = writeln!(std::io::stderr().lock(), "kehpt-preview-v1 {record}");
            }
        }
    }
}
