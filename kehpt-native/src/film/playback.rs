//! Stream a bounded draft from the bundled engine. The clock begins with the
//! first picture, so PNG verification and decoding don't eat into the shot.
mod sound;
use super::{egui, theme, Film, Preview, Tools};
use kehpt_render::playback::Picture;
use std::{
    io,
    process::{Child, Stdio},
    sync::mpsc::{sync_channel, Receiver, TryRecvError},
    time::{Duration, Instant},
};

struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) struct Player {
    _worker: Worker,
    _changes: Option<tempfile::TempDir>,
    feed: Feed,
    recording: Option<sound::Recording>,
    sound: Option<sound::Sound>,
}

struct Feed {
    pictures: Receiver<Picture>,
    until: u32,
    end: u32,
    clock: Option<Clock>,
    synced: bool,
}

struct Clock {
    origin: Instant,
    first: u32,
    fps: u32,
}

impl Clock {
    fn frame(&self, now: Instant) -> u32 {
        let n = now.duration_since(self.origin).as_nanos() * u128::from(self.fps) / 1_000_000_000;
        self.first.saturating_add(n.min(u32::MAX.into()) as u32)
    }

    fn deadline(&self, frame: u32) -> Instant {
        self.origin
            + Duration::from_nanos(
                (u64::from(frame - self.first) * 1_000_000_000).div_ceil(self.fps.into()),
            )
    }
}

impl Player {
    fn start(film: &Film, from: u32, end: u32, tools: &Tools) -> io::Result<Self> {
        let recording = if film.preview_sound && !film.audio.is_empty() {
            let (decoder, output) = tools.recording_tools()?;
            Some(sound::Recording {
                file: film.audio.clone().into(),
                decoder,
                output,
            })
        } else {
            None
        };
        let mut cmd = crate::engine()?;
        let frames = film
            .draft
            .as_ref()
            .map_or(film.frames, |draft| draft.frames());
        cmd.args([
            "film",
            "stream",
            &film.project,
            &from.to_string(),
            &end.to_string(),
            &frames.to_string(),
        ]);
        let changes = film
            .draft
            .as_ref()
            .map(|draft| draft.edits(&film.spans))
            .filter(|list| !list.is_empty())
            .map(|shots| film.changes_dir(&shots))
            .transpose()?;
        if let Some(dir) = &changes {
            cmd.arg("--changes").arg(dir.path().join("changes.json"));
        }
        let mut worker = Worker(cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?);
        let mut pipe = worker.0.stdout.take().unwrap();
        let (sender, pictures) = sync_channel(2);
        std::thread::Builder::new()
            .name("film-preview".into())
            .spawn(move || {
                let mut at = from;
                while at < end {
                    let Ok(pic) = Picture::read(&mut pipe, at, end) else {
                        break;
                    };
                    at = pic.until;
                    if sender.send(pic).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            _worker: worker,
            _changes: changes,
            feed: Feed {
                pictures,
                until: from,
                end,
                clock: None,
                synced: recording.is_some(),
            },
            recording,
            sound: None,
        })
    }

    fn tick(
        &mut self,
        ctx: &egui::Context,
        frame: &mut u32,
        preview: &mut Option<Preview>,
    ) -> Result<bool, &'static str> {
        let mut now = Instant::now();
        if let (Some(sound), Some(clock)) = (&mut self.sound, &self.feed.clock) {
            let Some(elapsed) = sound.elapsed(now)? else {
                ctx.request_repaint_after(Duration::from_millis(8));
                return Ok(true);
            };
            now = clock.origin + elapsed;
        }
        let playing = self.feed.tick(ctx, now, frame, preview)?;
        // Start sound only after the first picture has been decoded and shown.
        if let Some(clock) = &self.feed.clock {
            if let Some(recording) = self.recording.take() {
                self.sound = Some(recording.start(clock, self.feed.end)?);
                if let Some(p) = preview {
                    p.title = "Starting sound…".into();
                }
                ctx.request_repaint();
            }
        }
        Ok(playing)
    }
}

impl Feed {
    fn tick(
        &mut self,
        ctx: &egui::Context,
        now: Instant,
        frame: &mut u32,
        preview: &mut Option<Preview>,
    ) -> Result<bool, &'static str> {
        let label = if self.synced {
            "Preview with sound"
        } else {
            "Silent preview"
        };
        let mut due = self.clock.as_ref().map_or(self.until, |c| c.frame(now));
        if due >= self.until {
            if self.until == self.end {
                *frame = self.end - 1;
                if let Some(p) = preview {
                    p.title = format!("{label}   ·   Frame {frame}");
                }
                return Ok(false);
            }
            if self.synced
                && self.clock.as_ref().is_some_and(|clock| {
                    now.saturating_duration_since(clock.deadline(self.until))
                        > Duration::from_millis(250)
                })
            {
                return Err("Pictures fell behind the recording. Turn off preview sound or render this range.");
            }
            let mut picture = match self.pictures.try_recv() {
                Ok(pic) => pic,
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(8));
                    return Ok(true);
                }
                Err(TryRecvError::Disconnected) => {
                    return Err(
                        "Preview stopped. Check the project and its pictures, then try again.",
                    )
                }
            };
            // A slow refresh can span several picture changes. Keep audio
            // continuous and show the latest due picture in the bounded queue.
            if self.synced {
                for _ in 0..3 {
                    if due < picture.until {
                        break;
                    }
                    let Ok(newer) = self.pictures.try_recv() else {
                        break;
                    };
                    picture = newer;
                }
            }
            let clock = self.clock.get_or_insert(Clock {
                origin: now,
                first: self.until,
                fps: picture.fps,
            });
            // Don't race through a sequence of shots to catch up after a slow
            // disk read or a hidden window.
            if !self.synced
                && now.saturating_duration_since(clock.deadline(self.until))
                    > Duration::from_millis(100)
            {
                clock.origin = now;
                clock.first = self.until;
                due = self.until;
            }
            self.until = picture.until;
            let image = egui::ColorImage::from_rgb(picture.size.map(|v| v as usize), &picture.rgb);
            if let Some(old) = preview {
                old.texture.set(image, Default::default());
                old.samples.clear();
            } else {
                *preview = Some(Preview {
                    texture: ctx.load_texture("Film draft", image, Default::default()),
                    title: String::new(),
                    samples: Vec::new(),
                    columns: 1,
                });
            }
        }
        *frame = due.min(self.until - 1);
        if let Some(p) = preview {
            p.title = format!("{label}   ·   Frame {frame}");
        }
        let next = self.clock.as_ref().unwrap().deadline(*frame + 1);
        ctx.request_repaint_after(next.saturating_duration_since(now));
        Ok(true)
    }
}

fn play_shortcut(ui: &egui::Ui) -> bool {
    ui.is_enabled()
        && !ui.ctx().wants_keyboard_input()
        && ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(event,
            egui::Event::Key {key: egui::Key::Space, pressed: true, repeat: false, modifiers, ..}
            if modifiers.is_none())
            })
        })
}

impl Film {
    pub fn update_playback(&mut self, ctx: &egui::Context, visible: bool) {
        if !visible {
            self.player = None;
            return;
        }
        if let Some(player) = &mut self.player {
            let frame = self
                .draft
                .as_mut()
                .map_or(&mut self.frame, |draft| &mut draft.cursor);
            match player.tick(ctx, frame, &mut self.preview) {
                Ok(true) => (),
                Ok(false) => self.player = None,
                Err(message) => {
                    self.player = None;
                    if let Some(p) = &mut self.preview {
                        p.title = format!("Preview stopped   ·   Frame {frame}");
                    }
                    self.warning = message.into();
                }
            }
        }
    }

    fn play_range(&self) -> (u32, u32) {
        if let Some(draft) = &self.draft {
            return draft.play_range();
        }
        let (first, last) = self.range.unwrap_or((0, self.frames - 1));
        let from = if (first..last).contains(&self.frame) {
            self.frame
        } else {
            first
        };
        (from, last + 1)
    }

    pub(super) fn transport(&mut self, ui: &mut egui::Ui, tools: &Tools) {
        if !self.audio.is_empty()
            && theme::check(ui, &mut self.preview_sound, "Preview sound").changed()
        {
            self.player = None;
            self.warning.clear();
        }
        let caption = if self.player.is_some() {
            "Pause"
        } else if self.draft.is_some() {
            "Play Draft"
        } else {
            "Play"
        };
        if ui
            .button(caption)
            .on_hover_text("Play or pause the film (Space)")
            .clicked()
            || play_shortcut(ui)
        {
            if self.player.is_some() {
                self.player = None;
            } else {
                let (from, end) = self.play_range();
                match Player::start(self, from, end, tools) {
                    Ok(player) => {
                        self.warning.clear();
                        self.preview = None;
                        if let Some(draft) = &mut self.draft {
                            draft.cursor = from;
                        } else {
                            self.frame = from;
                        }
                        self.player = Some(player);
                        ui.ctx().request_repaint();
                    }
                    Err(e) => self.warning = format!("Couldn’t start the film preview. {e}"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_toggles_once_and_respects_disabled_controls() {
        for (width, light) in [(340., true), (950., false)] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            crate::theme::appearance(&ctx, !light);
            for repeat in [false, true] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 280.),
                    )),
                    events: vec![egui::Event::Key {
                        key: egui::Key::Space,
                        physical_key: None,
                        pressed: true,
                        repeat,
                        modifiers: Default::default(),
                    }],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(play_shortcut(ui), !repeat);
                        ui.disable();
                        assert!(!play_shortcut(ui));
                        let available = ui.available_width();
                        let mut film = Film {
                            frames: 1,
                            ..Default::default()
                        };
                        ui.horizontal_wrapped(|ui| film.transport(ui, &Tools::default()));
                        assert!(ui.min_rect().width() <= available + 1.);
                        assert!(film.player.is_none() && film.warning.is_empty());
                    });
                });
            }
        }
    }

    #[test]
    fn start_in_range_resume_or_replay_at_end() {
        let mut film = Film {
            frames: 40,
            range: Some((12, 19)),
            ..Default::default()
        };
        for (at, from) in [(0, 12), (12, 12), (16, 16), (19, 12), (30, 12)] {
            film.frame = at;
            assert_eq!(film.play_range(), (from, 20));
        }
        film.range = Some((39, 39));
        assert_eq!(film.play_range(), (39, 40));
    }

    fn picture(until: u32) -> Picture {
        Picture {
            size: [2, 1],
            fps: 24,
            until,
            rgb: vec![255; 6],
        }
    }

    #[test]
    fn sound_catches_up_to_the_current_frame_and_stops_on_a_long_stall() {
        let ctx = egui::Context::default();
        let (tx, pictures) = sync_channel(4);
        let mut feed = Feed {
            pictures,
            until: 8,
            end: 24,
            clock: None,
            synced: true,
        };
        for end in 9..=12 {
            tx.send(picture(end)).unwrap();
        }
        let mut frame = 8;
        let mut preview = None;
        let now = Instant::now();
        assert!(feed.tick(&ctx, now, &mut frame, &mut preview).unwrap());
        assert!(feed
            .tick(
                &ctx,
                now + Duration::from_millis(130),
                &mut frame,
                &mut preview
            )
            .unwrap());
        assert_eq!(frame, 11);
        assert!(preview
            .as_ref()
            .unwrap()
            .title
            .starts_with("Preview with sound"));
        assert!(feed
            .tick(
                &ctx,
                now + Duration::from_millis(500),
                &mut frame,
                &mut preview
            )
            .unwrap_err()
            .contains("behind"));
    }

    #[test]
    fn first_picture_starts_clock_and_last_frame_gets_full_duration() {
        let ctx = egui::Context::default();
        let (tx, pictures) = sync_channel(2);
        let mut feed = Feed {
            pictures,
            until: 8,
            end: 12,
            clock: None,
            synced: false,
        };
        let mut frame = 8;
        let mut preview = None;
        let now = Instant::now();
        assert!(feed.tick(&ctx, now, &mut frame, &mut preview).unwrap());
        assert!(preview.is_none());
        tx.send(picture(11)).unwrap();
        tx.send(picture(12)).unwrap();
        drop(tx);
        for (ms, expected, playing) in [
            (0, 8, true),
            (41, 8, true),
            (42, 9, true),
            (84, 10, true),
            (125, 11, true),
            (166, 11, true),
            (167, 11, false),
        ] {
            let at = now + Duration::from_millis(500 + ms);
            assert_eq!(
                feed.tick(&ctx, at, &mut frame, &mut preview).unwrap(),
                playing
            );
            assert_eq!(frame, expected);
            assert!(preview
                .as_ref()
                .unwrap()
                .title
                .ends_with(&frame.to_string()));
        }
    }

    #[test]
    fn a_stall_holds_the_next_shot_and_truncated_streams_stop() {
        let ctx = egui::Context::default();
        let (tx, pictures) = sync_channel(2);
        let mut feed = Feed {
            pictures,
            until: 0,
            end: 20,
            clock: None,
            synced: false,
        };
        let mut frame = 0;
        let mut preview = None;
        let now = Instant::now();
        tx.send(picture(4)).unwrap();
        tx.send(picture(8)).unwrap();
        drop(tx);
        for (secs, expected) in [(0, 0), (2, 4)] {
            let at = now + Duration::from_secs(secs);
            assert!(feed.tick(&ctx, at, &mut frame, &mut preview).unwrap());
            assert_eq!(frame, expected);
        }
        assert!(feed
            .tick(&ctx, now + Duration::from_secs(3), &mut frame, &mut preview)
            .is_err());
    }

    #[test]
    fn clock_keeps_exact_frame_boundaries_for_an_hour() {
        for fps in [1, 24, 25, 30, 60] {
            let clock = Clock {
                origin: Instant::now(),
                first: 0,
                fps,
            };
            let end = 3600 * fps;
            assert_eq!(
                clock.frame(clock.deadline(end) - Duration::from_nanos(1)),
                end - 1
            );
            assert_eq!(clock.frame(clock.deadline(end)), end);
        }
    }
}
