//! Resume uses saved version references. Never send the current Library
//! selection or substitute its size settings for the reviewed job.
use super::*;

#[derive(Default)]
pub(super) struct Queue {
    pub(super) enabled: bool,
    jobs: Option<Value>,
    pub(super) selected: Option<Value>,
    confirm: Option<String>,
}

impl Queue {
    pub(super) fn browsing(&self) -> bool {
        self.jobs.is_some()
    }
    fn receive(&mut self, jobs: Value) {
        self.jobs = Some(jobs);
        self.selected = None;
        self.confirm = None;
    }
    pub(super) fn option(&mut self, ui: &mut Ui) -> bool {
        let changed = ui.checkbox(&mut self.enabled, "Allow resume").changed();
        ui.weak("Resume keeps an extra local copy of each JPEG until delivery or discard.");
        changed
    }
}

fn job_label(ui: &mut Ui, job: &Value) {
    let size = match job["edge"].as_u64() {
        Some(px) => format!("{px} px"),
        None => "Full size".into(),
    };
    let path = string(job, "output");
    ui.strong(theme::short(theme::basename(path), 22))
        .on_hover_text(path);
    ui.label(format!(
        "{} of {} saved  ·  {size}",
        job["cached"], job["count"]
    ));
    ui.add(egui::Label::new(path).truncate())
        .on_hover_text(path);
}

impl Room {
    pub(in crate::darkroom) fn receive_queue(&mut self, jobs: Value) {
        self.delivery.invalidate();
        self.delivery.queue.receive(jobs);
    }
    pub(in crate::darkroom) fn fetch_queue(&mut self, ctx: &Context, discard: Option<String>) {
        let mut args = vec!["export-queue".into(), self.root.clone()];
        if let Some(id) = discard {
            args.extend(["--discard".into(), id]);
        }
        self.start(ctx, Task::ExportQueue, args, None);
    }

    pub(super) fn saved_batches(&mut self, ui: &mut Ui, ready: bool) -> bool {
        let d = &mut self.delivery;
        let Some(info) = d.queue.jobs.as_ref() else {
            if theme::action(ui, "Saved batches…", ready, false) {
                self.fetch_queue(ui.ctx(), None);
                return true;
            }
            return false;
        };
        section(ui, "Saved batches");
        if theme::action(ui, "Back to new batch", ready, false) {
            d.queue.jobs = None;
            d.queue.selected = None;
            d.queue.confirm = None;
            d.invalidate();
            return true;
        }
        if let Some(job) = &d.queue.selected {
            job_label(ui, job);
            ui.weak("Uses the saved order and size. Current Library filters are ignored.");
            let checked = d.plan["plan"].is_string();
            if checked {
                if let Some(rows) = d.plan["saved_versions"].as_array() {
                    egui::ScrollArea::vertical()
                        .id_salt(("saved_versions", string(job, "plan")))
                        .max_height(148.)
                        .show_rows(ui, 22., rows.len(), |ui, range| {
                            for i in range {
                                let path = string(&rows[i], "path");
                                let version = string(&rows[i], "name");
                                let file = theme::basename(path);
                                let label = format!("{}  {file}  ·  {version}", i + 1);
                                ui.add(egui::Label::new(label).truncate())
                                    .on_hover_text(format!("{path}\n{version}"));
                            }
                        });
                }
                ui.label("Kehpt rechecks each saved JPEG and renders it again if needed.");
            }
            ui.horizontal_wrapped(|ui| {
                if theme::action(
                    ui,
                    if checked {
                        "Resume export"
                    } else {
                        "Check batch"
                    },
                    ready,
                    true,
                ) {
                    self.start_batch(ui.ctx(), checked, None);
                }
                if theme::action(ui, "All batches", ready, false) {
                    self.fetch_queue(ui.ctx(), None);
                }
            });
            return true;
        }
        let jobs = info["jobs"].as_array().map_or(&[][..], Vec::as_slice);
        if val(info, "unreadable") > 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Some local batches could not be read.",
            );
        }
        if jobs.is_empty() {
            ui.label("No saved batches for this project on this computer.");
        }
        let mut selected = None;
        let mut discard = None;
        egui::ScrollArea::vertical()
            .id_salt("saved_batches")
            .max_height(360.)
            .show(ui, |ui| {
                for job in jobs {
                    let id = string(job, "plan");
                    ui.push_id(id, |ui| {
                        ui.separator();
                        job_label(ui, job);
                        ui.weak(format!(
                            "{:.1} MB on this computer",
                            val(job, "bytes") as f64 / 1e6
                        ));
                        if d.queue.confirm.as_deref() == Some(id) {
                            ui.strong("Discard this batch and its saved JPEGs?");
                            ui.label("Originals and delivered files stay in place.");
                            ui.horizontal_wrapped(|ui| {
                                if theme::action(ui, "Discard batch", ready, false) {
                                    discard = Some(id.to_string());
                                }
                                if theme::action(ui, "Cancel", ready, false) {
                                    d.queue.confirm = None;
                                }
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                if theme::action(ui, "Check batch", ready, true) {
                                    selected = Some(job.clone());
                                }
                                if theme::action(ui, "Discard…", ready, false) {
                                    d.queue.confirm = Some(id.into());
                                }
                            });
                        }
                    });
                }
            });
        if let Some(job) = selected {
            d.invalidate();
            d.queue.selected = Some(job);
            self.start_batch(ui.ctx(), false, None);
        } else if discard.is_some() {
            self.fetch_queue(ui.ctx(), discard);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_uses_only_the_checked_batch_and_keeps_the_draft() {
        let mut d = Delivery {
            mode: Mode::Jpegs,
            edge: 2048,
            picks: true,
            output: "draft".into(),
            ..Default::default()
        };
        assert!(!d.args("root", false).contains(&"--resumable".into()));
        d.queue.enabled = true;
        for mode in [Mode::Returns, Mode::Proof, Mode::Jpegs] {
            d.mode = mode;
            assert_eq!(
                d.args("root", false).contains(&"--resumable".into()),
                mode == Mode::Jpegs
            );
        }
        d.queue.selected = Some(json!({"plan":"p","output":"saved"}));
        d.invalidate();
        d.checked(0, json!({"plan":"stale"}));
        assert!(d.plan.is_null());
        assert_eq!(
            d.args("root", false),
            ["deliver", "root", "saved", "--resume", "p"]
        );
        d.checked(d.generation, json!({"plan":"p","cached":2}));
        assert_eq!(
            d.args("root", true),
            ["deliver", "root", "saved", "--resume", "p", "--write", "--expect", "p"]
        );
        d.queue.selected = None;
        assert_eq!(
            d.args("root", false),
            [
                "deliver",
                "root",
                "draft",
                "--selection",
                "--resumable",
                "--edge",
                "2048"
            ]
        );
    }

    #[test]
    fn saved_batches_fit_narrow_inspectors_and_only_draw_visible_versions() {
        let path = "Long name/".repeat(24);
        let job = json!({"plan":"p","output":format!("{path}Selects"),"count":1000,"cached":230,"edge":1600,"bytes":512000});
        let mut room = Room::default();
        room.delivery.mode = Mode::Jpegs;
        for (width, light) in [(208., true), (364., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            room.receive_queue(json!({"jobs":[job]}));
            for step in 0..3 {
                if step == 1 {
                    room.delivery.queue.confirm = Some("p".into());
                }
                if step == 2 {
                    room.delivery.queue.selected = Some(job.clone());
                    let rows: Vec<_> = (0..1000)
                        .map(|i| json!({"path":format!("{path}{i}.jpg"),"name":"Bright"}))
                        .collect();
                    room.delivery.checked(
                        room.delivery.generation,
                        json!({"saved_versions":rows,"plan":"p","cached":230}),
                    );
                }
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 720.),
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let available = ui.available_width();
                        room.delivery_panel(ui);
                        assert!(
                            ui.min_rect().width() <= available + 1.,
                            "step {step} at {width}"
                        );
                    });
                });
                assert!(!output.shapes.is_empty() && output.shapes.len() < 200);
            }
        }
    }
}
