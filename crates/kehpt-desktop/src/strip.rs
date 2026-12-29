//! Debounced, read-only shoot, card and catalogue snapshots. Counts arrive
//! before the first uncached RAW. A folder change cancels the old decoder.
use crate::engine;
use eframe::egui::{self, ColorImage, Context, TextureHandle};
use serde::Deserialize;
use std::{
    io::{self, BufReader, Read},
    path::Path,
    process::{Child, Stdio},
    sync::{
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Shoot,
    Video,
    Source,
    Library,
}

#[derive(Deserialize)]
pub struct Album {
    pub name: String,
    pub files: usize,
}

#[derive(Deserialize)]
pub struct Drive {
    pub name: String,
    pub root: String,
    pub files: usize,
    pub deep: bool,
}

#[derive(Deserialize)]
struct Cached {
    filename: String,
    preview_path: String,
}

#[derive(Deserialize)]
struct Summary {
    card: Option<String>,
    files: usize,
    bytes: Option<u64>,
    clip: Option<String>,
    #[serde(default)]
    pairs: usize,
    kept: Option<usize>,
    #[serde(default)]
    drives: Vec<Drive>,
    #[serde(default)]
    albums: Vec<Album>,
    frames: Vec<Cached>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Record {
    Summary(Summary),
    Preview { filename: String, image: String },
    Scan { found: usize },
    Tile { tile: String, jpeg: Option<String> },
}

enum Event {
    Summary(Summary),
    Photo(String, ColorImage),
    Found(usize),
    Tile(String, Option<ColorImage>),
    Finished(bool),
}

fn thumbnail(bytes: &[u8]) -> Option<ColorImage> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1600);
    limits.max_image_height = Some(1600);
    reader.limits(limits);
    let img = reader.decode().ok()?.into_rgb8();
    Some(ColorImage::from_rgb(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}

fn cached(path: &Path) -> Option<ColorImage> {
    if path.is_symlink() || !path.is_file() {
        return None;
    }
    let mut buf = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut buf)
        .ok()?;
    thumbnail(&buf)
}

fn read_stream(input: impl Read, send: &impl Fn(Event)) -> io::Result<()> {
    let stream = BufReader::new(input).take(24 * 1024 * 1024);
    let records = serde_json::Deserializer::from_reader(stream).into_iter::<Record>();
    let mut summary_seen = false;
    let mut tiles = 0;
    let decode = |encoded: String| {
        base64::decode(encoded)
            .ok()
            .and_then(|bytes| thumbnail(&bytes))
    };
    for record in records {
        match record? {
            Record::Summary(mut summary) if !summary_seen => {
                summary_seen = true;
                let frames = std::mem::take(&mut summary.frames);
                send(Event::Summary(summary));
                for frame in frames.iter().take(6) {
                    if let Some(img) = cached(Path::new(&frame.preview_path)) {
                        send(Event::Photo(frame.filename.clone(), img));
                    }
                }
            }
            Record::Scan { found } if !summary_seen => send(Event::Found(found)),
            Record::Tile { tile, jpeg } if tiles < PAGE => {
                tiles += 1;
                send(Event::Tile(tile, jpeg.and_then(decode)));
            }
            Record::Preview { filename, image } if summary_seen && tiles < 6 => {
                tiles += 1;
                if let Some(img) = decode(image) {
                    send(Event::Photo(filename, img));
                }
            }
            _ => return Err(io::Error::other("Unexpected preview data")),
        }
    }
    if !summary_seen {
        return Err(io::Error::other("Missing folder summary"));
    }
    Ok(())
}

type Active = Arc<Mutex<Option<Child>>>;

fn load(
    mode: Mode,
    path: &str,
    offset: usize,
    active: Active,
    send: &impl Fn(Event),
) -> io::Result<()> {
    let mut cmd = engine()?;
    match mode {
        Mode::Library => cmd.args(["library", "overview"]),
        Mode::Video => cmd.args(["clip-overview", "--", path]),
        Mode::Source => cmd
            .env("KEHPT_CONTACT_OFFSET", offset.to_string())
            .args(["overview", "--source", "--", path]),
        Mode::Shoot => cmd.args(["overview", "--", path]),
    };
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let pipe = child.stdout.take().unwrap();
    {
        let mut slot = active.lock().unwrap();
        // The user may have switched folders while the engine was starting.
        if Arc::strong_count(&active) == 1 {
            let _ = child.kill();
            child.wait()?;
            return Ok(());
        }
        *slot = Some(child);
    }
    let result = read_stream(pipe, send);
    let mut child = active.lock().unwrap().take().unwrap();
    if result.is_err() {
        let _ = child.kill();
    }
    if !child.wait()?.success() {
        return Err(io::Error::other("Cannot read folder"));
    }
    result
}

struct Pending {
    rx: Receiver<Event>,
    active: Active,
}

impl Pending {
    fn start(ctx: Context, mode: Mode, path: String, offset: usize) -> Self {
        let (tx, rx) = mpsc::sync_channel(3);
        let active = Active::default();
        let worker = active.clone();
        std::thread::spawn(move || {
            let send = |event| {
                if tx.send(event).is_ok() {
                    ctx.request_repaint();
                }
            };
            let result = load(mode, &path, offset, worker, &send);
            send(Event::Finished(result.is_ok()));
        });
        Self { rx, active }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(child) = self.active.lock().unwrap().as_mut() {
            // The worker always waits for the process off the UI thread.
            let _ = child.kill();
        }
    }
}

pub const PAGE: usize = 12;

#[derive(Default)]
pub struct Sheet {
    pub tiles: Vec<(String, Option<TextureHandle>)>,
    pub offset: usize,
    pub found: usize,
    pub focus: Option<usize>,
    pub anchor: Option<usize>,
}

#[derive(Default)]
pub struct Strip {
    pub sheet: Sheet,
    pub picks: crate::selection::Selection,
    path: String,
    mode: Option<Mode>,
    scheduled: Option<Instant>,
    pending: Option<Pending>,
    pub frames: Vec<(String, TextureHandle)>,
    pub current: usize,
    pub files: Option<usize>,
    pub bytes: Option<u64>,
    pub clip: Option<String>,
    pub kept: Option<usize>,
    pub pairs: usize,
    pub drives: Vec<Drive>,
    pub albums: Vec<Album>,
    pub error: Option<String>,
}

impl Strip {
    pub fn invalidate(&mut self) {
        *self = Self {
            picks: std::mem::take(&mut self.picks),
            ..Self::default()
        };
    }

    // Each Pending owns a private receiver. Dropping it here also
    // discards any thumbnails still queued by the replaced card.
    fn apply_summary(&mut self, summary: Summary) -> bool {
        if (self.mode == Some(Mode::Source) || summary.card.is_some())
            && self.picks.observe(&summary.card)
        {
            self.files = None;
            self.bytes = None;
            self.turn_page(0);
            return false;
        }
        if self.sheet.offset == 0 || self.files != Some(summary.files) {
            self.bytes = summary.bytes;
        }
        self.files = Some(summary.files);
        self.clip = summary.clip;
        self.kept = summary.kept;
        self.pairs = summary.pairs;
        self.drives = summary.drives;
        self.albums = summary.albums;
        true
    }

    pub fn source_matches(&self, path: &str) -> bool {
        self.mode == Some(Mode::Source) && self.path == path
    }

    pub fn choose(&mut self, index: usize, range: bool) {
        let Some((name, _)) = self.sheet.tiles.get(index) else {
            return;
        };
        self.picks.notice = None;
        let selected = !self.picks.contains(name);
        let start = self.sheet.anchor.filter(|_| range).unwrap_or(index);
        for (path, _) in &self.sheet.tiles[start.min(index)..=start.max(index)] {
            self.picks.set(path, selected);
        }
        self.sheet.anchor = Some(index);
    }

    pub fn turn_page(&mut self, offset: usize) {
        self.pending = None;
        self.current = 0;
        self.sheet = Sheet {
            offset,
            ..Sheet::default()
        };
        self.error = None;
        self.scheduled = Some(Instant::now());
    }

    /// Reserve positions during discovery so previews do not move under the pointer.
    pub fn slots(&self, source: bool) -> usize {
        if source {
            self.files
                .map_or(PAGE, |n| n.saturating_sub(self.sheet.offset).min(PAGE))
        } else if self.loading() {
            self.files.unwrap_or(6).min(6).max(self.frames.len())
        } else {
            self.frames.len()
        }
    }

    pub fn tile(&self, index: usize, source: bool) -> Option<(&str, &TextureHandle)> {
        if source {
            let (name, image) = self.sheet.tiles.get(index)?;
            Some((name, image.as_ref()?))
        } else {
            let (name, image) = self.frames.get(index)?;
            Some((name, image))
        }
    }

    pub fn available(&self) -> bool {
        !self.frames.is_empty()
    }

    pub fn loading(&self) -> bool {
        self.scheduled.is_some() || self.pending.is_some()
    }

    pub fn update(&mut self, ctx: &Context, path: &str, mode: Mode) {
        let path = match mode {
            Mode::Library => "",
            Mode::Source => path,
            _ => path.trim(),
        };
        if mode == Mode::Source {
            self.picks.source(path);
        }
        if self.mode != Some(mode) || self.path != path {
            self.invalidate();
            self.mode = Some(mode);
            self.path = path.to_owned();
            if mode == Mode::Library {
                self.scheduled = Some(Instant::now());
            } else if !path.is_empty() {
                self.scheduled = Some(Instant::now() + Duration::from_millis(400));
            }
        }
        if let Some(at) = self.scheduled {
            if at > Instant::now() {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
                return;
            }
            self.scheduled = None;
            self.pending = Some(Pending::start(
                ctx.clone(),
                mode,
                self.path.clone(),
                self.sheet.offset,
            ));
        }
        while let Some(task) = &self.pending {
            match task.rx.try_recv() {
                Ok(Event::Summary(summary)) => {
                    if !self.apply_summary(summary) {
                        ctx.request_repaint();
                        break;
                    }
                }
                Ok(Event::Found(n)) => self.sheet.found = n,
                Ok(Event::Tile(name, image)) => {
                    let texture = image.map(|img| {
                        ctx.load_texture("Card preview", img, egui::TextureOptions::LINEAR)
                    });
                    self.sheet.tiles.push((name, texture));
                }
                Ok(Event::Photo(name, img)) => {
                    let texture =
                        ctx.load_texture("Photo preview", img, egui::TextureOptions::LINEAR);
                    self.frames.push((name, texture));
                }
                Ok(Event::Finished(true)) => {
                    self.pending = None;
                    if self.sheet.offset > 0 && self.files.is_some_and(|n| self.sheet.offset >= n) {
                        self.turn_page(0);
                        ctx.request_repaint();
                    }
                }
                Ok(Event::Finished(false)) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.error = Some(
                        if mode == Mode::Video {
                            "Check the SDR clip, FFmpeg and FFprobe."
                        } else if mode == Mode::Library {
                            "Couldn’t read the catalogue."
                        } else if self.files.is_some() {
                            "Some photos couldn’t be previewed."
                        } else {
                            "Check the folder path and drive connection."
                        }
                        .to_owned(),
                    );
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn stale_selection_after_card_change() {
        let mut strip = Strip::default();
        let summary = |card| {
            serde_json::from_value(serde_json::json!({"card":card,"files":24,"frames":[]})).unwrap()
        };
        assert!(strip.apply_summary(summary("A")));
        strip.turn_page(PAGE);
        strip.sheet.tiles.push(("A.NEF".into(), None));
        strip.sheet.focus = Some(0);
        assert!(!strip.apply_summary(summary("B")));
        assert!(strip.sheet.tiles.is_empty() && strip.sheet.focus.is_none());
        assert_eq!(strip.sheet.offset, 0);
        assert!(strip.files.is_none() && strip.pending.is_none());
    }

    #[test]
    fn choices_survive_page_turns_and_navigation_but_not_a_changed_card() {
        let mut strip = Strip::default();
        let summary = |card: &str| {
            serde_json::from_value(serde_json::json!({"card":card,"files":4000,"frames":[]}))
                .unwrap()
        };
        strip.picks.scope = crate::selection::Scope::Selected;
        strip.picks.source("card");
        for page in 0..4 {
            strip.turn_page(page * PAGE);
            assert!(strip.apply_summary(summary("A")));
            for i in 0..PAGE {
                strip
                    .sheet
                    .tiles
                    .push((format!("{page}/image-{i}.jpg"), None));
            }
            strip.choose(9, false);
            strip.choose(0, true);
        }
        assert_eq!(strip.picks.len(), 40);
        strip.invalidate();
        assert!(strip.apply_summary(summary("A")));
        assert_eq!(strip.picks.len(), 40);
        assert!(strip.picks.contains("2/image-4.jpg"));
        assert!(!strip.picks.contains("3/image-10.jpg"));
        assert!(!strip.apply_summary(summary("B")));
        assert!(strip.picks.scope == crate::selection::Scope::Selected);
        assert_eq!(strip.picks.len(), 0);
        assert!(strip.picks.notice.is_some());
    }

    #[test]
    fn last_page_and_missing_previews_keep_their_positions() {
        let mut strip = Strip {
            files: Some(14),
            ..Default::default()
        };
        assert_eq!(strip.slots(true), PAGE);
        strip.turn_page(PAGE);
        assert_eq!(strip.slots(true), 2);
        strip.sheet.tiles.push(("damaged.jpg".into(), None));
        assert!(strip.tile(0, true).is_none());
        assert_eq!(strip.slots(true), 2);
        strip.turn_page(0);
        assert!(strip.sheet.tiles.is_empty());
        assert_eq!(strip.slots(true), PAGE);
    }

    #[test]
    fn sheet_keeps_positions_and_permits_early_previews() {
        let mut input = String::from("{\"found\":1}\n");
        let mut data = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut data)
            .encode_image(&image::RgbImage::new(32, 16))
            .unwrap();
        for i in 0..PAGE {
            let image = (i != 3).then(|| base64::encode(&data));
            input.push_str(&serde_json::json!({"tile":i.to_string(),"jpeg":image}).to_string());
            if i == 0 {
                input.push_str(r#"{"files":32,"frames":[]}"#);
            }
        }
        let n = Cell::new(0);
        read_stream(input.as_bytes(), &|event| match event {
            Event::Found(found) => assert_eq!(found, 1),
            Event::Tile(name, img) => {
                assert_eq!(name, n.get().to_string());
                assert_eq!(img.is_none(), n.get() == 3);
                n.set(n.get() + 1);
            }
            Event::Summary(s) => {
                assert_eq!(n.get(), 1);
                assert_eq!(s.files, 32);
            }
            _ => unreachable!(),
        })
        .unwrap();
        assert_eq!(n.get(), PAGE);
        input.push_str(r#"{"tile":"overflow","jpeg":null}"#);
        assert!(read_stream(input.as_bytes(), &|_| {}).is_err());
    }

    #[test]
    fn streams_counts_before_decoding_and_skips_corrupt_frames() {
        let mut data = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut data)
            .encode_image(&image::RgbImage::new(20, 10))
            .unwrap();
        let events = format!(
            "{{\"files\":2,\"frames\":[]}}\n{{\"filename\":\"bad.jpg\",\"image\":\"invalid\"}}\n{{\"filename\":\"valid.jpg\",\"image\":\"{}\"}}",
            base64::encode(data));
        let state = Cell::new(0);
        read_stream(events.as_bytes(), &|event| match event {
            Event::Summary(s) => {
                assert_eq!(s.files, 2);
                state.set(1);
            }
            Event::Photo(name, img) => {
                assert_eq!(state.get(), 1);
                assert_eq!(name, "valid.jpg");
                assert_eq!(img.size, [20, 10]);
                state.set(2);
            }
            _ => unreachable!(),
        })
        .unwrap();
        assert_eq!(state.get(), 2);
    }
}
