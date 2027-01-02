//! Application state and transitions between the native workspace and classic tools.
mod delivery;
mod fields;
mod import;
mod jobs;
mod layout;
mod library;
mod reconnect;
mod review;
mod styles;
use super::*;
use canvas::count;
use egui::{vec2, Align, Frame, Layout, Rect, ScrollArea, UiBuilder};
use fields::{browse, field, folder, primary};
use jobs::{Job, Session};
use std::path::Path;
use styles::Grade;
use theme::{basename, bold, card};

#[derive(Clone, Copy, PartialEq)]
enum Motion {
    Off,
    Image,
    Gyro,
}

pub(super) struct Workspace {
    gpu: darkroom::Device,
    navigation: theme::Navigation,
    assistant: assistant::Assistant,
    import_format: usize,
    use_backup: bool,
    import_pairs: import::Pairs,
    import_names: usize,
    import_xmp: bool,
    import_greycard: bool,
    train_confirm: bool,
    switching: bool,
    next_shoot: String,
    new_location: String,
    imported: Vec<String>,
    task: String,

    strip: strip::Strip,
    studio: studio::Studio,
    film: film::Film,
    page: usize,
    shoot: String,
    editor: String,
    editor_copies: String,
    open_original: bool,
    genre: String,
    percent: u32,
    protect_variations: bool,
    protect_brackets: bool,
    pair_raw_jpeg: bool,
    card: String,
    library: String,
    backup: String,
    dest: String,
    name: String,
    fav: String,
    proof_title: String,
    prices: String,
    share_keywords: bool,
    face_search: bool,
    stars: u8,
    format: usize,
    edits: bool,
    track_repairs: bool,
    repair_reference: i64,
    auto_exposure: bool,
    delivery_grade: Grade,
    style: String,
    camera_icc: String,
    examples: Vec<(String, String)>,
    test_pairs: Vec<(String, String)>,
    adaptive: bool,
    room: darkroom::Room,
    remote: String,
    library_grade: Grade,
    search: search::Search,
    video_grade: Grade,
    video_file: String,
    motion: Motion,
    gyro_file: String,
    gyro_timing: delivery::GyroTiming,
    volume: String,
    drive: String,
    deep: bool,
    places: bool,
    recover_drive: bool,
    rename_plan: Option<serde_json::Value>,
    move_review: Option<reconnect::Review>,
    progress: Option<progress::Progress>,
    job: Option<Job>,
    session: Option<Session>,
    message: String,
    error: bool,
    stopped: bool,
    needs_review: bool,
    smoke: bool,
    frames: u32,
}

impl Workspace {
    pub(super) fn new(ctx: &egui::Context, smoke: bool) -> Self {
        theme::install(ctx);
        Self {
            gpu: darkroom::Device::install(ctx),
            navigation: Default::default(),
            assistant: assistant::Assistant::new(ctx),
            import_format: 0,
            use_backup: false,
            import_pairs: Default::default(),
            import_names: 0,
            import_xmp: true,
            import_greycard: false,
            train_confirm: false,
            switching: false,
            next_shoot: String::new(),
            new_location: String::new(),
            imported: Vec::new(),
            task: String::new(),
            strip: Default::default(),
            studio: Default::default(),
            film: Default::default(),
            page: 3,
            shoot: String::new(),
            editor: String::new(),
            editor_copies: String::new(),
            open_original: false,
            genre: "general".into(),
            percent: 25,
            protect_variations: false,
            protect_brackets: false,
            pair_raw_jpeg: false,
            card: String::new(),
            library: String::new(),
            backup: String::new(),
            dest: String::new(),
            name: "Selects".into(),
            fav: String::new(),
            proof_title: "Proofs".into(),
            prices: String::new(),
            share_keywords: false,
            face_search: false,
            stars: 0,
            format: 0,
            edits: true,
            track_repairs: false,
            repair_reference: 1,
            auto_exposure: false,
            delivery_grade: Grade::default(),
            style: String::new(),
            camera_icc: String::new(),
            examples: Vec::new(),
            test_pairs: Vec::new(),
            adaptive: true,
            room: darkroom::Room::new(ctx),
            remote: String::new(),
            library_grade: Grade::default(),
            search: search::Search::default(),
            video_grade: Grade::default(),
            video_file: String::new(),
            motion: Motion::Off,
            gyro_file: String::new(),
            gyro_timing: Default::default(),
            volume: String::new(),
            drive: String::new(),
            deep: false,
            places: false,
            recover_drive: false,
            rename_plan: None,
            move_review: None,
            progress: None,
            job: None,
            session: None,
            message: String::new(),
            error: false,
            stopped: false,
            needs_review: false,
            smoke,
            frames: 0,
        }
    }
}
impl eframe::App for Workspace {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // The canvas and filmstrip share this opaque background. Clearing
        // once avoids shading a second window-sized layer on every drag.
        theme::photo_background(visuals).to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.gpu.shutdown(gl);
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.smoke {
            self.frames += 1;
            if self.frames > 3 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        self.poll(ctx);
        if self.room.tools {
            egui::TopBottomPanel::top("back-to-photos").show(ctx, |ui| {
                if ui
                    .add_enabled(
                        self.job.is_none() && self.session.is_none(),
                        egui::Button::new("Back to photographs"),
                    )
                    .clicked()
                {
                    self.room.tools = false;
                    if !self.shoot.is_empty() {
                        self.room.open(ctx, self.shoot.clone());
                    }
                }
            });
            self.show(ctx);
        } else {
            if !self.smoke {
                self.assistant.update(ctx);
            }
            // Only the operator can set trusted binary locations. Share the same
            // session tools between native Develop and the classic panels.
            self.room.model_tools = self.search.tools.clone();
            let next = self.room.show(ctx, self.assistant.offer().is_some());
            self.search.tools = self.room.model_tools.clone();
            if let Some(page) = next {
                self.page = page;
                self.select_shoot(self.room.root.clone());
                self.room.tools = true;
            }
        }
    }
}
