//! Classic culling, browser review and external editor controls.
use super::*;
impl Workspace {
    fn editor_controls(&mut self, ui: &mut Ui) {
        if ui.button("Choose external editor…").clicked() {
            let picker = rfd::FileDialog::new().set_title("Choose a trusted editor application");
            #[cfg(windows)]
            let picker = picker.add_filter("Application", &["exe"]);
            if let Some(program) = picker.pick_file() {
                self.editor = program.display().to_string();
                self.open_original = false;
            }
        }
        if self.editor.is_empty() {
            return;
        }
        ui.label(&self.editor);
        if ui.button("Remove editor").clicked() {
            self.editor.clear();
            self.editor_copies.clear();
            self.open_original = false;
            return;
        }
        crate::theme::check(
            ui,
            &mut self.open_original,
            "Let the external editor open originals",
        );
        if self.open_original {
            ui.weak("The other application may change the original. Use a backup.");
        } else {
            folder(ui, "JPEG copies outside the shoot", &mut self.editor_copies);
            ui.weak("Each handoff creates a new full-resolution JPEG with saved edits.");
        }
    }
    pub(super) fn cull(&mut self, ui: &mut Ui) {
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                label(ui, "Genre");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("genre")
                        .width(156.)
                        .height(340.)
                        .selected_text(format!(
                            "{}{}",
                            self.genre[..1].to_ascii_uppercase(),
                            &self.genre[1..]
                        ))
                        .show_ui(ui, |ui| {
                            for genre in [
                                "General",
                                "Wedding",
                                "Portrait",
                                "Event",
                                "Sport",
                                "Landscape",
                                "Documentary",
                            ] {
                                ui.selectable_value(
                                    &mut self.genre,
                                    genre.to_ascii_lowercase(),
                                    genre,
                                );
                            }
                        });
                });
            });
            note(
                ui,
                match self.genre.as_str() {
                    "wedding" => "Gives extra weight to open eyes and sharpness.",
                    "portrait" => "Prioritises sharp faces and open eyes.",
                    "event" => "Balances exposure and sharpness with open eyes and expression.",
                    "sport" => "Prioritises sharpness to catch fast action.",
                    "landscape" => "Ranks detail and exposure without scoring faces.",
                    "documentary" => "Gives more weight to expression and open eyes.",
                    _ => "Balances sharpness, exposure, open eyes and expression.",
                },
            );
        });
        card(ui).show(ui, |ui| {
            label(ui, "Photos to Keep");
            ui.horizontal(|ui| {
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, bold(19.));
                ui.add(
                    egui::DragValue::new(&mut self.percent)
                        .range(1..=100)
                        .suffix("%"),
                );
                if let Some(mut total) = self.strip.files {
                    if self.pair_raw_jpeg {
                        total = total.saturating_sub(self.strip.pairs);
                    }
                    let target = (total * self.percent as usize / 100).max(1).min(total);
                    note(
                        ui,
                        format!(
                            "≈ {} of {}",
                            count(target),
                            canvas::quantity(total, "frame")
                        ),
                    );
                } else {
                    note(ui, "Choose a shoot to estimate the shortlist.");
                }
            });
            ui.spacing_mut().slider_width = ui.available_width();
            ui.spacing_mut().slider_rail_height = 6.;
            ui.add(
                egui::Slider::new(&mut self.percent, 1..=100)
                    .show_value(false)
                    .handle_shape(egui::style::HandleShape::Circle),
            );
            ui.horizontal(|ui| {
                note(ui, "1%");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| note(ui, "100%"));
            });
        });
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            crate::theme::check(ui, &mut self.pair_raw_jpeg, "Pair RAW + JPEG")
            .on_hover_text(
            "Review the RAW once and copy both originals together. Keep this on when re-culling.",
        );
            ui.separator();
            ui.collapsing("Burst Options", |ui| {
                crate::theme::check(
                    ui,
                    &mut self.protect_variations,
                    "Separate creative variations",
                )
                .on_hover_text(
                    "Give strong changes in colour, brightness or framing their own candidate.",
                );
                crate::theme::check(
                    ui,
                    &mut self.protect_brackets,
                    "Keep exposure brackets together",
                )
                .on_hover_text("Keep full sets even above your target, respecting manual rejects.");
            });
        });
        note(ui, "Your manual ratings and flags always take priority.");
        if primary(ui, "Cull Shoot", self.strip.files.is_some_and(|n| n > 0)) {
            let shoot = self.shoot.clone();
            let percent = self.percent.to_string();
            let genre = self.genre.clone();
            let mut args = vec![
                "cull",
                &shoot,
                "--target",
                &percent,
                "--genre",
                &genre,
                "--no-export",
            ];
            if self.pair_raw_jpeg {
                args.push("--pair-raw-jpeg");
            }
            if self.protect_brackets {
                args.push("--protect-brackets");
            }
            if self.protect_variations {
                args.push("--protect-variations");
            }
            self.launch(&args, false);
        }
    }

    pub(super) fn review(&mut self, ui: &mut Ui) {
        let shoot = self.shoot.clone();
        if self.studio.open {
            if let Some(args) = self.studio.controls(ui, &shoot, &mut self.search.tools) {
                self.launch(&args.iter().map(String::as_str).collect::<Vec<_>>(), false);
            }
            return;
        }
        if action(ui, "Open Studio", true, false) {
            self.studio.open = true;
        }
        ui.add_space(6.);
        let has = !shoot.is_empty() && self.strip.kept.is_some();
        card(ui).show(ui,|ui|{
            ui.set_width(ui.available_width());
            if let Some(n)=self.strip.kept{
                ui.label(RichText::new(canvas::quantity(n,"keeper")).font(bold(18.)));
                note(ui,"Review decisions in the contact sheet. Open a frame to compare or develop it.");
            }else{
                label(ui,"Start with a shortlist");
                note(ui,"Choose a shoot and run Cull to group similar frames. Then review the picks here.");
                if ui.button("Go to Cull").clicked(){self.page=0;}
            }
            if has{
                let editor=self.editor.clone();let copies=self.editor_copies.clone();
                let ready=editor.is_empty()||self.open_original||!copies.is_empty();
                if primary(ui,"Open Contact Sheet",ready){
                    let mut args=vec!["review",&shoot];
                    if !editor.is_empty(){args.extend(["--editor",&editor]);if !self.open_original{args.extend(["--editor-copies",&copies]);}}
                    self.launch(&args,true);
                }
            }
        });
        ui.collapsing("Automatic masks",|ui|{
            note(ui,"Optional · In Develop, open Local masks to select a subject or refine hair and soft edges. These experimental models work at 512 pixels. Check the result before delivery.");
            self.search.tools.choose_onnx(ui);
            note(ui,"Choose a trusted ONNX Runtime library for this session. Downloads below come from Hugging Face. Check the model terms before commercial use.");
            ui.horizontal_wrapped(|ui|{
                for (label,flag) in [("BiRefNet Lite · 192 MB","--subject"),("ViTMatte · 104 MB","--matting")]{
                    if ui.button(format!("Download {label}")).clicked(){self.launch(&["setup",flag],false);}
                }
            });
        });
        ui.collapsing("External editor", |ui| self.editor_controls(ui));
        ui.add_space(5.);
        label(ui, "Save decisions");
        note(
            ui,
            "Write ratings alongside your photos. Existing third-party sidecars are protected.",
        );
        if action(ui, "Write XMP & CSV", has, false) {
            self.launch(&["export", &shoot], false);
        }
        ui.separator();
        label(ui, "Project preferences");
        note(
            ui,
            "Teach future culls which frames you prefer in this shoot.",
        );
        ui.colored_label(
            ui.visuals().error_fg_color,
            "Training replaces this project’s previous preference model.",
        );
        if self.train_confirm {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    self.train_confirm = false;
                }
                if action(ui, "Replace and Train", has, false) {
                    self.train_confirm = false;
                    self.launch(&["taste", "train", &shoot, "--project"], false);
                }
            });
        } else if action(ui, "Train Preferences…", has, false) {
            self.train_confirm = true;
        }
    }
}
