//! Drive indexing, catalogue browsing.
use super::*;
impl Workspace {
    pub(super) fn library(&mut self, ui: &mut Ui) {
        folder(ui, "Scan location", &mut self.volume);
        field(
            ui,
            "Catalogue name",
            &mut self.drive,
            "e.g. Studio archive",
            false,
        );
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::theme::check(ui, &mut self.deep, "Deep scan");
            note(
                ui,
                "Reads every file to verify its contents. Large drives can take hours.",
            );
            ui.separator();
            theme::check(ui, &mut self.places, "Include locations on the offline map");
            note(
                ui,
                "Scanning with this off clears saved locations for this source.",
            );
        });
        if primary(
            ui,
            "Scan Media",
            !self.volume.is_empty() && !self.drive.trim().is_empty(),
        ) {
            let volume = self.volume.clone();
            let drive = self.drive.clone();
            let mut args = vec![
                "library",
                "scan",
                &volume,
                "--name",
                &drive,
                "--depth",
                if self.deep { "deep" } else { "light" },
            ];
            if self.places {
                args.push("--places");
            }
            self.launch(&args, false);
        }
        ui.separator();
        ui.collapsing("Browse settings", |ui| self.library_grade.controls(ui));
        ui.collapsing("Cloud storage",|ui|{
            note(ui,"Connect an account with rclone config, then enter the remote name without a colon.");
            ui.horizontal_wrapped(|ui|{ui.label("Remote");ui.text_edit_singleline(&mut self.remote);});
            note(ui,"Read-only access. Browsing and playback use your connection and data allowance.");
            if action(ui,"Browse Cloud Storage",!self.remote.trim().is_empty(),false){
                let name=self.remote.trim().to_owned();self.launch(&["library","cloud",&name],true);
            }
        });
        ui.collapsing("Search, video & faces", |ui| {
            if let Some(args) = self.search.controls(ui, &self.drive) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
            if action(
                ui,
                "Index Video Frames",
                !self.drive.trim().is_empty(),
                false,
            ) {
                self.launch(&["library", "index-videos", &self.drive.clone()], false);
            }
            note(ui, "For deep-scanned drives. Requires FFmpeg and FFprobe.");
            if action(
                ui,
                "Find Faces in Previews",
                !self.drive.trim().is_empty(),
                false,
            ) {
                self.launch(&["library", "faces", "--drive", &self.drive.clone()], false);
            }
            note(ui, "Review and name groups in People.");
        });
    }

    pub(super) fn catalogue(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Your Catalogue").font(bold(18.)));
        if let Some(error) = &self.strip.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if self.strip.loading() {
            ui.spinner();
        } else if self.strip.drives.is_empty() {
            note(
                ui,
                "No sources yet. Scan a folder or drive to start your library.",
            );
        }
        if self.strip.drives.is_empty()
            && ui.ctx().screen_rect().width() >= 940.
            && ui.available_height().is_finite()
            && ui.available_height() > 330.
        {
            canvas::empty_catalogue(ui, ui.available_height().min(525.) - 18.);
        }
        if !self.strip.drives.is_empty() {
            if action(ui, "Browse Library", true, false) {
                let grade = self.library_grade.args();
                let mut args = vec!["library", "browse"];
                args.extend(grade.iter().map(String::as_str));
                self.launch(&args, true);
            }
            if self.strip.available() {
                ui.horizontal_wrapped(|ui| {
                    let w = (ui.available_width() - 22.) / 3.;
                    for (name, tex) in &self.strip.frames {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(vec2(w, w * 0.74))
                                .corner_radius(7),
                        )
                        .on_hover_text(name);
                    }
                });
            }
            for d in &self.strip.drives {
                ui.separator();
                let n = count(d.files);
                if ui
                    .button(RichText::new(&d.name).font(bold(15.)))
                    .on_hover_text("Use these settings to rescan")
                    .clicked()
                {
                    self.drive = d.name.clone();
                    self.volume = d.root.clone();
                    self.deep = d.deep;
                }
                note(
                    ui,
                    format!(
                        "{n} files   ·   {} scan",
                        if d.deep { "Deep" } else { "Quick" }
                    ),
                );
                ui.add(egui::Label::new(RichText::new(&d.root).color(theme::sub(ui))).truncate())
                    .on_hover_text(&d.root);
            }
        }
    }
}
