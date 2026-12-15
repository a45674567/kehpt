//! Keep one live status, even if the engine outpaces the screen.
use crate::{
    canvas::count,
    horizon::{bold, MINT, PANEL, PAPER, SUB},
};
use eframe::egui;
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader},
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Deserialize, Default, Clone)]
struct Update {
    stage: String,
    done: u64,
    total: u64,
    bytes: u64,
}

// Only Studio supports cooperative cancellation. Keep the sentinel private
// and alive until both the command and its progress display have finished.
#[derive(Default)]
struct Cancel {
    directory: Option<tempfile::TempDir>,
    requested: bool,
    failed: bool,
}

impl Cancel {
    fn prepare(&mut self, cmd: &mut Command) -> std::io::Result<()> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("kehpt-studio-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir()?;
        cmd.env("KEHPT_STUDIO_CANCEL", directory.path().join("stop"));
        self.directory = Some(directory);
        Ok(())
    }

    fn request(&mut self) {
        if let Some(folder) = &self.directory {
            self.requested = std::fs::File::create_new(folder.path().join("stop")).is_ok();
            self.failed = !self.requested;
        }
    }
}

#[derive(Clone)]
pub struct Progress {
    state: Arc<Mutex<Update>>,
    started: Instant,
    title: &'static str,
    mounted: bool,
    cancel: Option<Arc<Mutex<Cancel>>>,
}

impl Progress {
    pub fn new(args: &[String]) -> Self {
        let command = args.first().map_or("", String::as_str);
        let sub = args.get(1).map_or("", String::as_str);
        let check = args.iter().any(|a| a == "--dry-run");
        let title = match (command, sub) {
            ("import", _) if check => "Checking import",
            ("import", _) => "Importing photos",
            ("verify-import", _) => "Verifying import",
            ("cull", _) => "Scoring photos and choosing keepers",
            ("export", _) => "Writing ratings and selections",
            ("verify", _) => "Verifying originals",
            ("relink", _) | ("library", "relink") if check => "Checking new location",
            ("relink", _) | ("library", "relink") => "Reconnecting files",
            ("library", "scan") => "Scanning media",
            ("library", "index-photos") => "Indexing photos",
            ("library", "index-videos") => "Indexing video frames",
            ("library", "transcribe") => "Speech search",
            ("library", "faces") => "Finding faces",
            ("setup", _) => "Downloading and verifying models",
            ("taste", _) => "Learning project preferences",
            ("learn-style", _) => "Learning colour adjustments",
            ("evaluate-style", _) => "Comparing colour adjustments",
            ("gallery", _) => "Building proof gallery",
            ("copy-picks", _) => "Copying selected originals",
            ("develop", _) => "Rendering selected photos",
            ("video", _) => "Rendering review video",
            ("quote", _) => "Preparing quote",
            ("studio", _) if args.iter().any(|arg| arg == "--preview") => {
                "Preparing Studio preview"
            }
            ("studio", "panorama") => "Stitching panorama",
            ("studio", "focus") => "Combining focus frames",
            ("studio", "hdr" | "fusion") => "Merging exposures",
            ("studio", _) => "Rendering Studio image",
            _ => "Processing media",
        };
        Self {
            state: Default::default(),
            started: Instant::now(),
            title,
            mounted: matches!(command, "import" | "verify-import" | "library"),
            cancel: (command == "studio").then(Default::default),
        }
    }
    fn record(&self, line: &str) -> bool {
        let Some(msg) = line.strip_prefix("KEHPT_PROGRESS ") else {
            return false;
        };
        let Ok(next) = serde_json::from_str::<Update>(msg) else {
            return false;
        };
        if next.done > next.total {
            return false;
        }
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = next;
        true
    }
    pub fn run(&self, cmd: &mut Command) -> std::io::Result<Output> {
        if let Some(cancel) = &self.cancel {
            cancel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .prepare(cmd)?;
        }
        let mut child = cmd
            .env("KEHPT_IMPORT_PROGRESS", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let pipe = child
            .stderr
            .take()
            .ok_or_else(|| std::io::Error::other("Missing progress stream"))?;
        let sink = self.clone();
        let reader = std::thread::spawn(move || {
            let mut errors = Vec::new();
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if !sink.record(&line) {
                    errors.extend_from_slice(line.as_bytes());
                    errors.push(b'\n');
                }
            }
            errors
        });
        let mut result = child.wait_with_output()?;
        result.stderr = reader
            .join()
            .map_err(|_| std::io::Error::other("Could not read job status"))?;
        Ok(result)
    }
    pub fn show(&self, ctx: &egui::Context) {
        let update = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let seconds = self.started.elapsed().as_secs();
        egui::TopBottomPanel::bottom("job-progress")
            .frame(
                egui::Frame::new()
                    .fill(PANEL)
                    .inner_margin(egui::Margin::symmetric(24, 13)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Spinner::new().size(17.).color(MINT));
                    ui.label(egui::RichText::new(self.title).font(bold(15.)).color(PAPER));
                    if !update.stage.is_empty() && self.title != update.stage {
                        ui.colored_label(SUB, format!("·  {}", update.stage));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(cancel) = &self.cancel {
                            if let Ok(mut token) = cancel.try_lock() {
                                if token.requested {
                                    ui.colored_label(MINT, "Stop requested");
                                } else if token.directory.is_some() {
                                    if ui
                                        .button("Stop")
                                        .on_hover_text("Stop at the next safe point")
                                        .clicked()
                                    {
                                        token.request();
                                    }
                                    if token.failed {
                                        ui.colored_label(
                                            ui.visuals().error_fg_color,
                                            "Couldn’t request stop",
                                        );
                                    }
                                }
                            }
                        }
                        ui.colored_label(
                            SUB,
                            format!("{}:{:02} elapsed", seconds / 60, seconds % 60),
                        );
                    });
                });
                if update.total > 0 {
                    let fraction = update.done as f32 / update.total as f32;
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .fill(MINT)
                            .desired_height(6.),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{:.0}%", (fraction * 100.).floor()))
                                .color(MINT)
                                .font(bold(13.)),
                        );
                        ui.colored_label(
                            PAPER,
                            format!(
                                "{} of {}",
                                count(update.done as usize),
                                count(update.total as usize)
                            ),
                        );
                        if update.bytes > 0 {
                            ui.colored_label(
                                SUB,
                                format!("·  {:.1} MiB verified", update.bytes as f64 / 1_048_576.),
                            );
                        }
                        if self.mounted {
                            ui.colored_label(SUB, "·  Keep drives connected");
                        }
                    });
                } else if self.mounted {
                    ui.colored_label(SUB, "Keep drives connected until this finishes.");
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_distinguish_checks_and_long_jobs_without_exposing_paths() {
        for (args, title) in [
            (vec!["import", "/card", "--dry-run"], "Checking import"),
            (vec!["import", "/card", "--yes"], "Importing photos"),
            (vec!["library", "index-photos"], "Indexing photos"),
            (vec!["library", "scan"], "Scanning media"),
            (vec!["library", "faces"], "Finding faces"),
            (vec!["gallery", "/shoot"], "Building proof gallery"),
        ] {
            let p = Progress::new(&args.into_iter().map(String::from).collect::<Vec<_>>());
            assert_eq!(p.title, title);
        }
    }

    #[test]
    fn studio_stop_is_private_and_scoped_to_one_job() {
        assert!(Progress::new(&["import".into()]).cancel.is_none());
        let p = Progress::new(&["studio".into(), "focus".into()]);
        let mut cmd = Command::new("kehpt");
        let path = {
            let mut token = p.cancel.as_ref().unwrap().lock().unwrap();
            token.prepare(&mut cmd).unwrap();
            let (_, value) = cmd
                .get_envs()
                .find(|(k, _)| *k == "KEHPT_STUDIO_CANCEL")
                .unwrap();
            let path = std::path::PathBuf::from(value.unwrap());
            assert!(!path.exists());
            token.request();
            assert!(token.requested && path.is_file());
            path
        };
        drop(p);
        assert!(!path.exists());
    }

    #[test]
    fn progress_preserves_errors_and_rejects_invalid_counts() {
        let p = Progress::new(&["import".into()]);
        assert!(!p.record("Error: disconnected"));
        assert!(p.record(
            r#"KEHPT_PROGRESS {"stage":"Library verified","done":1,"total":3,"bytes":142}"#
        ));
        assert!(
            !p.record(r#"KEHPT_PROGRESS {"stage":"Backup verified","done":5,"total":3,"bytes":1}"#)
        );
        assert_eq!(p.state.lock().unwrap().bytes, 142);
    }
}
