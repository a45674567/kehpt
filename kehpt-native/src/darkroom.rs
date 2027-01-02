//! A single selection lives through library, culling, editing and delivery.
//! Only the engine reads or changes project files. Texture work is bounded.
mod adjustments;
mod archive;
mod assisted;
mod automatic;
mod balance;
mod bursts;
mod colour;
mod conflict;
mod crop;
mod decisions;
mod delivery;
mod detail;
mod filters;
mod icons;
mod import_check;
mod library;
mod library_index;
mod local;
mod missing;
mod navigation;
mod ordering;
mod panels;
mod pick_check;
mod pictures;
pub(crate) use pictures::gpu::Device;
mod pins;
mod preset_review;
mod preview;
mod proof_review;
mod reconnect;
mod rejects;
#[cfg(test)]
mod reopen;
mod restore;
mod review_history;
mod scopes;
mod sidebars;
mod stacks;
mod sync;
mod variations;
mod welcome;
use super::{egui, engine, progress, theme};
use egui::{Color32, Context, Key, RichText, Ui};
use filters::Filters;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{Seek, Write},
    path::PathBuf,
    process::Stdio,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Drawer {
    #[default]
    Presets,
    Versions,
    History,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Module {
    #[default]
    Library,
    Cull,
    Develop,
    Deliver,
}
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum View {
    #[default]
    Grid,
    Loupe,
    Compare,
    Survey,
}
#[derive(Default, PartialEq, Eq)]
enum Source {
    #[default]
    All,
    Folder(String),
    Album(String),
    Review {
        skipped_only: bool,
    },
    Picked,
    Rejected,
    Offline,
    Client,
    Suggested,
    SecondLook,
    Burst(i64),
    Stack(i64),
    Copies(Option<u64>),
    Variations(Option<variations::Kind>),
}
enum Task {
    Archive,
    Discover,
    Suggest,
    Neutral(usize, Value),
    FilmBase(usize, Value),
    Colour(usize, local::ColourTarget, Value),
    Mask(usize, Option<usize>, Value),
    Setup,
    Open,
    Decisions,
    DecisionsSaved(i64),
    ImportCheck,
    Restore,
    Restored(String),
    Reconnect,
    Reconnected(usize),
    Plan,
    Missing,
    LocateCatalog,
    CaptureTimes,
    CheckAlignment,
    SaveAlignment,
    RemoveAlignment,
    CameraModels(usize, Option<usize>),
    Copy,
    Save(usize),
    Retouched,
    ExportQueue,
    Deliveries,
    CheckBatch(u64),
    Deliver,
    Export,
    Presets,
}
struct Job {
    kind: Task,
    progress: progress::Progress,
    rx: Receiver<Result<(Value, library_index::Index), String>>,
}
#[derive(Default)]
struct Migration {
    path: String,
    destination: String,
    map: BTreeMap<String, String>,
    preset_folders: BTreeMap<String, bool>,
    plan: Value,
    catalog_review: Value,
    resume: bool,
    refresh: bool,
    reference: bool,
    no_installed: bool,
    open: bool,
}
#[derive(Default)]
pub(super) struct Room {
    pub tools: bool,
    pub(super) model_tools: crate::search::Tools,
    pub root: String,
    module: Module,
    view: View,
    job: Option<Job>,
    photos: Vec<Value>,
    index: library_index::Index,
    order: ordering::Order,
    info: Value,
    discovered: Value,
    recent: Vec<String>,
    migration: Migration,
    archive: Option<archive::Review>,
    decisions: Option<decisions::Review>,
    rejects: Option<rejects::Review>,
    import_check: import_check::Review,
    restore: Option<restore::Review>,
    reconnect: Option<reconnect::Review>,
    conflict: Option<conflict::Review>,
    sync: sync::State,
    local: local::Local,
    colour: colour::Panel,
    assisted: assisted::Assisted,
    pick_check: Option<pick_check::Check>,
    crop: Option<crop::Editor>,
    delivery: delivery::Delivery,
    client: std::collections::HashSet<usize>,
    active: usize,
    reference: Option<usize>,
    group_return: Option<bursts::Queue>,
    stack_browser: Option<stacks::Browser>,
    visible: Vec<usize>,
    source: Source,
    query: String,
    filters: Filters,
    filters_open: bool,
    message: String,
    fault: String,
    pending: VecDeque<usize>,
    last_change: Option<Instant>,
    blocked: bool,
    pictures: pictures::Cache,
    preview_settings: Option<preview::Dialog>,
    missing_review: Option<missing::Review>,
    preset_review: Option<preset_review::Review>,
    detail: detail::Detail,
    zoom: f32,
    before: bool,
    clipping: bool,
    sensitivity: kehpt_render::focus::Sensitivity,
    pins: pins::Pins,
    cell: f32,
    layout: sidebars::Layout,
    left: bool,
    right: bool,
    info_open: bool,
    hide_strip: bool,
    drawer: Drawer,
    hidden: bool,
    lightbox: bool,
    scroll: bool,
    grid_scroll: bool,
    tools_page: Option<usize>,
    preset_filter: String,
    snapshot: String,
    auto: bool,
    review_history: review_history::History,
    high: bool,
    changes: Vec<(usize, Value)>,
    redo: Vec<(usize, Value)>,
}
fn val(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or_default()
}
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
// Only linked rows have both a verified source and an explicitly absent
// file stamp. Sparse thumbnail requests may omit the stamp entirely.
fn offline_original(row: &Value) -> bool {
    row["source"].is_string() && row.get("stamp").is_some_and(Value::is_null)
}

fn base(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}
fn accent(ui: &Ui) -> Color32 {
    ui.visuals().strong_text_color()
}
fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.);
    ui.label(RichText::new(title).font(theme::bold(14.)));
    ui.add_space(3.);
}
fn recent_file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os(if cfg!(windows) {
            "USERPROFILE"
        } else {
            "HOME"
        })?)
        .join(".kehpt/recent-projects.json"),
    )
}
fn call(
    args: &[String],
    data: Option<&Value>,
    status: &progress::Progress,
    tools: Option<&crate::search::Tools>,
) -> Result<Vec<u8>, String> {
    let f = || -> std::io::Result<_> {
        let mut cmd = if let Some(tools) = tools {
            tools.command(args)?
        } else {
            engine()?
        };
        cmd.args(args);
        if let Some(row) = data {
            // An anonymous input file lets Progress drain stderr concurrently
            // even for a selection larger than a pipe buffer.
            if args.get(1).is_some_and(|sub| {
                matches!(
                    sub.as_str(),
                    "deliver" | "mask" | "decisions" | "capture-times" | "clock-alignment"
                )
            }) {
                let mut refs = tempfile::tempfile()?;
                serde_json::to_writer(&mut refs, row)?;
                refs.rewind()?;
                cmd.stdin(refs);
                return status.run(&mut cmd);
            }
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let written = child
                .stdin
                .take()
                .unwrap()
                .write_all(row.to_string().as_bytes());
            let out = child.wait_with_output()?;
            if out.status.success() {
                written?;
            }
            Ok(out)
        } else {
            status.run(&mut cmd)
        }
    };
    let out = f().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr)
            .trim()
            .trim_start_matches("Error: ")
            .to_owned())
    }
}
impl Room {
    pub(super) fn new(ctx: &Context) -> Self {
        ctx.set_theme(egui::ThemePreference::Dark);
        preview::Preferences::load(ctx);
        let recent = recent_file()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        let mut room = Self {
            recent,
            layout: sidebars::Layout::load(
                recent_file().map(|p| p.with_file_name("workspace.json")),
            ),
            cell: 235.,
            left: true,
            right: true,
            ..Self::default()
        };
        match std::env::args_os().nth(1).map(PathBuf::from) {
            Some(path) if path.is_dir() => room.open(ctx, path.display().to_string()),
            Some(path) if path.extension().is_some_and(|s| s == "lrcat") => {
                room.migration.begin(path)
            }
            _ => room.start(ctx, Task::Discover, vec!["discover".into()], None),
        }
        room
    }
    fn start(&mut self, ctx: &Context, kind: Task, mut args: Vec<String>, data: Option<Value>) {
        if self.job.is_some() {
            return;
        }
        if !matches!(kind, Task::Setup | Task::ImportCheck) {
            args.insert(0, "project".into());
        }
        let tools = self.model_tools.clone();
        self.fault.clear();
        let progress = progress::Progress::new(&args);
        let status = progress.clone();
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let opening = matches!(
            kind,
            Task::Open | Task::Restored(_) | Task::Reconnected(_) | Task::DecisionsSaved(_)
        );
        std::thread::spawn(move || {
            let output = call(&args, data.as_ref(), &status, Some(&tools))
                .and_then(|s| serde_json::from_slice::<Value>(&s).map_err(|e| e.to_string()))
                .map(|value| {
                    let index = if opening {
                        library_index::Index::new(
                            value["photos"].as_array().map_or(&[], Vec::as_slice),
                        )
                    } else {
                        library_index::Index::default()
                    };
                    (value, index)
                });
            let _ = tx.send(output);
            wake.request_repaint();
        });
        self.job = Some(Job { kind, progress, rx });
    }
    pub(super) fn open(&mut self, ctx: &Context, path: String) {
        if self.ready() {
            self.start(ctx, Task::Open, vec!["open".into(), path], None)
        }
    }
    fn linked_project(&self) -> bool {
        self.info["project"]["storage"] == "referenced"
    }
    fn ready(&self) -> bool {
        self.job.is_none() && self.pending.is_empty() && !self.blocked && !self.sync.running()
    }
    fn loaded(&mut self, info: Value, index: library_index::Index) {
        self.install_project(info, index, recent_file());
    }
    fn install_project(
        &mut self,
        mut info: Value,
        index: library_index::Index,
        recent_path: Option<PathBuf>,
    ) {
        self.index = index;
        self.order = Default::default();
        self.stack_browser = None;
        self.missing_review = None;
        self.root = string(&info, "root").to_owned();
        self.photos = info["photos"]
            .take()
            .as_array_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        self.recent.retain(|p| p != &self.root);
        self.recent.insert(0, self.root.clone());
        self.recent.truncate(6);
        if let Some(p) = recent_path {
            if let Some(parent) = p.parent() {
                let _ = std::fs::create_dir_all(parent);
                if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(parent) {
                    if serde_json::to_writer(tmp.as_file_mut(), &self.recent).is_ok() {
                        let _ = tmp.persist(p);
                    }
                }
            }
        }
        self.archive = None;
        self.decisions = None;
        self.rejects = None;
        self.preset_review = None;
        self.import_check = Default::default();
        self.restore = None;
        self.reconnect = None;
        self.conflict = None;
        self.info = info;
        self.colour.cancel_target();
        self.pictures = Default::default();
        self.pins = Default::default();
        self.sync = Default::default();
        self.detail = Default::default();
        self.active = 0;
        self.reference = None;
        self.review_history = Default::default();
        self.changes.clear();
        self.redo.clear();
        self.query.clear();
        self.filters = Filters::default();
        self.filters_open = false;
        self.hidden = false;
        self.zoom = 1.;
        self.snapshot.clear();
        self.source = Source::All;
        self.select_module(Module::Library);
        self.filter();
        self.message = format!(
            "{} versions  ·  {} presets",
            self.photos.len(),
            self.info["presets"].as_array().map_or(0, Vec::len)
        );
        self.migration = Default::default();
        self.delivery = Default::default();
        self.client.clear();
        self.pick_check = None;
        self.crop = None;
        self.assisted = assisted::Assisted::new(&self.photos);
    }
    fn poll(&mut self, ctx: &Context) {
        let event = self.job.as_ref().and_then(|j| match j.rx.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("Engine stopped unexpectedly".into())),
        });
        if let Some(outcome) = event {
            let job = self.job.take().unwrap();
            match outcome {
                Err(e) => {
                    if matches!(job.kind, Task::LocateCatalog) {
                        self.migration.catalog_review = Value::Null;
                    }
                    if matches!(job.kind, Task::Plan | Task::Copy) {
                        let saved = matches!(job.kind, Task::Copy) && job.progress.has_checkpoint();
                        self.migration.interrupted(saved);
                        if saved
                            && self.root == self.migration.destination
                            && self.info["project"].is_object()
                        {
                            self.info["project"]["complete"] = json!(false);
                        }
                    }
                    if let Task::Save(i) = job.kind {
                        if !self.pending.contains(&i) {
                            self.pending.push_front(i)
                        }
                        self.blocked = true;
                    }
                    if matches!(job.kind, Task::Copy)
                        && job.progress.has_checkpoint()
                        && job.progress.stopped()
                    {
                        self.message =
                            "Migration paused. Check the remaining changes before resuming.".into();
                    } else if matches!(job.kind, Task::Deliver)
                        && job.progress.stopped()
                        && self.delivery.can_resume()
                    {
                        self.message =
                            "Stopped before publishing. Check Saved batches to resume.".into();
                        self.fetch_queue(ctx, None);
                    } else {
                        self.fault = e;
                    }
                }
                Ok((value, index)) => match job.kind {
                    Task::Archive => {
                        if let Some(review) = &mut self.archive {
                            review.receive(value);
                        }
                    }
                    Task::Suggest => self.receive_suggestions(value),
                    Task::Colour(i, target, previous) => {
                        self.receive_colour(i, target, previous, value)
                    }
                    Task::Neutral(i, previous) => self.receive_balance(i, previous, value),
                    Task::FilmBase(i, previous) => self.receive_film_base(i, previous, value),
                    Task::Mask(i, refine, previous) => {
                        self.receive_mask(i, refine, previous, value)
                    }
                    Task::Setup => self.message = "Mask model verified".into(),
                    Task::Open => self.loaded(value, index),
                    Task::Decisions if value["written"] == true => self.start(
                        ctx,
                        Task::DecisionsSaved(val(&value, "saved")),
                        vec!["open".into(), self.root.clone()],
                        None,
                    ),
                    Task::Decisions => self.decisions = Some(decisions::Review::new(value)),
                    Task::DecisionsSaved(n) => {
                        self.loaded(value, index);
                        self.message = if n == 1 {
                            "Saved 1 classic decision".into()
                        } else {
                            format!("Saved {n} classic decisions")
                        };
                    }
                    Task::ImportCheck => self.import_check.receive(value, &self.photos),
                    Task::Restore if value["written"] == true => {
                        self.start(
                            ctx,
                            Task::Restored(string(&value, "path").to_owned()),
                            vec!["open".into(), self.root.clone()],
                            None,
                        );
                    }
                    Task::Restore => self.restore = Some(restore::Review::new(value)),
                    Task::Restored(path) => {
                        self.loaded(value, index);
                        if let Some(i) = self.photos.iter().position(|p| p["path"] == path) {
                            self.select(i);
                            self.message = format!("Restored edits for {path}");
                        } else {
                            self.fault =
                                format!("The restored photo is unavailable. Check {path}.");
                        }
                    }
                    Task::Reconnect => {
                        if value["written"] == true {
                            let count = value["matches"].as_array().map_or(0, Vec::len);
                            self.start(
                                ctx,
                                Task::Reconnected(count),
                                vec!["open".into(), self.root.clone()],
                                None,
                            );
                        } else {
                            self.reconnect = Some(reconnect::Review::new(value));
                        }
                    }
                    Task::Reconnected(count) => {
                        self.loaded(value, index);
                        self.message = if count == 1 {
                            "Reconnected edits for 1 photo".into()
                        } else {
                            format!("Reconnected edits for {count} photos")
                        };
                    }
                    Task::Discover => self.discovered = value,
                    Task::Save(i) if value["conflict"].is_string() => self.review_save(i, value),
                    Task::Save(i) if value["resolved"].is_string() => self.accept_save(i, value),
                    Task::Save(i) => {
                        self.photos[i]["source"] = value["source"].clone();
                        self.photos[i]["revision"] = value["revision"].clone();
                        if value["history"].is_array() {
                            self.photos[i]["history"] = value["history"].clone();
                        }
                        let row = self.photos[i].as_object_mut().unwrap();
                        row.remove("new");
                        row.remove("from_classic");
                        self.message = "Saved beside original".into();
                    }
                    Task::Presets => {
                        self.info["presets"] = value["presets"].clone();
                        self.info["presetReview"] = value["presetReview"].clone();
                        self.preset_review = None;
                        self.preset_filter.clear();
                        self.message = "Presets saved in this project".into();
                    }
                    Task::Retouched => self.receive_retouch(value),
                    Task::ExportQueue => self.receive_queue(value),
                    Task::Deliveries => self.receive_history(value),
                    Task::CheckBatch(generation) => self.delivery.checked(generation, value),
                    Task::Deliver => {
                        self.message = format!("{} JPEGs verified", value["count"]);
                        self.delivery.finished = value;
                    }
                    Task::Export => {
                        self.message = format!("Saved {}", string(&value, "output"));
                        if let Some(warning) = value["editor_warning"].as_str() {
                            self.fault = warning.to_string();
                        }
                        self.delivery.finished = value;
                    }
                    Task::Missing => self.missing_review = Some(missing::Review::new(&value, true)),
                    Task::LocateCatalog => self.catalog_checked(value),
                    Task::CaptureTimes => self.receive_times(value),
                    Task::CheckAlignment => self.review_alignment(value),
                    Task::SaveAlignment | Task::RemoveAlignment => self.alignment_written(value),
                    Task::CameraModels(target, reference) => {
                        self.receive_models(value, target, reference)
                    }
                    Task::Plan => self.migration.plan = value,
                    Task::Copy => {
                        self.migration = Default::default();
                        self.open(ctx, string(&value, "root").to_owned());
                    }
                },
            }
        }
        self.advance_sync(ctx);
        if self.job.is_none() && !self.pending.is_empty() && !self.blocked {
            if self
                .last_change
                .is_some_and(|t| t.elapsed() < Duration::from_millis(280))
            {
                ctx.request_repaint_after(Duration::from_millis(100));
            } else if let Some(i) = self.pending.pop_front() {
                self.start(
                    ctx,
                    Task::Save(i),
                    vec![
                        "save".into(),
                        self.root.clone(),
                        "--review-conflicts".into(),
                    ],
                    Some(self.photos[i].clone()),
                );
            }
        }
        if let Some(j) = &self.job {
            if !matches!(j.kind, Task::Save(_) | Task::Discover) {
                j.progress.show(ctx)
            }
            ctx.request_repaint_after(Duration::from_millis(160));
        }
        if !self.ready() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message = "Wait for pending changes before closing".into();
        }
    }
    fn select_module(&mut self, m: Module) {
        self.colour.cancel_target();
        self.local.reset();
        self.module = m;
        self.restore_sidebars();
        self.info_open = false;
        self.drawer = Drawer::Presets;
        self.view = if m == Module::Library {
            View::Grid
        } else {
            View::Loupe
        };
        self.scroll = true;
        self.grid_scroll = true;
        self.before = false;
    }
    fn select(&mut self, i: usize) {
        if i != self.active {
            self.colour.cancel_target();
            self.pictures
                .select_loupe(self.photos.get(self.active), self.photos.get(i));
            if self.module == Module::Develop && self.view == View::Loupe {
                if let Some(row) = self.photos.get(i) {
                    self.pictures.trace_input(i, &row["settings"], "select");
                }
            }
            self.pins = Default::default();
            self.local.reset();
        }
        self.active = i;
        self.before = false;
        self.scroll = true;
        self.grid_scroll = true;
    }
    fn pin_reference(&mut self) {
        if self.variation_queue() {
            self.message = "Variations pairs each frame automatically. Choose a different queue to pin a photo.".into();
            return;
        }
        if self.visible_position(self.active).is_ok() {
            self.reference = Some(self.active);
            self.view = View::Compare;
            self.ensure_candidate();
        }
    }
    fn comparison(&self, pos: usize) -> Vec<usize> {
        if let Some(anchor) = self.variation_reference() {
            return vec![anchor, self.active];
        }
        let reference = self
            .reference
            .unwrap_or_else(|| self.visible[(pos + 1) % self.visible.len()]);
        if reference == self.active {
            vec![self.active]
        } else {
            vec![reference, self.active]
        }
    }
    fn step_target(&self, delta: isize) -> Option<usize> {
        let pos = self.visible_position(self.active).ok()?;
        let mut next = pos.saturating_add_signed(delta).min(self.visible.len() - 1);
        if self.is_reference(self.visible[next]) {
            next = next.checked_add_signed(delta)?;
        }
        self.visible.get(next).copied()
    }
    fn step(&mut self, delta: isize) {
        if let Some(i) = self.step_target(delta) {
            self.select(i);
        }
    }
    fn dirty(&mut self) {
        self.dirty_version(self.active);
    }
    fn dirty_version(&mut self, i: usize) {
        self.delivery.invalidate();
        self.last_change = Some(Instant::now());
        if !self.pending.contains(&i) {
            self.pending.push_back(i);
        }
        self.message = "Saving…".into();
    }
    fn adjust(&mut self, next: Value) {
        self.adjust_version(self.active, next);
    }
    fn adjust_version(&mut self, i: usize, next: Value) {
        if self.photos[i]["legacy"] == true {
            return;
        }
        let old = self.photos[i]["settings"].clone();
        if old == next {
            return;
        }
        if self.changes.last().is_none_or(|(id, _)| *id != i)
            || self
                .last_change
                .is_none_or(|t| t.elapsed() > Duration::from_millis(350))
        {
            if self.changes.len() >= 80 {
                self.changes.remove(0);
            }
            self.changes.push((i, old));
        }
        self.redo.clear();
        if self.module == Module::Develop && self.view == View::Loupe && i == self.active {
            self.pictures.trace_input(i, &next, "edit");
        }
        self.photos[i]["settings"] = next;
        self.before = false;
        self.dirty_version(i);
    }
    fn undo(&mut self, redo: bool) {
        let i = self.active;
        let (from, to) = if redo {
            (&mut self.redo, &mut self.changes)
        } else {
            (&mut self.changes, &mut self.redo)
        };
        if let Some(index) = from.iter().rposition(|(id, _)| *id == i) {
            let (_, prior) = from.remove(index);
            to.push((i, std::mem::replace(&mut self.photos[i]["settings"], prior)));
            self.dirty();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn room() -> Room {
        let mut room = Room {
            photos: vec![
                json!({"path":"Beach/a.jpg","star":3,"settings":{},"keywords":["Coast"],"collections":["Final"]}),
                json!({"path":"Beach/b.jpg","star":4,"settings":{},"flag":1}),
                json!({"path":"Beachside/c.jpg","star":5,"settings":{},"legacy":true}),
            ],
            ..Default::default()
        };
        room.filter();
        room
    }
    #[test]
    fn compare_keeps_a_distinct_pinned_reference() {
        let mut r = room();
        r.select(1);
        r.pin_reference();
        assert_eq!(r.comparison(2), [1, 2]);
        r.step(-1);
        assert_eq!(r.comparison(0), [1, 0]);
        r.step(1);
        assert_eq!(r.active, 2);
        r.pin_reference();
        assert_eq!(r.comparison(0), [2, 0]);
        r.visible = vec![2];
        r.select(2);
        assert_eq!(r.comparison(0), [2]);
        assert!(r.pending.is_empty());
    }
    #[test]
    fn modules_keep_the_selection_and_queue_the_correct_version() {
        let mut r = room();
        r.source = Source::Folder("Beach".into());
        r.filter();
        assert_eq!(r.visible, [0, 1]);
        r.select_module(Module::Cull);
        r.auto = true;
        r.decision("star", json!(5));
        assert_eq!(r.active, 1);
        r.select_module(Module::Develop);
        r.adjust(json!({"exposure":1.0}));
        r.undo(false);
        assert_eq!(r.photos[1]["settings"], json!({}));
        r.undo(true);
        assert_eq!(r.photos[1]["settings"]["exposure"], 1.0);
        assert_eq!(r.photos[0]["star"], 5);
        assert_eq!(r.pending, VecDeque::from([0, 1]));
        assert!(!r.ready());
        r.select_module(Module::Deliver);
        assert_eq!(r.active, 1);
    }
    #[test]
    fn source_search_and_rating_filters_intersect() {
        let mut r = room();
        r.source = Source::Album("Final".into());
        r.query = "coast".into();
        r.filter();
        assert_eq!(r.visible, [0]);
        r.filters = Filters::at_least(4);
        r.filter();
        assert!(r.visible.is_empty());
        r.source = Source::Picked;
        r.query.clear();
        r.filter();
        assert_eq!(r.visible, [1]);
        r.decision("flag", json!(0));
        assert!(r.visible.is_empty());
        r.decision("star", json!(0));
        assert_eq!(r.photos[0]["star"], 3);
    }
    #[test]
    fn legacy_adjustments_are_protected() {
        let mut r = room();
        r.select(2);
        r.adjust(json!({"exposure":2.0}));
        r.decision("flag", json!(1));
        assert!(r.ready());
        assert_eq!(r.photos[2]["settings"], json!({}));
    }
}
