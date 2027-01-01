//! Optional tools are selected by the operator for this desktop session.
//! Never load executable paths from a catalogue, shoot or sidecar.
use super::{action, engine, Ui};
use std::{io, path::PathBuf, process::Command};

#[derive(Clone, Default)]
pub struct Tools {
    onnx: Option<PathBuf>,
    whisper: Option<PathBuf>,
    ffmpeg: Option<PathBuf>,
    ffplay: Option<PathBuf>,
    probe: Option<PathBuf>,
    bloodshot: Option<PathBuf>,
}

impl Tools {
    pub fn film(&mut self, ui: &mut Ui) {
        picker(ui, "FFmpeg", &mut self.ffmpeg);
        picker(ui, "FFplay", &mut self.ffplay);
        picker(ui, "Bloodshot CLI", &mut self.bloodshot);
    }
    pub fn recording_tools(&self) -> io::Result<(Command, Command)> {
        fn tool(selected: &Option<PathBuf>, key: &str, default: &str) -> io::Result<Command> {
            let path = selected
                .clone()
                .or_else(|| std::env::var_os(key).map(PathBuf::from));
            if path
                .as_ref()
                .is_some_and(|p| !p.is_absolute() || !p.is_file())
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Choose a trusted absolute path for {default}"),
                ));
            }
            #[cfg_attr(not(windows), allow(unused_mut))]
            let mut cmd = Command::new(path.unwrap_or_else(|| default.into()));
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            Ok(cmd)
        }
        Ok((
            tool(&self.ffmpeg, "KEHPT_FFMPEG", "ffmpeg")?,
            tool(&self.ffplay, "KEHPT_FFPLAY", "ffplay")?,
        ))
    }

    pub fn choose_onnx(&mut self, ui: &mut Ui) {
        picker(ui, "ONNX Runtime library", &mut self.onnx);
    }
    pub fn command(&self, args: &[String]) -> io::Result<Command> {
        let mut cmd = engine()?;
        if args.first().is_some_and(|arg| arg == "film") {
            if let Some(path) = &self.bloodshot {
                cmd.env("KEHPT_BLOODSHOT", path);
            }
            if let Some(path) = &self.ffmpeg {
                cmd.env("KEHPT_FFMPEG", path);
            }
        }
        if matches!(args.first().map(String::as_str), Some("library" | "video")) {
            for (key, file) in [
                ("ORT_DYLIB_PATH", &self.onnx),
                ("KEHPT_WHISPER", &self.whisper),
                ("KEHPT_FFMPEG", &self.ffmpeg),
                ("KEHPT_FFPROBE", &self.probe),
            ] {
                if let Some(path) = file {
                    cmd.env(key, path);
                }
            }
        }
        if matches!(args.first().map(String::as_str), Some("review" | "studio"))
            || matches!(args, [command,action,..] if command=="project" && action=="mask")
        {
            if let Some(path) = &self.onnx {
                cmd.env("ORT_DYLIB_PATH", path);
            }
        }
        Ok(cmd)
    }
}

fn picker(ui: &mut Ui, name: &str, slot: &mut Option<PathBuf>) {
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("Choose {name}…")).clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_title(format!("Choose a trusted {name} file"))
                .pick_file()
            {
                *slot = Some(path);
            }
        }
        if let Some(path) = slot {
            ui.label(path.file_name().unwrap_or_default().to_string_lossy())
                .on_hover_text(path.display().to_string());
            if ui.small_button("Clear").clicked() {
                *slot = None;
            }
        }
    });
}

pub struct Search {
    pub tools: Tools,
    check: Option<std::sync::mpsc::Receiver<Option<serde_json::Value>>>,
    status: Option<serde_json::Value>,
    language: String,
    photos: usize,
    clips: usize,
    all: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            tools: Tools::default(),
            check: None,
            status: None,
            language: String::new(),
            photos: 250,
            clips: 10,
            all: false,
        }
    }
}

impl Search {
    fn arguments(&self, drive: &str, speech: bool) -> Vec<String> {
        let mut args = vec![
            "library".into(),
            if speech { "transcribe" } else { "index-photos" }.into(),
        ];
        if !self.all {
            args.extend([
                "--batch-size".into(),
                (if speech { self.clips } else { self.photos }).to_string(),
            ]);
        }
        if speech {
            let lang = self.language.trim().to_ascii_lowercase();
            if !lang.is_empty() && lang != "auto" {
                args.extend(["--language".into(), lang]);
            }
            args.extend(["--".into(), drive.into()]);
        } else {
            args.push(format!("--drive={drive}"));
        }
        args
    }

    pub fn controls(&mut self, ui: &mut Ui, drive: &str) -> Option<Vec<String>> {
        let mut job = None;
        ui.collapsing("Photo and speech search · optional", |ui| {
            job = self.panel(ui, drive);
        });
        job
    }
    // Verification reads large model files. Keep it off the paint thread and
    // never start a download until the photographer chooses one.
    fn check_models(&mut self, ui: &mut Ui) {
        if self.check.is_none() && self.status.is_none() && ui.is_enabled() {
            let (tx, rx) = std::sync::mpsc::channel();
            self.check = Some(rx);
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = engine()
                    .and_then(|mut command| command.args(["library", "model-status"]).output())
                    .ok()
                    .filter(|output| output.status.success())
                    .and_then(|output| serde_json::from_slice(&output.stdout).ok());
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if let Some(rx) = &self.check {
            self.status = match rx.try_recv() {
                Ok(result) => Some(result.unwrap_or_default()),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(serde_json::Value::Null),
            };
            if self.status.is_some() {
                self.check = None;
            }
        }
    }
    fn panel(&mut self, ui: &mut Ui, drive: &str) -> Option<Vec<String>> {
        use super::{label, note};
        let mut job = None;
        self.check_models(ui);
        let status = self.status.clone().unwrap_or_default();
        let photo = status["photo"] == true;
        let speech = status["speech"] == true;
        let runtime = self.tools.onnx.is_some() || status["runtime"] == true;
        label(ui, "Local models");
        note(ui,"Downloads come from Hugging Face via curl. Kehpt verifies each model before use. Your media stays here.");
        ui.horizontal_wrapped(|ui| {
            if self.check.is_some() {
                ui.spinner();
                ui.label("Checking installed files…");
            } else {
                if status.is_null() {
                    ui.label("Couldn’t check installed files.");
                }
                if ui.small_button("Check again").clicked() {
                    self.status = None;
                }
            }
        });
        if self.check.is_none() {
            for (ready, name, size, flag) in [
                (photo, "CLIP", "149 MiB", "--search"),
                (speech, "Whisper Tiny", "75 MiB", "--speech"),
            ] {
                if ready {
                    ui.label(format!("{name}   ·   Verified"));
                } else if action(ui, &format!("Download {name}   ·   {size}"), true, false) {
                    self.status = None;
                    job = Some(vec!["setup".into(), flag.into(), "--library-only".into()]);
                }
            }
        }
        ui.separator();
        let ready = !drive.trim().is_empty();
        if !ready {
            note(ui, "Enter the catalogue name of a scanned source above.");
        }
        crate::theme::check(
            ui,
            &mut self.all,
            "Process all remaining files on this drive",
        );
        note(
            ui,
            "Batches skip completed work. Large drives can take hours.",
        );
        ui.separator();
        label(ui, "Photo content");
        note(ui,"Find images by description, combine a reference with words or review suggested keywords.");
        self.tools.choose_onnx(ui);
        if !runtime {
            note(
                ui,
                "Select a trusted ONNX Runtime library for this session to use CLIP.",
            );
        } else if self.tools.onnx.is_none() {
            note(ui, "ONNX Runtime path configured on this computer.");
        }
        if !photo && self.check.is_none() {
            note(ui, "Download CLIP above to index previews.");
        }
        ui.horizontal_wrapped(|ui| {
            if !self.all {
                ui.label("Previews");
                ui.add(eframe::egui::DragValue::new(&mut self.photos).range(1..=10000));
            }
            if action(ui, "Index photo previews", ready && runtime && photo, false) {
                job = Some(self.arguments(drive, false));
            }
        });
        ui.collapsing("Older photo indexes",|ui|{
            note(ui,"Halve the size of stored vectors without reading the originals. Earlier releases will need to index these photos again.");
            if action(ui,"Compact existing index",ready,false){
                let mut args=self.arguments(drive,false);
                args.push("--compact".into());
                job=Some(args);
            }
        });
        ui.separator();
        label(ui, "Speech");
        note(ui,"Connect the source and choose trusted tools for this session. Skip tools already on your system path.");
        picker(ui, "whisper-cli", &mut self.tools.whisper);
        picker(ui, "FFmpeg", &mut self.tools.ffmpeg);
        picker(ui, "FFprobe", &mut self.tools.probe);
        ui.horizontal_wrapped(|ui| {
            ui.label("Spoken language");
            ui.add(
                eframe::egui::TextEdit::singleline(&mut self.language)
                    .desired_width(76.)
                    .hint_text("Auto")
                    .char_limit(4),
            );
            ui.weak("Use a language code such as en or fr.");
        });
        let lang = self.language.trim();
        let valid = lang.is_empty()
            || ((2..=4).contains(&lang.len()) && lang.bytes().all(|c| c.is_ascii_alphabetic()));
        if !speech && self.check.is_none() {
            note(ui, "Download Whisper Tiny above to transcribe clips.");
        }
        ui.horizontal_wrapped(|ui| {
            if !self.all {
                ui.label("Clips");
                ui.add(eframe::egui::DragValue::new(&mut self.clips).range(1..=1000));
            }
            if action(ui, "Transcribe recordings", ready && speech && valid, false) {
                job = Some(self.arguments(drive, true));
            }
        });
        note(ui,"Whisper needs whisper-cli and FFmpeg. Changing language replaces previous transcripts as clips finish.");
        job
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batches_and_languages_are_scoped_to_one_drive() {
        let mut search = Search::default();
        assert_eq!(
            search.arguments("Client A", false),
            [
                "library",
                "index-photos",
                "--batch-size",
                "250",
                "--drive=Client A"
            ]
        );
        assert_eq!(
            search.arguments("--force", true),
            [
                "library",
                "transcribe",
                "--batch-size",
                "10",
                "--",
                "--force"
            ]
        );
        search.language = "EN".into();
        search.all = true;
        assert_eq!(
            search.arguments("Events", true),
            ["library", "transcribe", "--language", "en", "--", "Events"]
        );
        search.language = "Auto".into();
        assert_eq!(
            search.arguments("Events", true),
            ["library", "transcribe", "--", "Events"]
        );
    }
    #[test]
    fn picker_paths_are_scoped_to_consumers() {
        let tools = Tools {
            onnx: Some(std::env::current_exe().unwrap()),
            ..Default::default()
        };
        for (sub, expected) in [("mask", true), ("preview", false), ("deliver", false)] {
            let cmd = tools.command(&["project".into(), sub.into()]).unwrap();
            assert_eq!(cmd.get_envs().any(|(k, _)| k == "ORT_DYLIB_PATH"), expected);
        }
        for (name, expected) in [
            ("cull", false),
            ("setup", false),
            ("review", true),
            ("studio", true),
            ("library", true),
            ("video", true),
        ] {
            let cmd = tools.command(&[name.into()]).unwrap();
            assert_eq!(cmd.get_envs().any(|(k, _)| k == "ORT_DYLIB_PATH"), expected);
        }
    }
}
