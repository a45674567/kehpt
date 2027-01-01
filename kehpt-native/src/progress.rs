//! Keep one live status, even if the engine outpaces the screen.
use crate::{
    canvas::count,
    theme::{accent, accent_bg, bold, paper, sub},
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
    #[serde(default)]
    stopped: bool,
    #[serde(default)]
    checkpoint: bool,
}

// Keep the sentinel private and alive until both the command and its
// progress display have finished. Never terminate the child during a copy.
struct Cancel {
    variable: &'static str,
    help: &'static str,
    directory: Option<tempfile::TempDir>,
    requested: bool,
    failed: bool,
}

impl Cancel {
    fn for_command(command: &str, check: bool) -> Option<Arc<Mutex<Self>>> {
        let (variable, help) = match command {
            "library-scan" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop scanning and keep the last saved catalogue",
            ),
            "check-move" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop after the current file without changing links",
            ),
            "suggestions" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop analysis without changing picks or ratings",
            ),
            "mask" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop mask generation without changing edits",
            ),
            "delivery" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop before publishing the delivery folder",
            ),
            "archive" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop between files. Check again to reuse verified copies.",
            ),
            "restore" => ("KEHPT_IMPORT_CANCEL", "Stop before restoring edits"),
            "retouch-source" => ("KEHPT_IMPORT_CANCEL", "Stop finding the source"),
            "reopen" => ("KEHPT_IMPORT_CANCEL", "Stop before saving a new version"),
            "decisions" | "reconnect" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop after the current file. Completed matches are kept.",
            ),
            "clock-alignment" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop before changing the saved alignment",
            ),
            "capture-times" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop after the current photo and keep the previous order",
            ),
            "locate-catalog" => (
                "KEHPT_IMPORT_CANCEL",
                "Stop before saving a new catalog location",
            ),
            "migration" if check => (
                "KEHPT_IMPORT_CANCEL",
                "Stop after the current file without changing the project",
            ),
            "migration" => (
                "KEHPT_IMPORT_CANCEL",
                "Pause between files and resume later",
            ),
            "film" => ("KEHPT_IMPORT_CANCEL", "Stop before publishing the film"),
            "studio" => ("KEHPT_STUDIO_CANCEL", "Stop at the next safe point"),
            "import" if !check => (
                "KEHPT_IMPORT_CANCEL",
                "Finish the current capture and any backup, then stop. Verified copies are kept.",
            ),
            "import" | "verify-import" => ("KEHPT_IMPORT_CANCEL", "Stop after the current file"),
            _ => return None,
        };
        Some(Arc::new(Mutex::new(Self {
            variable,
            help,
            directory: None,
            requested: false,
            failed: false,
        })))
    }

    fn prepare(&mut self, cmd: &mut Command) -> std::io::Result<()> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("kehpt-job-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir()?;
        cmd.env(self.variable, directory.path().join("stop"));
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
    byte_label: &'static str,
    mounted: bool,
    cancel: Option<Arc<Mutex<Cancel>>>,
}

impl Progress {
    pub fn new(args: &[String]) -> Self {
        let command = args.first().map_or("", String::as_str);
        let sub = args.get(1).map_or("", String::as_str);
        let check = args.iter().any(|a| a == "--dry-run")
            || (command == "project" && sub == "migrate" && !args.iter().any(|a| a == "--write"));
        let title = match (command, sub) {
            ("project", "archive") if args.iter().any(|a| a == "--write") => {
                "Transferring archive files"
            }
            ("project", "archive") => "Reviewing archive",
            ("project", "restore") if args.iter().any(|a| a == "--write") => {
                "Verifying selected backup"
            }
            ("project", "restore") => "Finding edit backups",
            ("project", "decisions") if args.iter().any(|a| a == "--write") => {
                "Saving classic decisions"
            }
            ("project", "decisions") => "Reviewing classic picks",
            ("project", "reconnect") if args.iter().any(|a| a == "--write") => "Reconnecting edits",
            ("project", "reconnect") => "Finding renamed photos",
            ("project", "migrate") if args.iter().any(|a| a == "--write") => {
                "Copying Lightroom project"
            }
            ("project", "migrate") => "Reading Lightroom catalog",
            ("project", "capture-times") if args.iter().any(|a| a == "--cameras") => {
                "Reading camera models"
            }
            ("project", "clock-alignment") => "Checking clock alignment",
            ("project", "capture-times") => "Reading capture times",
            ("project", "locate-catalog") => "Verifying Lightroom catalog",
            ("project", "missing") => "Reading missing originals",
            ("project", "deliver") if args.iter().any(|a| a == "--write") => "Preparing delivery",
            ("project", "deliver") => "Checking delivery",
            ("project", "neutral") => "Sampling white balance",
            ("project", "film-base") => "Measuring the film base",
            ("project", "mask") => "Creating subject mask",
            ("project", "suggest") => "Finding keepers",
            ("project", "presets") => "Importing presets",
            ("project", "open") => "Opening photographs",
            ("project", "export") => "Exporting photograph",
            ("project", "retouch-source") => "Finding the retouch source",
            ("project", "retouched") => "Adding retouched copy",
            ("project", "working-tiff") => "Saving working TIFF",
            ("project", "export-queue") if args.iter().any(|arg| arg == "--discard") => {
                "Discarding saved batch"
            }
            ("project", "export-queue") => "Reading saved batches",
            ("project", "deliveries") if args.iter().any(|arg| arg == "--jpeg") => "Matching JPEG",
            ("project", "deliveries") if args.iter().any(|arg| arg == "--write") => {
                "Verifying and saving a new version"
            }
            ("project", "deliveries") if args.iter().any(|arg| arg.starts_with("--file=")) => {
                "Checking the delivered edit"
            }
            ("project", "deliveries") => "Reading delivery history",
            ("import", _) if check => "Checking import",
            ("import", _) => "Importing photos",
            ("verify-import", _) if args.iter().any(|arg| arg == "--restore-edit") => {
                "Checking copies before restoring the edit"
            }
            ("verify-import", _) => "Verifying import",
            ("cull", _) => "Scoring photos and choosing keepers",
            ("export", _) => "Writing ratings and selections",
            ("verify", _) => "Verifying originals",
            ("relink-renamed", _) if check => "Finding renamed photos",
            ("relink-renamed", _) => "Reconnecting renamed photos",
            ("library", "relink") if check => "Checking drive",
            ("relink", _) if check => "Checking new location",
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
            ("film", "package") if check => "Checking photo film export",
            ("film", "package") => "Exporting photo film",
            ("film", "revise") => "Saving film revision",
            ("film", "sheet") => "Building contact sheet",
            ("film", "still") => "Preparing frame",
            ("film", "render") => "Rendering movie",
            ("film", "check") => "Checking film",
            ("film", _) => "Creating timeline",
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
        let command = if check && (command == "relink" || (command == "library" && sub == "relink"))
        {
            "check-move"
        } else if command == "library" && sub == "scan" {
            "library-scan"
        } else if command == "project" && sub == "migrate" {
            "migration"
        } else if command == "project"
            && matches!(
                sub,
                "reconnect"
                    | "restore"
                    | "decisions"
                    | "retouch-source"
                    | "archive"
                    | "clock-alignment"
                    | "capture-times"
                    | "locate-catalog"
            )
        {
            sub
        } else if command == "project" && sub == "mask" {
            "mask"
        } else if command == "project" && sub == "suggest" {
            "suggestions"
        } else if command == "project"
            && sub == "deliveries"
            && args.iter().any(|a| a.starts_with("--file="))
        {
            "reopen"
        } else if command == "project" && sub == "deliver" {
            "delivery"
        } else {
            command
        };
        Self {
            state: Default::default(),
            started: Instant::now(),
            title,
            byte_label: if command == "library-scan" {
                "read"
            } else if command == "project" && sub == "working-tiff" {
                "written"
            } else {
                "verified"
            },
            mounted: matches!(
                command,
                "import"
                    | "verify-import"
                    | "check-move"
                    | "relink"
                    | "verify"
                    | "library"
                    | "library-scan"
                    | "migration"
                    | "clock-alignment"
                    | "capture-times"
                    | "locate-catalog"
                    | "delivery"
                    | "reopen"
                    | "suggestions"
                    | "reconnect"
                    | "retouch-source"
                    | "decisions"
                    | "restore"
                    | "archive"
            ),
            cancel: Cancel::for_command(command, check),
        }
    }
    pub fn stopped(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).stopped
    }

    pub fn has_checkpoint(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .checkpoint
    }

    fn record(&self, line: &str) -> bool {
        let Some(msg) = line.strip_prefix("KEHPT_PROGRESS ") else {
            return false;
        };
        let Ok(mut next) = serde_json::from_str::<Update>(msg) else {
            return false;
        };
        if next.done > next.total {
            return false;
        }
        // A later progress tick or Stop acknowledgement must not hide the
        // fact that this job already published a resumable project.
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        next.checkpoint |= state.checkpoint;
        *state = next;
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
    fn stop_button(&self, ui: &mut egui::Ui) {
        let Some(cancel) = &self.cancel else { return };
        let Ok(mut token) = cancel.try_lock() else {
            return;
        };
        if token.requested {
            ui.colored_label(sub(ui), "Stopping…");
        } else if token.directory.is_some() {
            if ui.button("Stop").on_hover_text(token.help).clicked() {
                token.requested = true;
                let worker = Arc::clone(cancel);
                std::thread::spawn(move || {
                    worker.lock().unwrap_or_else(|e| e.into_inner()).request();
                });
            }
            if token.failed {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "Couldn’t stop the job. Try again.",
                );
            }
        }
    }

    pub fn show(&self, ctx: &egui::Context) {
        let update = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let duration = elapsed(self.started.elapsed().as_secs());
        let determinate = update.total > 0;
        egui::TopBottomPanel::bottom("job-progress")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8., 6.);
                ui.horizontal_wrapped(|ui| {
                    if !determinate {
                        ui.add(egui::Spinner::new().size(16.).color(accent(ui)));
                    }
                    ui.label(
                        egui::RichText::new(self.title)
                            .font(bold(14.))
                            .color(paper(ui)),
                    );
                    if !update.stage.is_empty() && self.title != update.stage {
                        ui.colored_label(sub(ui), &update.stage);
                    }
                    if !update.stopped
                        && !matches!(
                            update.stage.as_str(),
                            "Saving verification report" | "Saving catalogue"
                        )
                    {
                        self.stop_button(ui);
                    }
                });
                if determinate {
                    let fraction = update.done as f32 / update.total as f32;
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .fill(accent_bg(ui))
                            .desired_height(5.),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    if determinate {
                        let percent = u128::from(update.done) * 100 / u128::from(update.total);
                        ui.label(
                            egui::RichText::new(format!(
                                "{} of {} ({percent}%)",
                                count(update.done as usize),
                                count(update.total as usize)
                            ))
                            .size(13.)
                            .color(paper(ui)),
                        );
                    }
                    if update.bytes > 0 {
                        ui.label(
                            egui::RichText::new(format!(
                                "{:.1} MB {}",
                                update.bytes as f64 / 1_000_000.,
                                self.byte_label
                            ))
                            .size(13.)
                            .color(sub(ui)),
                        );
                    }
                    ui.label(
                        egui::RichText::new(format!("{duration} elapsed"))
                            .size(13.)
                            .color(sub(ui)),
                    );
                    if self.mounted {
                        ui.label(
                            egui::RichText::new("Keep drives connected.")
                                .size(13.)
                                .color(sub(ui)),
                        );
                    }
                });
            });
    }
}

fn elapsed(seconds: u64) -> String {
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes < 60 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_read_only_move_checks_offer_stop() {
        for args in [
            vec!["relink", "/shoot"],
            vec!["library", "relink", "Archive", "/new"],
        ] {
            let mut args = args.into_iter().map(String::from).collect::<Vec<_>>();
            assert!(Progress::new(&args).cancel.is_none());
            args.push("--dry-run".into());
            let checking = Progress::new(&args);
            assert!(checking.mounted && checking.cancel.is_some());
            assert_eq!(
                checking.title,
                if args[0] == "library" {
                    "Checking drive"
                } else {
                    "Checking new location"
                }
            );
        }
    }

    #[test]
    fn only_library_scans_and_move_checks_accept_stop() {
        let scan = Progress::new(&["library".into(), "scan".into(), "/photos".into()]);
        assert!(scan.mounted);
        assert_eq!(scan.byte_label, "read");
        assert_eq!(
            scan.cancel.unwrap().lock().unwrap().variable,
            "KEHPT_IMPORT_CANCEL"
        );
        for sub in [
            "browse",
            "faces",
            "index-videos",
            "index-photos",
            "transcribe",
        ] {
            let job = Progress::new(&["library".into(), sub.into()]);
            assert!(job.cancel.is_none());
        }
    }

    #[test]
    fn long_scans_show_hours_and_minutes() {
        assert_eq!(elapsed(0), "0:00");
        assert_eq!(elapsed(125), "2:05");
        assert_eq!(elapsed(3661), "1:01:01");
    }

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
    fn migration_resume_depends_on_acknowledged_checkpoint_publication() {
        let args = ["project".into(), "migrate".into(), "--write".into()];
        let progress = Progress::new(&args);
        assert!(!progress.has_checkpoint());
        assert!(progress.record(r#"KEHPT_PROGRESS {"stage":"Preparing verified copy","done":0,"total":0,"bytes":0,"checkpoint":true}"#));
        assert!(progress.record(
            r#"KEHPT_PROGRESS {"stage":"Verifying photographs","done":1,"total":4,"bytes":10}"#
        ));
        assert!(progress.record(
            r#"KEHPT_PROGRESS {"stage":"Stopped","done":0,"total":0,"bytes":0,"stopped":true}"#
        ));
        assert!(progress.has_checkpoint() && progress.stopped());
        assert!(!Progress::new(&args).has_checkpoint());
    }

    #[test]
    fn migration_checks_and_writes_both_support_stop() {
        let mut args = vec!["project".into(), "migrate".into()];
        for check in [true, false] {
            let progress = Progress::new(&args);
            assert!(progress.mounted);
            let token = progress.cancel.as_ref().unwrap().lock().unwrap();
            assert_eq!(token.variable, "KEHPT_IMPORT_CANCEL");
            assert_eq!(token.help.contains("without changing"), check);
            args.push("--write".into());
        }
    }

    #[test]
    fn catalog_checks_can_be_stopped_before_saving() {
        let mut args = vec![
            "project".into(),
            "locate-catalog".into(),
            "folder".into(),
            "private.lrcat".into(),
        ];
        for _ in 0..2 {
            let progress = Progress::new(&args);
            assert!(progress.mounted && progress.cancel.is_some());
            assert_eq!(progress.title, "Verifying Lightroom catalog");
            args.push("--write".into());
        }
    }

    #[test]
    fn original_search_and_recheck_can_be_stopped_before_saving() {
        let mut args = vec!["project".into(), "deliveries".into(), "folder".into()];
        assert!(Progress::new(&args).cancel.is_none());
        args.push("--file=Select.jpg".into());
        for _ in 0..2 {
            let progress = Progress::new(&args);
            assert!(progress.mounted);
            assert!(progress.cancel.is_some());
            args.push("--write".into());
        }
    }

    #[test]
    fn stop_is_private_and_scoped_to_one_supported_job() {
        assert!(Progress::new(&["cull".into()]).cancel.is_none());
        for (command, variable) in [
            ("studio", "KEHPT_STUDIO_CANCEL"),
            ("migration", "KEHPT_IMPORT_CANCEL"),
            ("import", "KEHPT_IMPORT_CANCEL"),
            ("verify-import", "KEHPT_IMPORT_CANCEL"),
        ] {
            let p = Progress::new(&[command.into()]);
            let mut cmd = Command::new("kehpt");
            let path = {
                let mut token = p.cancel.as_ref().unwrap().lock().unwrap();
                token.prepare(&mut cmd).unwrap();
                let (_, value) = cmd.get_envs().find(|(k, _)| *k == variable).unwrap();
                let path = std::path::PathBuf::from(value.unwrap());
                assert!(!path.exists());
                token.request();
                assert!(token.requested && path.is_file());
                path
            };
            // A request alone is not evidence of cancellation. If a drive failed
            // or the final file finished first, report the actual outcome.
            assert!(!p.stopped());
            drop(p);
            assert!(!path.exists());
        }
    }

    #[test]
    fn only_acknowledged_stops_are_classified_as_cancelled() {
        let p = Progress::new(&["import".into()]);
        assert!(p.record(
            r#"KEHPT_PROGRESS {"stage":"Saving verification report","done":0,"total":0,"bytes":0}"#
        ));
        assert!(!p.stopped());
        assert!(p.record(
            r#"KEHPT_PROGRESS {"stage":"Stopped","done":0,"total":0,"bytes":0,"stopped":true}"#
        ));
        assert!(p.stopped());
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
