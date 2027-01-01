//! Engine jobs, result summaries and local browser sessions.
use super::*;
use std::{
    io::{BufRead, BufReader},
    process::Child,
    sync::mpsc::{self, Receiver},
    time::Duration,
};
fn style_summary(v: &serde_json::Value) -> Option<String> {
    let (improved, pairs) = (v["improved_pairs"].as_u64()?, v["pairs"].as_u64()?);
    let (original, style) = (v["original_mean"].as_f64()?, v["style_mean"].as_f64()?);
    let mut text=format!("Closer to the reference on {improved} of {pairs} photos. Lower colour error is better.\nMean CIEDE2000   Original {original:.2}   ·   Style {style:.2}");
    if v["adaptive"] == true {
        text.push_str(&format!(
            "   ·   Global only {:.2}",
            v["global_mean"].as_f64()?
        ));
    }
    let worst = v["entries"]
        .as_array()?
        .iter()
        .filter_map(|p| Some((p["pair"].as_u64()?, p["style_mean"].as_f64()?)))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((index, error)) = worst.filter(|_| pairs > 1) {
        text.push_str(&format!(
            "\nHighest mean error on pair {index} ({error:.2})."
        ));
    }
    Some(text)
}

pub(super) struct ResultView {
    move_review: Option<reconnect::Review>,
    text: String,
    data: serde_json::Value,
}
pub(super) type Job = Receiver<Result<ResultView, String>>;

fn run(
    args: &[String],
    tools: &search::Tools,
    status: progress::Progress,
) -> Result<ResultView, String> {
    let output = tools
        .command(args)
        .and_then(|mut cmd| {
            cmd.args(args);
            status.run(&mut cmd)
        })
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(if detail.trim().is_empty() {
            output.status.to_string()
        } else {
            detail.trim().into()
        });
    }
    let v: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let text = summary(&v)?;
    let move_review = reconnect::Review::from_check(args, &v)?;
    Ok(ResultView {
        text,
        data: v,
        move_review,
    })
}

fn summary(v: &serde_json::Value) -> Result<String, String> {
    if let Some(text) = film::summary(v) {
        return Ok(text);
    }
    if v["engine"] == "Kehpt Studio" {
        let warning = v["registration"]
            .as_array()
            .and_then(|rows| rows.iter().find_map(|r| r["warning"].as_str()))
            .map(|msg| format!("\n{msg}"))
            .unwrap_or_default();
        return Ok(format!(
            "Saved {} × {} TIFF · {}\n{}{warning}",
            v["width"],
            v["height"],
            v["processor"].as_str().unwrap_or_default(),
            v["output"].as_str().unwrap_or_default()
        ));
    }
    if v["metric"] == "CIEDE2000" {
        return style_summary(v).ok_or_else(|| "Incomplete colour report".to_owned());
    }
    if let Some(items) = v["verified"].as_array() {
        return Ok(format!(
            "Local model files verified   {}. Choose the required tools before using them.",
            items.len()
        ));
    }
    let mut summary = Vec::new();
    for (key, label) in [
        ("total_images", "Photos"),
        ("captures", "Captures"),
        ("raw_jpeg_pairs", "RAW+JPEG pairs"),
        ("kept", "Kept"),
        ("variation_groups", "Variations separated"),
        ("bracket_sets", "Exposure brackets"),
        ("maybe", "Maybes"),
        ("rejected", "Rejected"),
        ("copied", "Files copied"),
        ("library_verified", "Destination files verified"),
        ("backup_verified", "Backup files verified"),
        ("already_present", "Already present"),
        ("rendered", "Rendered"),
        (
            "unverified_edits",
            "Older proof · edits could not be verified",
        ),
        ("tracked_repairs", "Repairs matched"),
        ("unmatched_repairs", "Repairs skipped"),
        ("written", "Sidecars written"),
        ("protected", "Protected"),
        ("skipped", "Skipped"),
        ("files", "Files"),
        ("located", "With GPS"),
        ("faces", "Faces found"),
        ("samples", "Example pairs"),
        ("new", "New photos"),
        ("duplicates", "Already saved"),
        ("duplicates_in_source", "Repeated on card"),
        ("paired_jpegs_skipped", "Paired JPEGs left on card"),
        ("sidecars", "New sidecars"),
        ("matching_sidecars", "Matching sidecars"),
        (
            "omitted_sidecars",
            "Duplicate photo sidecars skipped at destination",
        ),
        ("indexed", "Indexed"),
        ("unavailable_previews", "Previews unavailable"),
        ("missing", "Missing"),
        ("transcribed", "Transcribed"),
        ("cached", "Cached"),
        ("remaining", "Remaining"),
        ("no_audio", "Without audio"),
        ("new_checksums", "First-time checksums"),
    ] {
        if let Some(n) = v[key].as_u64() {
            summary.push(format!("{label}   {n}"));
        }
    }
    if let Some(skipped) = v["excluded"]["companions"]
        .as_array()
        .filter(|v| !v.is_empty())
    {
        summary.push(format!("JPEG sidecars left on card   {}", skipped.len()));
    }
    if let Some(count) = v["greycard_files"].as_u64() {
        summary.push(format!("Greycard files found   {count}"));
        if let Some(n) = v["greycard_other"].as_u64().filter(|n| *n > 0) {
            summary.push(format!("Alternate Greycard edits   {n}"));
        }
    }
    let mut text = summary.join("     ·     ");
    if let Some(n) = v["greycard_omitted"].as_u64().filter(|n| *n > 0) {
        text.insert_str(
            0,
            &format!("Keep the card. Greycard files skipped to protect existing photos   {n}\n"),
        );
        if let Some(paths) = v["greycard_skipped_paths"].as_array() {
            for path in paths.iter().filter_map(serde_json::Value::as_str).take(3) {
                text.push_str(&format!("\nSkipped   {path}"));
            }
        }
    }
    if let Some(changes) = v["renamed"].as_array() {
        for change in changes.iter().take(6) {
            text.push_str(&format!(
                "\n{} → {}",
                change["from"].as_str().unwrap_or_default(),
                change["to"].as_str().unwrap_or_default()
            ));
        }
        if changes.len() > 6 {
            text.push_str(&format!("\n… and {} more matches", changes.len() - 6));
        }
    }
    if let Some(fov) = v["gyro_rectified_hfov"].as_f64() {
        let model = match v["gyro_lens_model"].as_str() {
            Some("opencv_standard") => "OpenCV Standard",
            Some("opencv_fisheye") => "OpenCV Fisheye",
            _ => "Lens corrected",
        };
        text.push_str(&format!(
            "\n{model}   ·   {fov:.1}° horizontal view before stabilisation"
        ));
    }
    if let (Some(crop), Some(view)) = (
        v["gyro_crop_fraction"].as_f64(),
        v["gyro_output_hfov"].as_f64(),
    ) {
        text.push_str(&format!("\nThree-axis correction   ·   {:.1}% crop per dimension   ·   {view:.1}° horizontal view",100.*crop));
    }
    if let Some(ms) = v["matched_gyro_offset_ms"].as_u64() {
        text.push_str(&format!(
            "\nGyro timing matched   ·   First frame {ms} ms after log start"
        ));
    }
    if let Some(drift) = v["matched_gyro_drift_ms"].as_i64() {
        text.push_str(&format!("\nLogger drift by last frame   ·   {drift:+} ms"));
    }
    if let Some(subtotal) = v["quote"].as_str() {
        text.push_str(&format!("Unpaid quote · {subtotal} subtotal"));
    }
    if let Some(path) = v["profile"].as_str() {
        text.push_str(&format!("\nStyle saved to {path}"));
    }
    if v["needs_review"] == true && v["greycard_omitted"].as_u64().unwrap_or_default() == 0 {
        text.insert_str(0, "Review the skipped edits before clearing the card.\n");
    }
    if let Some(path) = v["selection_manifest"].as_str() {
        text.push_str(&format!("\nSaved selection   {path}"));
    }
    if let Some(path) = v["manifest"].as_str() {
        text.push_str(&format!("\nManifest   {path}"));
    }
    if let Some(bytes) = v["bytes"].as_u64().filter(|_| v["dry_run"] == true) {
        text.push_str(&format!(
            "\nPlanned import   {:.1} MiB (backup excluded)",
            bytes as f64 / 1_048_576.
        ));
    }
    if v["dry_run"] == true {
        if let Some(folders) = v["folders"].as_array() {
            for folder in folders.iter().take(4).filter_map(|v| v.as_str()) {
                text.push_str(&format!("\n{folder}"));
            }
            if folders.len() > 4 {
                text.push_str(&format!("\n… and {} more folders", folders.len() - 4));
            }
        }
        text.push_str("\nCheck complete. No changes made.");
    }
    if let Some(path) = v["backup"].as_str() {
        text.push_str(&format!("\nReconnected. Database backup saved at {path}"));
    }
    if text.trim().is_empty() {
        text = v.to_string();
    }
    Ok(text)
}

pub(super) struct Session {
    child: Child,
    messages: Receiver<String>,
    pub(super) url: Option<String>,
}
impl Session {
    fn start(args: &[String], tools: &search::Tools) -> std::io::Result<Self> {
        let mut child = tools
            .command(args)?
            .args(args)
            .args(["--port", "0", "--no-browser"])
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let stderr = child.stderr.take().unwrap();
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            messages,
            url: None,
        })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Workspace {
    pub(super) fn launch(&mut self, args: &[&str], server: bool) {
        self.start(args, server, None);
    }

    pub(super) fn start(
        &mut self,
        args: &[&str],
        server: bool,
        selection: Option<selection::Request>,
    ) {
        let mut args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        self.message.clear();
        self.move_review = None;
        self.error = false;
        self.stopped = false;
        self.needs_review = false;
        if server {
            match Session::start(&args, &self.search.tools) {
                Ok(s) => self.session = Some(s),
                Err(e) => {
                    self.message = e.to_string();
                    self.error = true;
                }
            }
        } else {
            let (tx, rx) = mpsc::channel();
            self.job = Some(rx);
            self.task = args[0].clone();
            if self.task == "relink-renamed" {
                self.rename_plan = None;
            }
            let status = progress::Progress::new(&args);
            self.progress = Some(status.clone());
            let tools = self.search.tools.clone();
            std::thread::spawn(move || {
                let checking = selection.is_some() && args.iter().any(|s| s == "--dry-run");
                let result = selection
                    .as_ref()
                    .map_or(Ok(None), |s| s.attach(&mut args))
                    .map_err(|e| format!("Couldn’t prepare the selection. {e}"))
                    .and_then(|_list| run(&args, &tools, status))
                    .and_then(|view| {
                        if checking && !view.data["plan_id"].is_string() {
                            Err("This engine cannot confirm selections. Install the matching Kehpt desktop and engine.".into())
                        } else {
                            Ok(view)
                        }
                    });
                let _ = tx.send(result);
            });
        }
    }
    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        if self.session.is_some() || self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if let Some(job) = &self.job {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            let result = match job.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("The background task stopped unexpectedly.".into()),
            };
            self.stopped = result.is_err()
                && matches!(
                    self.task.as_str(),
                    "import" | "verify-import" | "library" | "film" | "verify" | "relink"
                )
                && self
                    .progress
                    .as_ref()
                    .is_some_and(progress::Progress::stopped);
            self.error = result.is_err() && !self.stopped;
            if self.task == "film" {
                self.film
                    .finish(ctx, result.as_ref().ok().map(|view| &view.data));
            }
            if self.task == "import" {
                let data = result.as_ref().ok().map(|view| &view.data);
                self.strip
                    .picks
                    .finish(data.and_then(|v| v["plan_id"].as_str()));
                self.needs_review =
                    data.is_some_and(|v| v["needs_review"] == true && v["dry_run"] != true);
            }
            match result {
                Ok(result) => {
                    self.message = result.text;
                    self.move_review = result.move_review;
                    if self.task == "relink-renamed" && result.data["dry_run"] == true {
                        self.rename_plan = Some(result.data);
                    } else if self.task == "import"
                        && result.data["completed"] == true
                        && result.data["files"].as_u64().unwrap_or(0) > 0
                    {
                        if result.data["resumed"] != true {
                            self.assistant.remember(
                                &self.card,
                                &self.library,
                                if self.use_backup { &self.backup } else { "" },
                                self.import_format,
                            );
                        }
                        self.imported = result.data["folders"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect();
                        if self.imported.len() == 1 {
                            self.select_shoot(self.imported[0].clone());
                        }
                    } else if self.task == "relink" && result.data["backup"].is_string() {
                        self.select_shoot(self.new_location.clone());
                    }
                }
                Err(msg) if self.stopped => {
                    self.message = msg.trim_start_matches("Error: ").to_owned();
                }
                Err(msg) => self.message = msg,
            }
            self.job = None;
            self.progress = None;
            if self.task != "import" || self.page != 3 || self.error {
                self.strip.invalidate();
            }
        }
        if let Some(s) = &mut self.session {
            for line in s.messages.try_iter() {
                if let Some(url) = line
                    .strip_prefix("Open ")
                    .and_then(|s| s.split_whitespace().next())
                    .filter(|u| u.starts_with("http://127.0.0.1:"))
                {
                    s.url = Some(url.to_string());
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                } else {
                    self.message = line;
                }
            }
            if let Ok(Some(status)) = s.child.try_wait() {
                if self.message.is_empty() {
                    self.message = format!("Session ended ({status})");
                }
                self.error = !status.success();
                self.session = None;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn greycard_report_distinguishes_alternates_and_protected_duplicates() {
        let report = super::summary(&serde_json::json!({
            "greycard_files":4, "greycard_other":2, "greycard_omitted":1,
            "excluded":{"companions":["shot.JPG.gcd"]}
        }))
        .unwrap();
        assert!(report.contains("Greycard files found   4"));
        assert!(report.contains("Alternate Greycard edits   2"));
        assert!(report.contains("Keep the card."));
        assert!(report.contains("JPEG sidecars left on card   1"));
        let report =
            super::summary(&serde_json::json!({"greycard_files":0,"greycard_omitted":0})).unwrap();
        assert!(!report.contains("Keep the card."));
    }

    #[test]
    fn import_distinguishes_files_and_captures() {
        let text = super::summary(&serde_json::json!({
            "dry_run":true,"files":5,"captures":3,"raw_jpeg_pairs":2,"sidecars":4
        }))
        .unwrap();
        for part in [
            "Captures   3",
            "RAW+JPEG pairs   2",
            "Files   5",
            "New sidecars   4",
        ] {
            assert!(text.contains(part), "{text}");
        }
    }

    use super::*;
    #[test]
    fn three_axis_summary_reports_the_fixed_crop_and_final_view() {
        let result =
            serde_json::json!({"rendered":1,"gyro_crop_fraction":0.115,"gyro_output_hfov":90.25});
        let text = summary(&result).unwrap();
        assert!(
            text.contains("11.5%") && text.contains("90.2°") && !text.contains("Lens corrected")
        );
        let mut result = result;
        result["gyro_rectified_hfov"] = serde_json::json!(95.8);
        let text = summary(&result).unwrap();
        assert!(
            text.contains("95.8°") && text.contains("Lens corrected") && text.contains("90.2°")
        );
        for (model, label) in [
            ("opencv_standard", "OpenCV Standard"),
            ("opencv_fisheye", "OpenCV Fisheye"),
            ("unknown", "Lens corrected"),
        ] {
            result["gyro_lens_model"] = serde_json::json!(model);
            let text = summary(&result).unwrap();
            assert!(text.contains(label) && text.contains("95.8°") && text.contains("90.2°"));
        }
    }

    #[test]
    fn matched_clock_shows_signed_drift_only_when_measured() {
        let mut result = serde_json::json!({"rendered":1,"matched_gyro_offset_ms":120});
        let plain = summary(&result).unwrap();
        assert!(plain.contains("120 ms") && !plain.contains("drift"));
        for drift in [-12, 0, 15] {
            result["matched_gyro_drift_ms"] = serde_json::json!(drift);
            assert!(summary(&result).unwrap().contains(&format!("{drift:+} ms")));
        }
    }

    #[test]
    fn style_results_compare_baselines_and_identify_the_worst_pair() {
        let report = serde_json::json!({"pairs":2,"improved_pairs":1,"original_mean":2.5,"global_mean":2.7,"style_mean":2.1,"adaptive":true,"entries":[{"pair":1,"style_mean":4.0},{"pair":2,"style_mean":0.2}]});
        let s = style_summary(&report).unwrap();
        assert!(
            s.contains("1 of 2") && s.contains("Global only 2.70") && s.contains("pair 1 (4.00)")
        );
    }
}
