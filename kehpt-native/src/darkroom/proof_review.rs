//! Review only changed favourites. Keep the client list order separate from
//! the library order and never apply these temporary choices to sidecars.
use super::*;

struct Item {
    index: usize,
    photo: usize,
    proofed: bool,
    original: bool,
}

pub(super) struct Review {
    items: Vec<Item>,
    focus: usize,
    pictures: pictures::Cache,
}

pub(super) fn approved(plan: &Value) -> Vec<usize> {
    plan["changed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["proofed"] == true)
        .map(|v| val(v, "index") as usize)
        .collect()
}

fn prior<'a>(row: &'a Value, location: &Value) -> Option<&'a Value> {
    let settings = if let Some(i) = location["history"].as_u64() {
        &row["history"][i as usize]["settings"]
    } else {
        &row["snapshots"][location["snapshot"].as_str()?]
    };
    settings.is_object().then_some(settings)
}

impl Room {
    pub(super) fn open_proof_review(&mut self) {
        let Some(matches) = self.match_returns() else {
            return;
        };
        let Some(changed) = self.delivery.plan["changed"].as_array() else {
            return;
        };
        let mut items = Vec::with_capacity(changed.len());
        for v in changed {
            let index = val(v, "index") as usize;
            let Some(&photo) = matches.get(index) else {
                return;
            };
            let row = &self.photos[photo];
            let location = &v["previous"];
            if row["path"] != v["path"]
                || row["id"] != v["id"]
                || (!location.is_null()
                    && location["neutral"] != true
                    && prior(row, location).is_none())
            {
                self.fault = "Reload this folder and check the client list again.".into();
                self.delivery.invalidate();
                return;
            }
            let proofed = v["proofed"] == true;
            items.push(Item {
                index,
                photo,
                proofed,
                original: proofed,
            });
        }
        if !items.is_empty() {
            self.delivery.review = Some(Review {
                items,
                focus: 0,
                pictures: Default::default(),
            });
        }
    }

    pub(super) fn proof_review_panel(&mut self, ctx: &Context) {
        let Some(review) = self.delivery.review.as_mut() else {
            return;
        };
        let changed = self.delivery.plan["changed"].as_array().unwrap();
        let (cancel, check) = review.show(ctx, &self.root, &self.photos, changed);
        if cancel {
            self.delivery.review = None;
        } else if check {
            let selected = review.selected();
            self.delivery.review = None;
            self.start_batch(ctx, false, Some(selected));
        }
    }
}

impl Review {
    fn selected(&self) -> Vec<usize> {
        self.items
            .iter()
            .filter(|r| r.proofed)
            .map(|r| r.index)
            .collect()
    }
    fn choose_all(&mut self, changed: &[Value], proofed: bool) {
        for (item, change) in self.items.iter_mut().zip(changed) {
            item.proofed = proofed && !change["previous"].is_null();
        }
    }
    fn show(
        &mut self,
        ctx: &Context,
        root: &str,
        photos: &[Value],
        changed: &[Value],
    ) -> (bool, bool) {
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut check = false;
        let previous_focus = self.focus;
        let last = self.items.len() - 1;
        let frame = egui::Frame::new()
            .fill(ctx.style().visuals.panel_fill)
            .inner_margin(12);
        egui::TopBottomPanel::top("proof_compare_title")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    cancel |= ui.button("Back").clicked();
                    ui.heading("Changed favourites");
                    if ui
                        .add_enabled(self.focus > 0, egui::Button::new("Previous"))
                        .clicked()
                        || ctx.input(|i| i.key_pressed(Key::ArrowLeft))
                    {
                        self.focus = self.focus.saturating_sub(1);
                    }
                    ui.label(format!("{} of {}", self.focus + 1, last + 1));
                    if ui
                        .add_enabled(self.focus < last, egui::Button::new("Next"))
                        .clicked()
                        || ctx.input(|i| i.key_pressed(Key::ArrowRight))
                    {
                        self.focus = (self.focus + 1).min(last);
                    }
                });
            });
        egui::TopBottomPanel::bottom("proof_compare_footer")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let dirty = self.items.iter().any(|r| r.proofed != r.original);
                    let proofed = self.items.iter().filter(|r| r.proofed).count();
                    check = theme::action(ui, "Check choices", dirty, true);
                    ui.label(format!(
                        "{proofed} proofed  ·  {} current",
                        last + 1 - proofed
                    ));
                    ui.label("For this export only. Project edits stay unchanged.");
                });
            });
        let width = (ctx.screen_rect().width() * 0.26).clamp(184., 316.);
        egui::SidePanel::left("proof_compare_list")
            .resizable(false)
            .exact_width(width)
            .frame(frame)
            .show(ctx, |ui| {
                ui.heading("Use for export");
                if ui.button("All current").clicked() {
                    self.choose_all(changed, false);
                }
                if ui.button("All verified proofs").clicked() {
                    self.choose_all(changed, true);
                }
                let missing = changed.iter().filter(|v| v["previous"].is_null()).count();
                if missing > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("{missing} unavailable. These keep current edits."),
                    );
                }
                ui.separator();
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let mut scroll = egui::ScrollArea::vertical();
                if previous_focus != self.focus {
                    let y = (36. + ui.spacing().item_spacing.y) * self.focus as f32;
                    scroll =
                        scroll.vertical_scroll_offset((y - ui.available_height() / 2.).max(0.));
                }
                scroll.show_rows(ui, 36., self.items.len(), |ui, range| {
                    for i in range {
                        let row = &self.items[i];
                        let label = if row.proofed { "Proof" } else { "Current" };
                        let name = base(string(&photos[row.photo], "path"));
                        let version = string(&photos[row.photo], "name");
                        let button = egui::SelectableLabel::new(
                            i == self.focus,
                            format!("{label}  ·  {name}  ·  {version}"),
                        );
                        if ui
                            .add_sized([ui.available_width(), 36.], button)
                            .on_hover_text(string(&photos[row.photo], "path"))
                            .clicked()
                        {
                            self.focus = i;
                        }
                    }
                });
            });
        let row = &mut self.items[self.focus];
        let current = &photos[row.photo];
        let location = &changed[self.focus]["previous"];
        let available = !location.is_null();
        let earlier = json!({
            "path":current["path"],"source":current["source"],
            "settings":prior(current,location).cloned().unwrap_or_else(||json!({}))
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            let height = (ui.available_height() - 166.).clamp(140., 800.);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(string(current, "path"));
                    ui.label(string(current, "name"));
                    ui.label(conflict::decision_summary(current));
                });
                ui.label("Both previews use the original. Delivery uses your chosen size.");
                ui.add_space(6.);
                ui.columns(2, |columns| {
                    for (slot, v) in [&earlier, current].into_iter().enumerate() {
                        let ui = &mut columns[slot];
                        let proof = slot == 0;
                        let label = if proof {
                            "Proofed edit"
                        } else {
                            "Current edit"
                        };
                        ui.add_enabled_ui(!proof || available, |ui| {
                            ui.radio_value(&mut row.proofed, proof, label);
                        });
                        if proof && !available {
                            ui.label("Could not verify the earlier adjustments or mask.");
                        } else {
                            self.pictures.comparison_preview(
                                ui,
                                root,
                                row.index * 2 + slot,
                                v,
                                height,
                            );
                        }
                    }
                });
                if available {
                    if let Some(name) = location["snapshot"].as_str() {
                        ui.label(format!("Verified against snapshot “{name}”."));
                    } else if location["neutral"] == true {
                        ui.label("The proof matches the original with no adjustments.");
                    } else {
                        ui.label("Verified against edit history.");
                    }
                }
            });
        });
        (cancel, check)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        let mut r = Room {
            photos: vec![
                json!({"path":"B.jpg","id":"v2","stamp":3,"revision":"b","settings":{"contrast":1.4}}),
                json!({"path":"A.jpg","id":"v1","stamp":1,"revision":"a","settings":{}}),
                json!({"path":"A.jpg","id":"copy","stamp":1,"revision":"c","settings":{"exposure":2.0},
                "history":[{"settings":{"exposure":0.5}}]}),
            ],
            ..Default::default()
        };
        r.delivery.plan = json!({
            "plan":"approved","review":"order",
            "returned":[r.photos[1],r.photos[2],r.photos[0]],
            "changed":[
                {"path":"A.jpg","id":"copy","index":1,"previous":{"history":0},"proofed":true},
                {"path":"B.jpg","id":"v2","index":2,"previous":null,"proofed":false}
            ]
        });
        r
    }

    #[test]
    fn return_choices_follow_the_exact_version_and_skip_unverified_edits() {
        let mut r = room();
        r.open_proof_review();
        let review = r.delivery.review.as_mut().unwrap();
        assert_eq!(review.items[0].photo, 2);
        assert_eq!(review.items[1].photo, 0);
        let changed = r.delivery.plan["changed"].as_array().unwrap();
        assert_eq!(review.selected(), [1]);
        assert_eq!(
            prior(&r.photos[2], &changed[0]["previous"]).unwrap()["exposure"],
            0.5
        );
        review.choose_all(changed, false);
        assert!(review.selected().is_empty());
        review.choose_all(changed, true);
        assert_eq!(review.selected(), [1]);
        assert_eq!(approved(&r.delivery.plan), [1]);
        r.delivery.invalidate();
        assert!(r.delivery.review.is_none());
    }

    #[test]
    fn changed_revision_or_missing_history_requires_a_new_review() {
        for broken in ["history", "revision", "stamp"] {
            let mut r = room();
            r.photos[2][broken] = Value::Null;
            r.open_proof_review();
            assert!(r.delivery.review.is_none());
            assert!(r.delivery.plan.is_null());
            assert!(!r.fault.is_empty());
        }
    }

    #[test]
    fn review_navigation_and_escape_keep_approved_choices_and_edits() {
        for (size, light) in [
            (egui::vec2(640., 480.), true),
            (egui::vec2(1270., 850.), false),
        ] {
            let ctx = Context::default();
            theme::install(&ctx);
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, light);
            let mut r = room();
            let photos = r.photos.clone();
            let plan = r.delivery.plan.clone();
            r.open_proof_review();
            r.delivery.review.as_mut().unwrap().items[0].proofed = false;
            for (key, focus) in [(Key::ArrowRight, 1), (Key::ArrowLeft, 0), (Key::Escape, 0)] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events: vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    r.show(ctx, false);
                });
                assert!(!out.shapes.is_empty());
                if key != Key::Escape {
                    assert_eq!(r.delivery.review.as_ref().unwrap().focus, focus);
                }
            }
            assert!(r.delivery.review.is_none());
            assert!(r.ready());
            assert_eq!(r.photos, photos);
            assert_eq!(r.delivery.plan, plan);
        }
    }
}
