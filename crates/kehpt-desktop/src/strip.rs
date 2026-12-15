//! A read-only look at a shoot's cached frames. The selected thumbnail only
//! changes the cover. Decisions, ratings and delivery stay in the engine.
use crate::{engine, ACCENT};
use eframe::egui::{self, ColorImage, Context, TextureHandle, Ui};
use std::{
    io::Read,
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

type Frames = Vec<(String, ColorImage)>;

fn thumbnail(path: &Path) -> Option<ColorImage> {
    if path.is_symlink() || !path.is_file() {
        return None;
    }
    let mut buf = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(4 * 1024 * 1024)
        .read_to_end(&mut buf)
        .ok()?;
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(buf), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1600);
    limits.max_image_height = Some(1600);
    reader.limits(limits);
    let img = reader.decode().ok()?.into_rgb8();
    Some(ColorImage::from_rgb(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}

fn load(shoot: &str) -> Option<Frames> {
    let output = engine()
        .ok()?
        .args(["previews", "--", shoot])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).ok()?;
    Some(
        rows.into_iter()
            .take(6)
            .filter_map(|row| {
                let name = row["filename"].as_str()?.to_owned();
                let path = Path::new(row["preview_path"].as_str()?);
                Some((name, thumbnail(path)?))
            })
            .collect(),
    )
}

#[derive(Default)]
pub struct Strip {
    shoot: String,
    scheduled: Option<Instant>,
    pending: Option<Receiver<Frames>>,
    frames: Vec<(String, TextureHandle)>,
    current: usize,
}

impl Strip {
    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, ctx: &Context, shoot: &str) {
        if self.shoot != shoot {
            self.invalidate();
            if shoot.is_empty() {
                return;
            }
            self.shoot = shoot.to_owned();
            self.scheduled = Some(Instant::now() + Duration::from_millis(400));
        }
        if let Some(at) = self.scheduled {
            if at > Instant::now() {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
                return;
            }
            self.scheduled = None;
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            let folder = self.shoot.clone();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(load(&folder).unwrap_or_default());
                repaint.request_repaint();
            });
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(images) => {
                    self.frames = images
                        .into_iter()
                        .map(|(name, img)| {
                            (
                                name,
                                ctx.load_texture("Cached frame", img, egui::TextureOptions::LINEAR),
                            )
                        })
                        .collect();
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => (),
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
            }
        }
    }

    pub fn available(&self) -> bool {
        !self.frames.is_empty()
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let size = ui.available_size();
        let tile = ((size.x - 5. * 8.) / 6.).min(96.);
        let (name, photo) = &self.frames[self.current];
        let title = Path::new(&self.shoot)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Project previews");
        ui.add(egui::Label::new(egui::RichText::new(title).size(20.)).truncate());
        ui.add(egui::Label::new(name).truncate())
            .on_hover_text(name);
        let zone = egui::vec2(size.x, (ui.available_height() - tile * 0.72 - 16.).max(40.));
        ui.allocate_ui_with_layout(
            zone,
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.add(
                    egui::Image::new(photo)
                        .fit_to_exact_size(zone)
                        .corner_radius(8),
                );
            },
        );
        ui.horizontal(|ui| {
            for (n, (label, thumb)) in self.frames.iter().enumerate() {
                let selected = n == self.current;
                let response = ui.add(
                    egui::ImageButton::new(
                        egui::Image::new(thumb)
                            .fit_to_exact_size(egui::vec2(tile - 6., tile * 0.66 - 6.)),
                    )
                    .frame(false)
                    .selected(selected),
                );
                if selected {
                    ui.painter().rect_stroke(
                        response.rect.expand(2.),
                        5.,
                        egui::Stroke::new(1.5_f32, ACCENT),
                        egui::StrokeKind::Outside,
                    );
                }
                if response.on_hover_text(label).clicked() {
                    self.current = n;
                }
            }
        });
    }
}
