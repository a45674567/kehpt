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
    files: usize,
    bytes: Option<u64>,
    clip: Option<String>,
    #[serde(default)]
    pairs: usize,
    kept: Option<usize>,
    #[serde(default)]
    drives: Vec<Drive>,
    frames: Vec<Cached>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Record {
    Summary(Summary),
    Preview { filename: String, image: String },
}

enum Event {
    Summary(Summary),
    Photo(String, ColorImage),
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
    let mut records = serde_json::Deserializer::from_reader(stream).into_iter::<Record>();
    let Some(Record::Summary(mut summary)) = records.next().transpose()? else {
        return Err(io::Error::other("Missing folder summary"));
    };
    let frames = std::mem::take(&mut summary.frames);
    send(Event::Summary(summary));
    for frame in frames.iter().take(6) {
        if let Some(img) = cached(Path::new(&frame.preview_path)) {
            send(Event::Photo(frame.filename.clone(), img));
        }
    }
    for record in records.take(6) {
        if let Record::Preview { filename, image } = record? {
            if let Some(img) = base64::decode(image)
                .ok()
                .and_then(|bytes| thumbnail(&bytes))
            {
                send(Event::Photo(filename, img));
            }
        }
    }
    Ok(())
}

type Active = Arc<Mutex<Option<Child>>>;

fn load(mode: Mode, path: &str, active: Active, send: &impl Fn(Event)) -> io::Result<()> {
    let mut cmd = engine()?;
    match mode {
        Mode::Library => cmd.args(["library", "overview"]),
        Mode::Video => cmd.args(["clip-overview", "--", path]),
        Mode::Source => cmd.args(["overview", "--source", "--", path]),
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
    fn start(ctx: Context, mode: Mode, path: String) -> Self {
        let (tx, rx) = mpsc::channel();
        let active = Active::default();
        let worker = active.clone();
        std::thread::spawn(move || {
            let send = |event| {
                if tx.send(event).is_ok() {
                    ctx.request_repaint();
                }
            };
            let result = load(mode, &path, worker, &send);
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

#[derive(Default)]
pub struct Strip {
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
    pub error: Option<String>,
}

impl Strip {
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    pub fn available(&self) -> bool {
        !self.frames.is_empty()
    }

    pub fn loading(&self) -> bool {
        self.scheduled.is_some() || self.pending.is_some()
    }

    pub fn update(&mut self, ctx: &Context, path: &str, mode: Mode) {
        let path = if mode == Mode::Library {
            ""
        } else {
            path.trim()
        };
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
            self.pending = Some(Pending::start(ctx.clone(), mode, self.path.clone()));
        }
        while let Some(task) = &self.pending {
            match task.rx.try_recv() {
                Ok(Event::Summary(summary)) => {
                    self.files = Some(summary.files);
                    self.bytes = summary.bytes;
                    self.clip = summary.clip;
                    self.kept = summary.kept;
                    self.pairs = summary.pairs;
                    self.drives = summary.drives;
                }
                Ok(Event::Photo(name, img)) => {
                    let texture =
                        ctx.load_texture("Photo preview", img, egui::TextureOptions::LINEAR);
                    self.frames.push((name, texture));
                }
                Ok(Event::Finished(true)) => self.pending = None,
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
            Event::Finished(_) => unreachable!(),
        })
        .unwrap();
        assert_eq!(state.get(), 2);
    }
}
