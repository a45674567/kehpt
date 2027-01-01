//! Shot numbers stay attached to their original pictures until the revision
//! is saved. Keep the checked timeline untouched while the user tries a cut.
use super::{action, egui, label, note, theme, Film, Path, Ui};
use serde_json::{json, Value};

pub(super) struct Draft {
    shots: Vec<[u32; 3]>,
    selected: usize,
    pub(super) cursor: u32,
}

impl Draft {
    pub(super) fn new(shots: &[[u32; 3]], frame: u32) -> Self {
        let selected = shots
            .iter()
            .enumerate()
            .filter(|(_, s)| (s[0]..s[1]).contains(&frame))
            .max_by_key(|(_, s)| s[2])
            .map(|(i, _)| i)
            .unwrap_or_else(|| {
                shots
                    .partition_point(|s| s[0] <= frame)
                    .min(shots.len() - 1)
            });
        Self {
            shots: shots.to_vec(),
            selected,
            cursor: shots[selected][0],
        }
    }

    pub(super) fn start(&self) -> u32 {
        self.shots[self.selected][0]
    }

    pub(super) fn frames(&self) -> u32 {
        self.shots.iter().map(|s| s[1]).max().unwrap()
    }

    pub(super) fn play_range(&self) -> (u32, u32) {
        let end = self.frames();
        (
            if self.cursor >= end - 1 {
                self.start()
            } else {
                self.cursor
            },
            end,
        )
    }

    fn conflict(&self) -> Option<String> {
        let mut order: Vec<_> = self.shots.iter().enumerate().collect();
        order.sort_unstable_by_key(|(_, s)| **s);
        let mut live = Vec::<(usize, u32, u32)>::new();
        for (i, &[start, end, track]) in order {
            live.retain(|&(_, until, _)| start < until);
            if let Some((other, _, _)) = live.iter().find(|s| s.2 == track) {
                return Some(format!("Shots {} and {} overlap on track {track}. Move one to another track or adjust its timing.",other+1,i+1));
            }
            if live.len() == 4 {
                return Some(format!(
                    "Shot {} makes five layers at frame {start}. Keep at most four shots active.",
                    i + 1
                ));
            }
            live.push((i, end, track));
        }
        None
    }

    pub(super) fn edits(&self, original: &[[u32; 3]]) -> Vec<Value> {
        self.shots.iter().zip(original).enumerate()
            .filter(|(_, (shot, base))| shot != base)
            .map(|(i, (&[at, end, track], _))| {
                json!({"shot":i+1, "at":at, "duration":end-at, "track":track})
            }).collect()
    }

    fn controls(&mut self, ui: &mut Ui, original: &[[u32; 3]], limit: u32) {
        let frames = self.frames();
        label(ui, "Edit Shots");
        note(
            ui,
            format!("{frames} frames   ·   Select a shot on the timeline or enter its number."),
        );
        Film::chart(
            ui,
            &self.shots,
            frames,
            &mut self.cursor,
            Some(&mut self.selected),
        );
        ui.horizontal_wrapped(|ui| {
            let mut number = self.selected + 1;
            let count = self.shots.len();
            ui.add(
                egui::DragValue::new(&mut number)
                    .range(1..=count)
                    .prefix("Shot ")
                    .suffix(format!(" of {count}")),
            );
            self.selected = number - 1;
            if action(ui, "Previous", self.selected > 0, false) {
                self.selected -= 1;
            }
            if action(ui, "Next", self.selected + 1 < count, false) {
                self.selected += 1;
            }
        });
        let i = self.selected;
        let [mut at, end, mut track] = self.shots[i];
        let mut duration = end - at;
        ui.push_id(("shot", i), |ui| {
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut at)
                            .range(0..=limit - duration)
                            .prefix("Start "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut duration)
                            .range(1..=limit - at)
                            .prefix("Length ")
                            .suffix(" frames"),
                    );
                    ui.add(egui::DragValue::new(&mut track).prefix("Track "));
                });
                self.shots[i] = [at, at + duration, track];
                note(
                    ui,
                    format!(
                        "Frames {at}–{}   ·   Higher tracks appear in front.",
                        at + duration - 1
                    ),
                );
                if action(ui, "Reset Shot", self.shots[i] != original[i], false) {
                    self.shots[i] = original[i];
                }
            });
        });
        note(ui,"Other shots and markers stay in place. Effects move with the shot and keep their original timing.");
    }
}

impl Film {
    pub(super) fn changes_dir(&self, shots: &[Value]) -> std::io::Result<tempfile::TempDir> {
        let dir = tempfile::tempdir()?;
        let changes = dir.path().join("changes.json");
        std::fs::write(
            &changes,
            json!({"revision":self.revision,"shots":shots}).to_string(),
        )?;
        Ok(dir)
    }

    fn revision_job(&mut self, out: &Path, shots: Vec<Value>) -> std::io::Result<Vec<String>> {
        let dir = self.changes_dir(&shots)?;
        let changes = dir.path().join("changes.json");
        let mut args = self.job("revise");
        args.extend([changes.display().to_string(), out.display().to_string()]);
        self.pending = Some(dir);
        Ok(args)
    }

    pub(super) fn edit_controls(
        &mut self,
        ui: &mut Ui,
        tools: &super::Tools,
    ) -> Option<Vec<String>> {
        let draft = self.draft.as_mut()?;
        let before = (draft.selected, draft.shots[draft.selected]);
        draft.controls(ui, &self.spans, self.project_rate?.limit());
        if before != (draft.selected, draft.shots[draft.selected]) {
            draft.cursor = draft.start();
            self.player = None;
            self.preview = None;
        }
        let changed = draft
            .shots
            .iter()
            .zip(&self.spans)
            .filter(|(a, b)| a != b)
            .count();
        let conflict = draft.conflict();
        if let Some(message) = &conflict {
            ui.colored_label(ui.visuals().error_fg_color, message);
        } else {
            note(
                ui,
                format!(
                    "{} of {} shots changed. Save a new timeline beside the original.",
                    changed,
                    self.spans.len()
                ),
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(conflict.is_none(), |ui| self.transport(ui, tools));
            if ui.button("Cancel").clicked() {
                self.player = None;
                self.preview = None;
                self.draft = None;
                self.warning.clear();
                return None;
            }
            if action(
                ui,
                "Save Revision…",
                changed > 0 && conflict.is_none(),
                true,
            ) {
                self.player = None;
                let parent = Path::new(&self.project).parent()?;
                let out = rfd::FileDialog::new()
                    .set_directory(parent)
                    .set_file_name("Revision.json")
                    .add_filter("Film timeline", &["json"])
                    .save_file()?;
                self.warning.clear();
                let edits = self.draft.as_ref()?.edits(&self.spans);
                match self.revision_job(&out, edits) {
                    Ok(args) => return Some(args),
                    Err(error) => self.warning = error.to_string(),
                }
            }
            None
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_the_top_layer_or_next_shot_and_flag_conflicts() {
        let spans = [[1, 11, 7], [2, 6, 2], [13, 20, 0]];
        let mut draft = Draft::new(&spans, 3);
        assert_eq!(draft.selected, 0);
        assert_eq!(draft.play_range(), (1, 20));
        draft.cursor = 7;
        assert_eq!(draft.play_range(), (7, 20));
        draft.cursor = 19;
        assert_eq!(draft.play_range(), (1, 20));
        assert_eq!(Draft::new(&spans, 12).selected, 2);
        assert!(draft.conflict().is_none());
        draft.shots[0][2] = 2;
        assert!(draft.conflict().unwrap().contains("track 2"));
        draft.shots[1][2] = 7;
        assert!(draft.conflict().is_none());
        let edits = draft.edits(&spans);
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[1], json!({"shot":2,"at":2,"duration":4,"track":7}));
        draft.shots = (0..5).map(|track| [0, 1, track]).collect();
        assert!(draft.conflict().unwrap().contains("five layers"));
        draft.shots[4] = [1, 2, 0];
        assert!(draft.conflict().is_none());
    }

    #[test]
    fn failed_save_keeps_the_draft_and_success_opens_the_new_cut() {
        let ctx = egui::Context::default();
        let mut film = Film::default();
        film.finish(
            &ctx,
            Some(
                &json!({"film":"created","project":"film.json","revision":"original",
            "rate":"24","frames":12,"spans":[[0,12,0]]}),
            ),
        );
        assert_eq!(film.project_rate.unwrap().limit(), 86400);
        film.audio = "recording.wav".into();
        film.preview_sound = true;
        film.range = Some((4, 7));
        let mut draft = Draft::new(&film.spans, 0);
        draft.shots[0] = [2, 8, 1];
        let edits = draft.edits(&film.spans);
        film.draft = Some(draft);
        let args = film
            .revision_job(Path::new("cut.json"), edits.clone())
            .unwrap();
        assert_eq!(args[..3], ["film", "revise", "film.json"]);
        assert_eq!(args[4], "cut.json");
        let changes: Value = serde_json::from_slice(&std::fs::read(&args[3]).unwrap()).unwrap();
        assert_eq!(changes, json!({"revision":"original","shots":edits}));
        film.finish(&ctx, None);
        assert!(!Path::new(&args[3]).exists());
        assert!(film.draft.is_some());
        assert_eq!(film.spans, [[0, 12, 0]]);
        film.finish(
            &ctx,
            Some(&json!({"film":"revised","project":"cut.json","rate":"24",
            "frames":8,"revision":"second","spans":[[2,8,1]]})),
        );
        assert!(film.draft.is_none());
        assert_eq!(film.project, "cut.json");
        assert_eq!(film.revision, "second");
        assert_eq!(film.audio, "recording.wav");
        assert!(film.preview_sound);
        assert_eq!(film.frame, 2);
        assert_eq!(film.range, None);
        assert_eq!(film.spans, [[2, 8, 1]]);
    }

    #[test]
    fn editor_fits_compact_and_wide_panels_without_editing_on_open() {
        let original = [[0, 26, 0], [21, 47, 1], [45, 53, 2]];
        for (width, light) in [(300., true), (490., false)] {
            let ctx = egui::Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, !light);
            let mut film = Film {
                draft: Some(Draft::new(&original, 22)),
                spans: original.to_vec(),
                project_rate: Some(kehpt_render::frame_rate::FrameRate::CINEMA),
                ..Default::default()
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 700.),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    assert!(film.edit_controls(ui, &Default::default()).is_none());
                    assert!(ui.min_rect().width() <= available + 1.);
                });
            });
            assert_eq!(film.draft.as_ref().unwrap().shots, original);
        }
    }
}
