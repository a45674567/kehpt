//! Keep one live status, even if the engine outpaces the screen.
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

#[derive(Clone)]
pub struct Progress {
    state: Arc<Mutex<Update>>,
    started: Instant,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            state: Default::default(),
            started: Instant::now(),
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
        *self.state.lock().unwrap() = next;
        true
    }
    pub fn run(&self, cmd: &mut Command) -> std::io::Result<Output> {
        let mut child = cmd
            .env("KEHPT_IMPORT_PROGRESS", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let pipe = child.stderr.take().unwrap();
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
            .map_err(|_| std::io::Error::other("Could not read import status"))?;
        Ok(result)
    }
    pub fn show(&self, ctx: &egui::Context) {
        let update = self.state.lock().unwrap().clone();
        egui::TopBottomPanel::bottom("import-progress").show(ctx, |ui| {
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.strong(if update.stage.is_empty() {
                    "Preparing import"
                } else {
                    &update.stage
                });
                if update.total > 0 {
                    ui.label(format!("{} of {}", update.done, update.total));
                }
                if update.bytes > 0 {
                    ui.label(format!(
                        "·  {:.1} MiB verified",
                        update.bytes as f64 / 1_048_576.
                    ));
                }
                let seconds = self.started.elapsed().as_secs();
                ui.weak(format!("·  {}:{:02} elapsed", seconds / 60, seconds % 60));
            });
            if update.total > 0 {
                let f = update.done as f32 / update.total as f32;
                ui.add(egui::ProgressBar::new(f).fill(super::ACCENT).text(
                    egui::RichText::new(format!("{:.0}%", f * 100.)).color(if f > 0.57 {
                        super::INK
                    } else {
                        egui::Color32::WHITE
                    }),
                ));
            }
            ui.weak("Keep Kehpt open and leave all drives connected.");
            ui.add_space(10.);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_preserves_errors_and_rejects_invalid_counts() {
        let p = Progress::new();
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
