//! Local artwork and fonts from the Horizon Wide identity.
use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Ui};

pub fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!(
        "../../../tools/desktop/icons/App-Primary-256.png"
    ))
    .expect("bundled app icon")
}

pub struct Artwork {
    pub signature: egui::TextureHandle,
    coast: egui::TextureHandle,
}

impl Artwork {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "Inter".into(),
            egui::FontData::from_static(include_bytes!("../Inter-Latin.ttf")).into(),
        );
        fonts
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap()
            .insert(0, "Inter".into());
        fonts.font_data.insert(
            "Instrument Serif".into(),
            egui::FontData::from_static(include_bytes!("../InstrumentSerif-Italic-Latin.ttf"))
                .into(),
        );
        fonts.families.insert(
            FontFamily::Name("Display".into()),
            vec!["Instrument Serif".into()],
        );
        ctx.set_fonts(fonts);
        let texture = |name, bytes: &[u8]| {
            let source = image::load_from_memory(bytes).expect("bundled Horizon PNG");
            let img = if name == "Kehpt" {
                let height = (35. * ctx.pixels_per_point()).round() as u32;
                source
                    .resize(4 * height, height, image::imageops::FilterType::Lanczos3)
                    .into_rgba8()
            } else {
                source.into_rgba8()
            };
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_unmultiplied(size, &img),
                egui::TextureOptions::LINEAR,
            )
        };
        Self {
            signature: texture("Kehpt", include_bytes!("../Signature-Reverse.png")),
            coast: texture("Salt & Dust", include_bytes!("../Coast.png")),
        }
    }

    // Keep the campaign image confined to the empty workspace.
    pub fn cover(&self, ui: &mut Ui) {
        let size = ui.available_size();
        let aspect = size.x / size.y;
        let ratio = self.coast.aspect_ratio();
        let view = egui::vec2((aspect / ratio).min(1.), (ratio / aspect).min(1.));
        let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), view);
        let rect = ui
            .add(
                egui::Image::new(&self.coast)
                    .uv(uv)
                    .fit_to_exact_size(size)
                    .maintain_aspect_ratio(false)
                    .corner_radius(12),
            )
            .rect;
        let painter = ui.painter_at(rect);
        let bottom = rect.left_bottom() + egui::vec2(24., -20.);
        let font = (rect.width() * 0.115).clamp(32., 60.);
        let mut shade = egui::Mesh::default();
        let top = rect.left_bottom() - egui::vec2(0., 180.);
        let dark = Color32::from_black_alpha(205);
        shade.colored_vertex(top, Color32::TRANSPARENT);
        shade.colored_vertex(top + egui::vec2(rect.width(), 0.), Color32::TRANSPARENT);
        shade.colored_vertex(rect.right_bottom() - egui::vec2(0., 12.), dark);
        shade.colored_vertex(rect.left_bottom() - egui::vec2(0., 12.), dark);
        shade.add_triangle(0, 1, 2);
        shade.add_triangle(0, 2, 3);
        painter.add(shade);
        painter.rect_filled(
            egui::Rect::from_min_size(
                rect.left_bottom() - egui::vec2(0., 12.),
                egui::vec2(rect.width(), 12.),
            ),
            egui::CornerRadius {
                nw: 0,
                ne: 0,
                sw: 12,
                se: 12,
            },
            dark,
        );
        let paper = Color32::from_rgb(248, 248, 245);
        painter.text(
            bottom - egui::vec2(0., 24.),
            egui::Align2::LEFT_BOTTOM,
            "Salt & Dust",
            FontId::new(font, FontFamily::Name("Display".into())),
            paper,
        );
        painter.text(
            bottom,
            egui::Align2::LEFT_BOTTOM,
            "Horizon   /   Sample artwork",
            FontId::proportional(13.),
            paper,
        );
    }
}

pub fn tab(ui: &mut Ui, title: &str, active: bool) -> bool {
    let label = RichText::new(title).color(if active {
        Color32::from_rgb(248, 248, 245)
    } else {
        Color32::from_rgb(182, 183, 186)
    });
    ui.add(egui::Button::new(label).fill(if active {
        Color32::from_rgb(45, 46, 48)
    } else {
        Color32::TRANSPARENT
    }))
    .clicked()
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_icon_uses_the_same_horizon_pngs() {
        let ico = include_bytes!("../../../tools/desktop/icon.ico");
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 7, 0]);
        for (index, size) in [16, 24, 32, 48, 64, 128, 256].into_iter().enumerate() {
            let pos = 6 + 16 * index;
            let field = |offset: usize| {
                u32::from_le_bytes(ico[pos + offset..pos + offset + 4].try_into().unwrap()) as usize
            };
            let png =
                std::fs::read(format!("../../tools/desktop/icons/App-Primary-{size}.png")).unwrap();
            assert_eq!(ico[pos] as usize, size % 256);
            assert_eq!(&ico[field(12)..field(12) + field(8)], png);
        }
    }
}
