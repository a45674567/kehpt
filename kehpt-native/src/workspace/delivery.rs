//! Movie and still delivery, client returns and proof orders.
use super::*;
fn delivery_path(parent: &str, name: &str) -> Option<String> {
    let name = name.trim();
    if parent.is_empty()
        || name.is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':'])
    {
        return None;
    }
    Some(Path::new(parent).join(name).display().to_string())
}

#[derive(Default)]
pub(super) struct GyroTiming {
    offset_ms: u32,
    drift_ms: i32,
    auto_sync: bool,
    auto_drift: bool,
    three_axes: bool,
    hfov: String,
    use_profile: bool,
    profile: Option<std::path::PathBuf>,
}

impl GyroTiming {
    fn reset(&mut self) {
        // Keep the preferred timing mode, never reuse a previous clip’s alignment.
        *self = Self {
            auto_sync: self.auto_sync,
            ..Default::default()
        };
    }

    fn fov(&self) -> Option<f64> {
        self.hfov
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (15.0..=120.0).contains(v))
    }

    fn controls(&mut self, ui: &mut Ui) {
        crate::theme::check(ui, &mut self.three_axes, "Also correct pitch and yaw");
        if self.three_axes {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.use_profile, false, "Field of view");
                ui.selectable_value(&mut self.use_profile, true, "Lens profile");
            });
            if self.use_profile {
                self.profile_controls(ui);
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Horizontal field of view");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.hfov)
                            .char_limit(10)
                            .desired_width(74.)
                            .hint_text("15–120"),
                    );
                    ui.label("°");
                });
                if self.fov().is_none() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Enter 15° to 120°. Leave pitch and yaw off if unknown.",
                    );
                }
                note(ui, "For rectilinear video at fixed zoom. Use the field of view after any in-camera crop. Requires FFmpeg with v360.");
            }
        }
        crate::theme::check(ui, &mut self.auto_sync, "Match timing from clip movement");
        if self.auto_sync {
            note(ui, "Needs distinctive roll and a logger that starts up to two seconds before the clip. Unclear matches stop the export.");
            crate::theme::check(ui, &mut self.auto_drift, "Match clock drift");
            if self.auto_drift {
                note(
                    ui,
                    "Needs at least 12 seconds and distinct roll at the start, middle and end.",
                );
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("First frame after log start");
                ui.add(egui::DragValue::new(&mut self.offset_ms).suffix(" ms"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Drift by last frame");
                ui.add(
                    egui::DragValue::new(&mut self.drift_ms)
                        .range(-1000..=1000)
                        .suffix(" ms"),
                );
            });
            note(ui, "Leave at zero for matching clocks. Enter a positive value if the logger gains time, negative if it loses time.");
        }
    }

    fn profile_controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let label = if self.profile.is_some() {
                "Change profile…"
            } else {
                "Choose profile…"
            };
            if ui.button(label).clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Gyroflow lens profile", &["json"])
                    .pick_file()
                {
                    self.profile = Some(file);
                }
            }
            if let Some(file) = &self.profile {
                if let Some(name) = file.file_name() {
                    ui.add(egui::Label::new(name.to_string_lossy()).truncate())
                        .on_hover_text(file.display().to_string());
                }
            }
        });
        note(ui,"Choose a fixed Gyroflow OpenCV fisheye profile for this clip’s resolution and lens setting. Kehpt calculates the field of view. Extra edge cropping may occur.");
    }

    fn args(&self) -> Option<Vec<String>> {
        let mut args = if self.auto_sync {
            let mut args = vec!["--gyro-auto-sync".into()];
            if self.auto_drift {
                args.push("--gyro-auto-drift".into());
            }
            args
        } else {
            let mut args = vec!["--gyro-offset-ms".into(), self.offset_ms.to_string()];
            if self.drift_ms != 0 {
                args.extend(["--gyro-drift-ms".into(), self.drift_ms.to_string()]);
            }
            args
        };
        if self.three_axes {
            if self.use_profile {
                args.extend([
                    "--gyro-lens".into(),
                    self.profile.as_ref()?.to_str()?.to_owned(),
                ]);
            } else {
                args.extend(["--gyro-hfov".into(), self.fov()?.to_string()]);
            }
        }
        Some(args)
    }
}

impl Workspace {
    fn order_controls(&mut self, ui: &mut Ui, shoot: &str) {
        ui.collapsing("Print and digital requests", |ui| {
            ui.weak("Add a price list to invite requests for this gallery. No payment or fulfilment is included.");
            if ui.button("Choose price list JSON…").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Prices", &["json"])
                    .pick_file()
                {
                    self.prices = p.display().to_string();
                }
            }
            if action(ui, "Check returned request…", !shoot.is_empty(), false) {
                let Some(file) = rfd::FileDialog::new()
                    .set_title("Select order request")
                    .add_filter("Request", &["json"])
                    .pick_file() else { return };
                if let Some(out) = rfd::FileDialog::new()
                    .set_title("Save checked quote outside the shoot")
                    .set_file_name("quote.json")
                    .save_file()
                {
                    self.launch(&["quote", shoot, &file.display().to_string(), &out.display().to_string()], false);
                }
            }
        });
        if !self.prices.is_empty() {
            ui.label(format!("Sharing prices from {}", self.prices));
            if ui.button("Remove prices").clicked() {
                self.prices.clear();
            }
        }
    }
    pub(super) fn select_clip(&mut self, path: &Path) {
        self.video_file = path.display().to_string();
        self.gyro_file.clear();
        self.gyro_timing.reset();
        self.strip.invalidate();
    }
    pub(super) fn choose_clip(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(
                "Video",
                &[
                    "mp4", "webm", "mov", "avi", "mkv", "mxf", "m4v", "mpg", "mpeg", "mts", "m2ts",
                    "m2t", "dv",
                ],
            )
            .pick_file()
        {
            self.select_clip(&p);
        }
    }
    pub(super) fn deliver(&mut self, ui: &mut Ui, narrow: bool) {
        let shoot = self.shoot.clone();
        let has = self.strip.kept.is_some_and(|n| n > 0);
        label(ui, "Format");
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ["JPEGs", "Proof Gallery", "Originals", "Video", "Film"]
                .into_iter()
                .enumerate()
            {
                if choice(ui, name, self.format == i) {
                    self.format = i;
                }
            }
        });
        ui.add_space(3.);
        if self.format == 4 {
            if let Some(args) = self.film.controls(ui, &shoot, &mut self.search.tools) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
            return;
        }
        folder(ui, "Destination", &mut self.dest);
        if self.format != 3 {
            note(
                ui,
                "Choose a parent outside the shoot. Kehpt creates a new folder there.",
            );
        }
        field(
            ui,
            "Output folder name",
            &mut self.name,
            "e.g. Client selects",
            false,
        );
        if self.format == 3 {
            if narrow {
                if action(
                    ui,
                    if self.video_file.is_empty() {
                        "Choose SDR clip"
                    } else {
                        "Change clip"
                    },
                    true,
                    false,
                ) {
                    self.choose_clip();
                }
                if !self.video_file.is_empty() {
                    ui.label(&self.video_file);
                }
                if let Some(message) = self.strip.error.as_ref().or(self.strip.clip.as_ref()) {
                    note(ui, message);
                }
            }
            label(ui, "Stabilisation");
            ui.horizontal_wrapped(|ui| {
                for (mode, name) in [
                    (Motion::Off, "Off"),
                    (Motion::Image, "Image motion"),
                    (Motion::Gyro, "Gyroflow"),
                ] {
                    if choice(ui, name, self.motion == mode) {
                        self.motion = mode;
                    }
                }
            });
            match self.motion {
                Motion::Off => (),
                Motion::Image => note(ui, "Two passes with automatic crop. Requires libvidstab."),
                Motion::Gyro => {
                    note(ui, "Experimental · Smooths roll with a Gyroflow log from this clip and crops the frame edges.");
                    if ui.button("Choose gyro log…").clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Gyroflow", &["gcsv"])
                            .pick_file()
                        {
                            self.gyro_file = p.display().to_string();
                            self.gyro_timing.reset();
                        }
                    }
                    if !self.gyro_file.is_empty() {
                        ui.label(&self.gyro_file);
                        self.gyro_timing.controls(ui);
                    }
                }
            }
            self.video_grade.controls(ui);
            note(
                ui,
                "H.264 MP4 with the first audio track. Requires FFmpeg and FFprobe.",
            );
            let dest = delivery_path(&self.dest, &self.name);
            let timing = self.gyro_timing.args();
            if primary(
                ui,
                "Render video",
                dest.is_some()
                    && !self.video_file.is_empty()
                    && (self.motion != Motion::Gyro
                        || (!self.gyro_file.is_empty() && timing.is_some())),
            ) {
                let source = self.video_file.clone();
                let output = dest.unwrap();
                let options = self.video_grade.args();
                let mut args = vec!["video", &source, &output];
                args.extend(options.iter().map(String::as_str));
                let log = self.gyro_file.clone();
                match self.motion {
                    Motion::Off => (),
                    Motion::Image => args.push("--stabilize"),
                    Motion::Gyro => {
                        args.extend(["--gyro", &log]);
                        let Some(timing) = &timing else {
                            return;
                        };
                        args.extend(timing.iter().map(String::as_str));
                    }
                }
                self.launch(&args, false);
            }
            return;
        }
        theme::stars(ui, &mut self.stars);
        if self.format != 2 {
            ui.add_enabled_ui(self.style.is_empty() && self.camera_icc.is_empty(), |ui| {
                crate::theme::check(ui, &mut self.edits, "Apply saved edits where available");
            });
            if !self.edits {
                self.track_repairs = false;
            }
            if !self.camera_icc.is_empty() || !self.style.is_empty() {
                note(
                    ui,
                    "A custom profile or style is active. Saved edits are off.",
                );
            }
            ui.collapsing("Colour, styles & repairs",|ui|{
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button("Choose camera ICC…")
                            .on_hover_text(
                                "Optional input profile for linear, white-balanced RAW data",
                            )
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("Camera input ICC", &["icc", "icm"])
                                .pick_file()
                            {
                                self.camera_icc = path.display().to_string();
                                self.edits = false;
                                self.track_repairs = false;
                            }
                        }
                        if !self.camera_icc.is_empty() {
                            ui.label(
                                Path::new(&self.camera_icc)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy(),
                            )
                            .on_hover_text(&self.camera_icc);
                            if ui.button("Clear ICC").clicked() {
                                self.camera_icc.clear();
                            }
                        }
                    });
                    if !self.camera_icc.is_empty() {
                        ui.weak("Use RAW files from one camera model. Match the profile to linear, white-balanced camera RGB. Applies to this delivery only and skips saved edits.");
                    }
                    self.style_controls(ui);
                    if self.edits {
                        crate::theme::check(ui, &mut self.track_repairs, "Match repairs within a burst");
                        if self.track_repairs {
                            ui.horizontal(|ui| {
                                ui.label("Reference frame ID");
                                ui.add(
                                    egui::DragValue::new(&mut self.repair_reference)
                                        .range(1..=i64::MAX),
                                );
                            });
                            ui.weak("Only unedited keepers in the same burst. Check the results before sharing.");
                        }
                    } else {
                        self.track_repairs = false;
                    }
                    crate::theme::check(ui,
                        &mut self.auto_exposure,
                        if self.edits {
                            "Auto exposure for photos without saved edits"
                        } else {
                            "Auto exposure for every photo"
                        },
                    );
                    self.delivery_grade.controls(ui);
                    });
        }
        if self.format == 0 {
            ui.horizontal(|ui| {
                if ui.button("Load client favourites…").clicked() {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Favourites", &["json"])
                        .pick_file()
                    {
                        self.fav = p.display().to_string();
                    }
                }
                if !self.fav.is_empty() && ui.button("Clear").clicked() {
                    self.fav.clear();
                }
            });
            note(
                ui,
                "Optional · Choose the list your client saved from their proof gallery.",
            );
            if !self.fav.is_empty() {
                ui.label(&self.fav);
            }
        }
        if self.format == 1 {
            ui.horizontal(|ui| {
                ui.label("Gallery title");
                ui.text_edit_singleline(&mut self.proof_title);
            });
            self.order_controls(ui, &shoot);
            crate::theme::check(ui, &mut self.face_search,"Share face filters from People").on_hover_text("Share group membership and face positions for confirmed groups on deep-scanned photos. Names stay private.");
            crate::theme::check(
                ui,
                &mut self.share_keywords,
                "Share proof keywords with clients",
            )
            .on_hover_text("Include keywords added in Review in this gallery’s HTML and manifest.");
        }
        let dest = delivery_path(&self.dest, &self.name);
        if !has {
            note(
                ui,
                "Choose a culled shoot with at least one keeper to create a delivery.",
            );
        }
        let review =
            if self.error && self.format == 0 && !self.fav.is_empty() && self.task == "develop" {
                self.message
                    .split_once("--accept-changes ")
                    .and_then(|(reason, token)| {
                        let token = token.trim();
                        (token.len() == 64 && token.bytes().all(|c| c.is_ascii_hexdigit()))
                            .then(|| (reason.to_owned(), token.to_owned()))
                    })
            } else {
                None
            };
        if let Some((reason, _)) = &review {
            ui.strong(
                reason
                    .trim_start_matches("Error: ")
                    .split(". No files")
                    .next()
                    .unwrap_or("The edits changed."),
            );
            if ui.button("Cancel delivery").clicked() {
                self.error = false;
                self.message = "Delivery cancelled. No files written.".into();
                return;
            }
        }
        let label = if review.is_some() {
            "Deliver current edits"
        } else {
            "Create Delivery"
        };
        if primary(ui, label, has && dest.is_some()) {
            let path = dest.clone().unwrap();
            let stars = self.stars.to_string();
            let fav = self.fav.clone();
            let mut args = vec![
                ["develop", "gallery", "copy-picks"][self.format],
                &shoot,
                &path,
                "--min-stars",
                &stars,
            ];
            let reference = self.repair_reference.to_string();
            if self.format != 2 && self.edits {
                args.push("--saved-edits");
                if self.track_repairs {
                    args.extend(["--track-repairs", &reference]);
                    self.track_repairs = false;
                }
            }
            let camera_icc = self.camera_icc.clone();
            if self.format != 2 && !camera_icc.is_empty() {
                args.extend(["--camera-icc", &camera_icc]);
                self.camera_icc.clear();
            }
            let style = self.style.clone();
            if self.format != 2 && !style.is_empty() {
                args.extend(["--style", &style]);
            }
            let grade = self.delivery_grade.args();
            if self.format != 2 {
                if self.auto_exposure {
                    args.push("--auto-exposure");
                }
                args.extend(grade.iter().map(String::as_str));
            }
            if self.format == 0 && !fav.is_empty() {
                args.extend(["--favourites", &fav]);
                if let Some((_, token)) = &review {
                    args.extend(["--accept-changes", token.as_str()]);
                }
            }
            let title = self.proof_title.trim().to_string();
            let prices = self.prices.clone();
            if self.format == 1 && !prices.is_empty() {
                args.extend(["--price-list", &prices]);
                self.prices.clear();
            }
            if self.format == 1 && self.face_search {
                args.push("--face-search");
                self.face_search = false;
            }
            if self.format == 1 && self.share_keywords {
                args.push("--share-keywords");
                self.share_keywords = false;
            }
            if self.format == 1 && !title.is_empty() {
                args.extend(["--title", &title]);
            }
            self.launch(&args, false);
        }
        if self.format == 1 {
            if let Some(folder) = dest.filter(|p| Path::new(p).join("manifest.json").is_file()) {
                if ui.button("Preview proof gallery").clicked() {
                    self.launch(&["proof", &folder], true);
                }
                ui.weak("Save the favourites list before ending the browser session.");
            } else {
                ui.weak("Create a gallery first, or select an existing gallery by its parent and folder name.");
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_gyro_modes_never_mixes_clocks_or_reuses_clip_timing() {
        let mut timing = GyroTiming {
            offset_ms: 150,
            drift_ms: -45,
            auto_sync: false,
            auto_drift: true,
            ..Default::default()
        };
        assert_eq!(
            timing.args().unwrap(),
            ["--gyro-offset-ms", "150", "--gyro-drift-ms", "-45"]
        );
        timing.auto_sync = true;
        assert_eq!(
            timing.args().unwrap(),
            ["--gyro-auto-sync", "--gyro-auto-drift"]
        );
        timing.reset();
        assert_eq!(timing.args().unwrap(), ["--gyro-auto-sync"]);
        timing.auto_sync = false;
        assert_eq!(timing.args().unwrap(), ["--gyro-offset-ms", "0"]);
    }

    #[test]
    fn three_axes_requires_known_fov_and_resets_on_clip_change() {
        let mut timing = GyroTiming {
            three_axes: true,
            ..Default::default()
        };
        for invalid in ["", "14", "121", "NaN", "90:vflip=1"] {
            timing.hfov = invalid.into();
            assert!(timing.args().is_none());
        }
        timing.hfov = " 91.25 ".into();
        assert_eq!(
            timing.args().unwrap(),
            ["--gyro-offset-ms", "0", "--gyro-hfov", "91.25"]
        );
        timing.auto_sync = true;
        assert_eq!(
            timing.args().unwrap(),
            ["--gyro-auto-sync", "--gyro-hfov", "91.25"]
        );
        timing.reset();
        assert!(timing.hfov.is_empty() && !timing.three_axes);
        assert_eq!(timing.args().unwrap(), ["--gyro-auto-sync"]);
    }

    #[test]
    fn lens_selection_is_explicit_mutually_exclusive_and_clip_local() {
        let mut timing = GyroTiming {
            three_axes: true,
            use_profile: true,
            hfov: "82".into(),
            ..Default::default()
        };
        assert!(timing.args().is_none());
        timing.profile = Some("Lens, wide [1].json".into());
        assert_eq!(
            timing.args().unwrap(),
            [
                "--gyro-offset-ms",
                "0",
                "--gyro-lens",
                "Lens, wide [1].json"
            ]
        );
        timing.use_profile = false;
        assert_eq!(
            timing.args().unwrap(),
            ["--gyro-offset-ms", "0", "--gyro-hfov", "82"]
        );
        timing.use_profile = true;
        timing.three_axes = false;
        assert_eq!(timing.args().unwrap(), ["--gyro-offset-ms", "0"]);
        timing.reset();
        assert!(timing.profile.is_none() && !timing.use_profile);
    }

    #[test]
    fn keyboard_can_switch_from_manual_view_to_lens_profile() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.style_mut(|s| s.visuals.override_text_color = Some(egui::Color32::WHITE));
        let mut timing = GyroTiming {
            three_axes: true,
            hfov: "80".into(),
            ..Default::default()
        };
        // Move through the three-axis checkbox and the two lens options.
        for key in [
            egui::Key::Tab,
            egui::Key::Tab,
            egui::Key::Tab,
            egui::Key::Enter,
        ] {
            for pressed in [true, false] {
                let input = egui::RawInput {
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| timing.controls(ui));
                });
            }
        }
        assert!(timing.use_profile && timing.args().is_none());
    }

    #[test]
    fn gyro_controls_fit_both_timing_modes() {
        for (width, light) in [(300., true), (680., false)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, !light);
            let mut timing = GyroTiming {
                auto_drift: true,
                ..Default::default()
            };
            for (auto, axes, profile) in [
                (true, true, true),
                (false, true, true),
                (true, true, false),
                (false, true, false),
                (true, false, false),
                (false, false, false),
            ] {
                timing.use_profile = profile;
                timing.profile = Some(
                    "A very long lens profile name that would overflow a narrow window.json".into(),
                );
                timing.auto_sync = auto;
                timing.three_axes = axes;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 480.),
                    )),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let area = ui.available_rect_before_wrap();
                        timing.controls(ui);
                        assert!(ui.min_rect().right() <= area.right() + 1.);
                        assert!(ui.min_rect().bottom() <= area.bottom());
                    });
                });
                assert!(!out.shapes.is_empty());
            }
        }
    }

    #[test]
    fn delivery_requires_a_child_folder() {
        for name in ["", "..", "a/b", "a\\b", "C:foo", ".photos"] {
            assert!(delivery_path("output", name).is_none());
        }
        assert_eq!(
            std::path::PathBuf::from(delivery_path("output", "Client selects").unwrap()),
            Path::new("output").join("Client selects")
        );
    }
}
