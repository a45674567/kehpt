//! Optional tools are selected by the operator for this desktop session.
//! Never load executable paths from a catalogue, shoot or sidecar.
use super::{action, engine, Ui};
use std::{io, path::PathBuf, process::Command};

#[derive(Clone, Default)]
pub struct Tools {
    onnx: Option<PathBuf>,
    whisper: Option<PathBuf>,
    ffmpeg: Option<PathBuf>,
    probe: Option<PathBuf>,
}

impl Tools {
    pub fn choose_onnx(&mut self, ui: &mut Ui) {
        picker(ui, "ONNX Runtime library", &mut self.onnx);
    }
    pub fn command(&self, args: &[String]) -> io::Result<Command> {
        let mut cmd = engine()?;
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
        if args.first().is_some_and(|name| name == "review") {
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
    language: String,
    photos: usize,
    clips: usize,
    all: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            tools: Tools::default(),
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
    fn panel(&mut self, ui: &mut Ui, drive: &str) -> Option<Vec<String>> {
        let mut job = None;
        ui.label("Search runs locally. Download buttons use curl to fetch missing models from Hugging Face and verify their checksums. Your media stays on this computer.");
        ui.horizontal_wrapped(|ui| {
            for (name, flag) in [
                ("Download CLIP · about 149 MiB", "--search"),
                ("Download Whisper Tiny · about 75 MiB", "--speech"),
            ] {
                if ui.button(name).clicked() {
                    job = Some(vec!["setup".into(), flag.into(), "--library-only".into()]);
                }
            }
        });
        ui.add_space(6.);
        ui.label(
            "Choose trusted tools for this session. Skip tools already configured on your system.",
        );
        self.tools.choose_onnx(ui);
        picker(ui, "whisper-cli", &mut self.tools.whisper);
        picker(ui, "FFmpeg", &mut self.tools.ffmpeg);
        picker(ui, "FFprobe", &mut self.tools.probe);
        ui.separator();
        let ready = !drive.trim().is_empty();
        if !ready {
            ui.label("Enter the name of a scanned drive above.");
        }
        ui.checkbox(&mut self.all, "Process all remaining files on this drive");
        ui.weak("Each batch skips finished work. Large jobs can take hours. Keep Kehpt open until the batch finishes.");
        ui.horizontal_wrapped(|ui| {
            if !self.all {
                ui.label("Previews");
                ui.add(eframe::egui::DragValue::new(&mut self.photos).range(1..=10000));
            }
            if action(ui, "Index photo previews", ready, false) {
                job = Some(self.arguments(drive, false));
            }
        });
        ui.weak("CLIP uses ONNX Runtime and cached photos or video frames. Search by description in Browse library.");
        ui.separator();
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
        ui.horizontal_wrapped(|ui| {
            if !self.all {
                ui.label("Clips");
                ui.add(eframe::egui::DragValue::new(&mut self.clips).range(1..=1000));
            }
            if action(ui, "Transcribe recordings", ready && valid, false) {
                job = Some(self.arguments(drive, true));
            }
        });
        ui.weak("Connect the drive. Whisper needs whisper-cli and FFmpeg. Transcripts stay in the local catalogue. Changing language replaces prior transcripts as clips finish.");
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
        for (name, expected) in [
            ("cull", false),
            ("setup", false),
            ("review", true),
            ("library", true),
            ("video", true),
        ] {
            let cmd = tools.command(&[name.into()]).unwrap();
            assert_eq!(cmd.get_envs().any(|(k, _)| k == "ORT_DYLIB_PATH"), expected);
        }
    }
}
