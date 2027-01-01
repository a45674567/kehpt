//! Shared path pickers and primary actions.
use super::*;
pub(super) fn browse(label: &str, path: &mut String) {
    if let Some(p) = rfd::FileDialog::new().set_title(label).pick_folder() {
        *path = p.display().to_string();
    }
}

pub(super) fn field(ui: &mut Ui, title: &str, path: &mut String, hint: &str, directory: bool) {
    let border = theme::line(ui);
    let row = egui::Frame::new()
        .fill(theme::panel(ui))
        .stroke(egui::Stroke::new(1_f32, border))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - if directory { 96. } else { 0. }).max(90.);
                let focus = ui
                    .vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 3.;
                        let heading = ui.label(RichText::new(title).font(theme::bold(13.)));
                        let input = ui.add(
                            egui::TextEdit::singleline(path)
                                .id_salt(title)
                                .hint_text(RichText::new(hint).color(theme::sub(ui)))
                                .frame(false)
                                .margin(egui::Margin::ZERO)
                                .desired_width(w),
                        );
                        input.labelled_by(heading.id).has_focus()
                    })
                    .inner;
                if directory
                    && ui
                        .button("Browse…")
                        .on_hover_text(format!("Choose {title}"))
                        .clicked()
                {
                    browse(title, path);
                }
                focus
            })
            .inner
        });
    if row.inner {
        ui.painter().rect_stroke(
            row.response.rect,
            10,
            egui::Stroke::new(2_f32, theme::accent(ui)),
            egui::StrokeKind::Inside,
        );
    }
}
pub(super) fn folder(ui: &mut Ui, title: &str, path: &mut String) {
    let hint = match title {
        "Source folder" => "Card, DCIM or a folder of originals",
        "Save photos to" => "Parent folder for dated shoots",
        "Second copy" => "Backup folder on another drive",
        "Destination" => "Parent folder for this delivery",
        "Drive location" => "Folder with the original files",
        "New location" => "Where the files live now",
        "Scan location" => "A whole drive or one folder on it",
        "Original location" => "Shoot folder before the move",
        _ => "Select a folder or paste a path",
    };
    field(ui, title, path, hint, true);
}
pub(super) fn primary(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    action(ui, label, enabled, true)
}
