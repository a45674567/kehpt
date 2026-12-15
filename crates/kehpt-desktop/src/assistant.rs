//! Card discovery only proposes an import. It never sends a copy command.
use crate::engine;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};

#[cfg(target_os = "macos")]
mod menu;

pub const FORMATS: &[(&str, &str)] = &[
    ("2026-06-14", "%Y-%m-%d"),
    ("2026 / 06 / 14", "%Y/%m/%d"),
    ("2026 / 2026-06-14", "%Y/%Y-%m-%d"),
    ("2026 / 06-14", "%Y/%m-%d"),
    ("2026 / 06", "%Y/%m"),
];

#[derive(Clone, Debug)]
pub struct Offer {
    pub card: String,
    pub library: String,
    pub backup: String,
    pub format: usize,
    pub remembered: bool,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Settings {
    // Ignore queued discoveries from before the user forgot or paused offers.
    #[serde(skip)]
    revision: u64,
    paused: bool,
    recent: Vec<Rule>,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
struct Rule {
    source: String,
    library: String,
    backup: String,
    format: String,
}

fn label(card: &str) -> &str {
    Path::new(card)
        .file_name()
        .and_then(|p| p.to_str())
        .unwrap_or(card)
}

fn settings_path() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    Some(PathBuf::from(std::env::var_os(key)?).join(".kehpt/import-assistant.json"))
}

impl Settings {
    fn load(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(&serde_json::to_vec(self)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }

    fn record(&mut self, card: &str, library: &str, backup: &str, format: usize) {
        if self.paused
            || !Path::new(library).is_absolute()
            || (!backup.is_empty() && !Path::new(backup).is_absolute())
        {
            return;
        }
        self.recent.insert(
            0,
            Rule {
                source: label(card).to_owned(),
                library: library.to_owned(),
                backup: backup.to_owned(),
                format: FORMATS[format].1.to_owned(),
            },
        );
        self.recent.truncate(12);
    }

    fn suggest(&self, card: String) -> Offer {
        // Prefer this volume's history. For an unfamiliar card use the most
        // frequent workflow across cards. A tied vote goes to the newest.
        let matches = |r: &Rule| r.source.eq_ignore_ascii_case(label(&card));
        let known = self.recent.iter().any(matches);
        let votes: Vec<_> = self
            .recent
            .iter()
            .filter(|r| !known || matches(r))
            .collect();
        let choice = votes.iter().rev().max_by_key(|r| {
            votes
                .iter()
                .filter(|other| {
                    r.library == other.library
                        && r.backup == other.backup
                        && r.format == other.format
                })
                .count()
        });
        if let Some(rule) = choice.filter(|_| !self.paused) {
            // Never drop a backup silently or resurrect a stale mount.
            if Path::new(&rule.library).is_dir()
                && (rule.backup.is_empty() || Path::new(&rule.backup).is_dir())
            {
                if let Some(format) = FORMATS.iter().position(|f| f.1 == rule.format) {
                    return Offer {
                        card,
                        library: rule.library.clone(),
                        backup: rule.backup.clone(),
                        format,
                        remembered: true,
                    };
                }
            }
        }
        Offer {
            card,
            library: String::new(),
            backup: String::new(),
            format: 0,
            remembered: false,
        }
    }
}

enum Request {
    Check,
    Mounted,
    Configure(Settings),
}

enum Event {
    Cards {
        revision: u64,
        connected: Vec<String>,
        offers: Vec<Offer>,
        manual: bool,
    },
    Failed,
    #[cfg(target_os = "macos")]
    Toggle,
}

fn cards() -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct Cards {
        cards: Vec<String>,
    }
    let output = engine()
        .ok()?
        .args(["import", "--list-cards"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(serde_json::from_slice::<Cards>(&output.stdout).ok()?.cards)
}

fn arrivals(
    settings: &Settings,
    connected: &[String],
    previous: &[String],
    manual: bool,
) -> Vec<Offer> {
    connected
        .iter()
        .filter(|card| manual || !previous.contains(card))
        .map(|card| settings.suggest(card.clone()))
        .collect()
}

fn watch(ctx: egui::Context, mut settings: Settings, rx: Receiver<Request>, tx: Sender<Event>) {
    let mut previous = vec![];
    for request in rx {
        let manual = matches!(request, Request::Check);
        if let Request::Configure(updated) = request {
            if updated.paused {
                previous.clear();
            }
            settings = updated;
            continue;
        }
        if settings.paused && !manual {
            continue;
        }
        let event = if let Some(connected) = cards() {
            let offers = arrivals(&settings, &connected, &previous, manual);
            previous.clone_from(&connected);
            #[cfg(target_os = "macos")]
            if !manual && (!offers.is_empty() || connected.is_empty()) {
                menu::attention(!offers.is_empty());
            }
            Event::Cards {
                revision: settings.revision,
                connected,
                offers,
                manual,
            }
        } else {
            Event::Failed
        };
        if tx.send(event).is_err() {
            break;
        }
        ctx.request_repaint();
    }
}

pub struct Assistant {
    settings: Settings,
    offers: VecDeque<Offer>,
    requests: Sender<Request>,
    events: Receiver<Event>,
    notice: Option<&'static str>,
    settings_error: Option<&'static str>,
}

impl Assistant {
    pub fn new(ctx: &egui::Context) -> Self {
        let (settings, settings_error) = match settings_path().and_then(|p| Settings::load(&p).ok())
        {
            Some(settings) => (settings, None),
            None => (
                Settings {
                    paused: true,
                    ..Default::default()
                },
                Some("Couldn’t read import settings. Card offers are paused."),
            ),
        };
        let (requests, incoming) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let worker_ctx = ctx.clone();
        let prefs = settings.clone();
        #[cfg(target_os = "macos")]
        menu::install(ctx, requests.clone(), tx.clone(), !prefs.paused);
        std::thread::spawn(move || watch(worker_ctx, prefs, incoming, tx));
        let this = Self {
            settings,
            offers: VecDeque::new(),
            requests,
            events,
            notice: None,
            settings_error,
        };
        if cfg!(target_os = "macos") {
            let _ = this.requests.send(Request::Mounted);
        }
        this
    }

    pub fn update(&mut self, _ctx: &egui::Context) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Cards {
                    revision,
                    connected,
                    offers,
                    manual,
                } => {
                    if revision != self.settings.revision || (!manual && !self.enabled()) {
                        self.refresh_menu();
                        continue;
                    }
                    if manual {
                        self.offers.clear();
                        self.notice = connected
                            .is_empty()
                            .then_some("No camera card found. You can choose a folder instead.");
                    }
                    self.offers.retain(|o| connected.contains(&o.card));
                    if !offers.is_empty() {
                        self.notice = None;
                    }
                    self.offers.extend(offers);
                }
                Event::Failed => {
                    self.notice = Some("Couldn’t check for cards. Choose a folder instead.")
                }
                #[cfg(target_os = "macos")]
                Event::Toggle => self.set_enabled(!self.enabled()),
            }
            self.refresh_menu();
        }
    }

    fn refresh_menu(&self) {
        #[cfg(target_os = "macos")]
        menu::refresh(self.enabled(), !self.offers.is_empty());
    }

    pub fn offer(&self) -> Option<&Offer> {
        self.offers.front()
    }

    pub fn dismiss(&mut self) {
        self.offers.pop_front();
        self.refresh_menu();
    }

    pub fn check(&mut self) {
        self.notice = Some("Looking for cards…");
        let _ = self.requests.send(Request::Check);
    }

    pub fn enabled(&self) -> bool {
        !self.settings.paused
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.settings.revision += 1;
        self.settings.paused = !enabled;
        self.offers.clear();
        self.notice = None;
        self.save();
        if enabled && cfg!(target_os = "macos") {
            let _ = self.requests.send(Request::Mounted);
        }
    }

    pub fn forget(&mut self) {
        self.settings.revision += 1;
        self.settings.recent.clear();
        self.notice = None;
        self.offers.clear();
        self.save();
    }

    pub fn has_history(&self) -> bool {
        !self.settings.recent.is_empty()
    }

    pub fn notice(&self) -> Option<&str> {
        self.settings_error.or(self.notice)
    }

    pub fn remember(&mut self, card: &str, library: &str, backup: &str, format: usize) {
        if self.enabled() {
            self.settings.record(card, library, backup, format);
            self.save();
        }
    }

    fn save(&mut self) {
        self.settings_error = settings_path()
            .and_then(|p| self.settings.save(&p).ok())
            .is_none()
            .then_some("Couldn’t save import settings. Changes apply to this session only.");
        let _ = self
            .requests
            .send(Request::Configure(self.settings.clone()));
        self.refresh_menu();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequent_workflow_wins_for_new_cards_but_each_card_keeps_its_own_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().to_str().unwrap();
        let second = dir.path().join("Travel");
        fs::create_dir(&second).unwrap();
        let travel = second.to_str().unwrap();
        let mut settings = Settings::default();
        settings.record("Camera1", library, "", 1);
        settings.record("Camera2", library, "", 1);
        settings.record("Drone", travel, "", 2);
        assert_eq!(settings.suggest("New".into()).format, 1);
        assert_eq!(settings.suggest("/Volumes/DRONE".into()).library, travel);
        settings.record("Drone", library, "", 3);
        assert_eq!(settings.suggest("Drone".into()).format, 3);
    }

    #[test]
    fn settings_persist_only_recent_choices_and_honor_offline_backups_and_pause() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().to_str().unwrap();
        let backup = dir.path().join("Backup");
        let path = dir.path().join("prefs.json");
        let mut settings = Settings::load(&path).unwrap();
        for _ in 0..15 {
            settings.record("/Volumes/Camera", library, backup.to_str().unwrap(), 2);
        }
        settings.save(&path).unwrap();
        let mut loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.recent.len(), 12);
        assert_eq!(loaded.recent[0].source, "Camera");
        let offer = loaded.suggest("Camera".into());
        assert!(!offer.remembered);
        assert!(offer.library.is_empty() && !backup.exists());
        fs::create_dir(&backup).unwrap();
        let offer = loaded.suggest("Camera".into());
        assert!(offer.remembered);
        assert_eq!(Path::new(&offer.backup), backup);
        loaded.paused = true;
        loaded.record("New card", library, "", 0);
        assert_eq!(loaded.recent[0].source, "Camera");
        assert!(!loaded.suggest("Camera".into()).remembered);
        loaded.recent.clear();
        loaded.save(&path).unwrap();
        let forgotten = Settings::load(&path).unwrap();
        assert!(forgotten.paused && forgotten.recent.is_empty());
    }

    #[test]
    fn mount_notices_only_offer_new_cards_until_manual_check_or_remount() {
        let settings = Settings::default();
        let both = ["Camera".to_owned(), "Drone".to_owned()];
        assert!(arrivals(&settings, &both, &both, false).is_empty());
        assert_eq!(arrivals(&settings, &both, &both, true).len(), 2);
        let new = arrivals(&settings, &both, &both[..1], false);
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].card, "Drone");
        assert!(!new[0].remembered);
    }
}
