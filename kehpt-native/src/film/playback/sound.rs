//! Only an explicitly selected recording can feed FFmpeg. FFplay receives a
//! stereo WAV pipe, never a filename, project or playlist. Its audio clock
//! drives the picture preview, including after a seek into a recording.
use super::{Clock, Duration, Instant, Worker};
use std::{
    io::{self, BufReader, Read},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

type Position = Arc<Mutex<Option<(Instant, Duration)>>>;

pub(super) struct Recording {
    pub file: PathBuf,
    pub decoder: Command,
    pub output: Command,
}

pub(super) struct Sound {
    output: Worker,
    decoder: Worker,
    started: Instant,
    position: Position,
    elapsed: Duration,
}

const FAILED: &str = "Couldn’t play the recording. Check the file, sound device and Film tools, or turn off preview sound.";

impl Recording {
    fn configure(&mut self, clock: &Clock, end: u32) -> io::Result<()> {
        self.decoder.args(["-v", "error", "-nostdin"]);
        let filter = kehpt_render::playback::recording(
            &mut self.decoder,
            &self.file,
            clock.first,
            end,
            clock.fps,
        )?;
        // FFplay can exit with the last device buffer still pending. Supply
        // silence beyond the cut and stop the player at the actual end frame.
        self.decoder
            .args([
                "-map",
                "0:a:0",
                "-af",
                &format!("{filter},apad=pad_len=24000"),
                "-ac",
                "2",
                "-c:a",
                "pcm_s16le",
                "-map_metadata",
                "-1",
                "-f",
                "wav",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        self.output
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-stats",
                "-nodisp",
                "-autoexit",
                "-protocol_whitelist",
                "pipe",
                "-f",
                "wav",
                "-i",
                "pipe:0",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        Ok(())
    }

    pub(super) fn start(mut self, clock: &Clock, end: u32) -> Result<Sound, &'static str> {
        self.configure(clock, end)
            .map_err(|_| "Choose a local recording before playing sound.")?;
        let mut decoder = Worker(
            self.decoder
                .spawn()
                .map_err(|_| "Choose FFmpeg in Film tools or turn off preview sound.")?,
        );
        let pipe = decoder.0.stdout.take().unwrap();
        let mut output = Worker(
            self.output
                .stdin(pipe)
                .spawn()
                .map_err(|_| "Choose FFplay in Film tools or turn off preview sound.")?,
        );
        let status = output.0.stderr.take().unwrap();
        let position = Position::default();
        let latest = position.clone();
        std::thread::Builder::new()
            .name("recording-clock".into())
            .spawn(move || {
                read_status(status, latest);
            })
            .map_err(|_| FAILED)?;
        Ok(Sound {
            output,
            decoder,
            started: Instant::now(),
            position,
            elapsed: Duration::ZERO,
        })
    }
}

fn timestamp(line: &[u8]) -> Option<Duration> {
    let mut parts = std::str::from_utf8(line).ok()?.split_ascii_whitespace();
    let seconds = parts.next()?.parse::<f64>().ok()?;
    if parts.next()? != "M-A:" || !(0.0..=3601.0).contains(&seconds) {
        return None;
    }
    Some(Duration::from_secs_f64(seconds))
}

fn read_status(status: impl Read, position: Position) {
    let mut line = Vec::with_capacity(256);
    for byte in BufReader::new(status).bytes().map_while(Result::ok) {
        if matches!(byte, b'\r' | b'\n') {
            if let Some(value) = timestamp(&line) {
                if let Ok(mut last) = position.lock() {
                    *last = Some((Instant::now(), value));
                }
            }
            line.clear();
        } else if line.len() < 256 {
            line.push(byte);
        }
    }
}

impl Sound {
    pub(super) fn elapsed(&mut self, now: Instant) -> Result<Option<Duration>, &'static str> {
        if self
            .decoder
            .0
            .try_wait()
            .map_err(|_| FAILED)?
            .is_some_and(|s| !s.success())
            || self.output.0.try_wait().map_err(|_| FAILED)?.is_some()
        {
            return Err(FAILED);
        }
        let Some((updated, elapsed)) = *self.position.lock().map_err(|_| FAILED)? else {
            return if now.saturating_duration_since(self.started) > Duration::from_secs(8) {
                Err(FAILED)
            } else {
                Ok(None)
            };
        };
        let age = now.saturating_duration_since(updated);
        if age > Duration::from_secs(1) {
            return Err(FAILED);
        }
        // Interpolate between FFplay's roughly 30 ms updates, without ever
        // running far ahead of a stalled device or moving backwards.
        self.elapsed = self
            .elapsed
            .max(elapsed + age.min(Duration::from_millis(60)));
        Ok(Some(self.elapsed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bounded_audio_positions_drive_the_clock() {
        for line in [
            "nan M-A: 0.00",
            "inf M-A:",
            "1.25 error",
            "-0.1 M-A:",
            "3602 M-A:",
        ] {
            assert!(timestamp(line.as_bytes()).is_none());
        }
        let position = Position::default();
        read_status(
            &b"nan M-A: 0\r  0.03 M-A: 0.0\r\n  1.25 M-A: 0\r"[..],
            position.clone(),
        );
        assert_eq!(
            position.lock().unwrap().unwrap().1,
            Duration::from_millis(1250)
        );
    }

    #[test]
    fn unsafe_recording_inputs_are_refused_before_spawning() {
        let mut decoder = Command::new("ffmpeg");
        for path in [
            "https://example.invalid/test.wav",
            "pipe:0",
            "../recording.wav",
        ] {
            assert!(kehpt_render::playback::recording(
                &mut decoder,
                std::path::Path::new(path),
                0,
                25,
                "25".parse().unwrap()
            )
            .is_err());
        }
        assert_eq!(decoder.get_args().count(), 0);
    }

    #[test]
    #[ignore = "requires FFmpeg and FFplay with SDL dummy audio"]
    fn preview_seeks_the_recording_and_plays_through_the_last_frame() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("marker.wav");
        // One stereo impulse at 500 ms, followed by silence to 750 ms.
        let mut wav = Vec::new();
        let bytes = 36000_u32 * 4;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        for v in [16u32, 0x00020001, 48000, 192000, 0x00100004] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);
        wav[44 + 24000 * 4..44 + 24001 * 4].copy_from_slice(&[0, 64, 0, 64]);
        std::fs::write(&file, wav).unwrap();
        let make = || {
            let mut output = Command::new("ffplay");
            output.env("SDL_AUDIODRIVER", "dummy");
            Recording {
                file: file.clone(),
                decoder: Command::new("ffmpeg"),
                output,
            }
        };
        let clock = Clock {
            origin: Instant::now(),
            first: 10,
            fps: "25".parse().unwrap(),
        };
        let mut recording = make();
        recording.configure(&clock, 25).unwrap();
        let out = recording.decoder.output().unwrap();
        assert!(out.status.success());
        let data = out.stdout.windows(4).position(|b| b == b"data").unwrap() + 8;
        let pcm = &out.stdout[data..];
        // 600 ms selected, then 500 ms of silence for the device buffer.
        assert_eq!(pcm.len(), (28800 + 24000) * 4);
        let mut expected = vec![0; pcm.len()];
        expected[4800 * 4..4801 * 4].copy_from_slice(&[0, 64, 0, 64]);
        assert!(pcm == expected);
        let mut sound = make().start(&clock, 25).unwrap();
        let mut last = Duration::ZERO;
        let mut reports = 0;
        while last < Duration::from_millis(600) {
            assert!(sound.started.elapsed() < Duration::from_secs(10));
            if let Some(t) = sound.elapsed(Instant::now()).unwrap() {
                assert!(t >= last);
                last = t;
                reports += 1;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(reports > 1);
        assert_eq!(clock.frame(clock.origin + Duration::from_millis(599)), 24);
        assert!(clock.frame(clock.origin + last) >= 25);
    }
}
