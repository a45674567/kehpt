//! Paired review of the original frames that triggered a burst split.
//! A personal pin stays intact while this queue supplies its own references.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Kind {
    Brightness,
    Colour,
    Composition,
    Aspect,
}

impl Kind {
    const ALL: [Self; 4] = [
        Self::Brightness,
        Self::Colour,
        Self::Composition,
        Self::Aspect,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness",
            Self::Colour => "Colour",
            Self::Composition => "Composition",
            Self::Aspect => "Aspect ratio",
        }
    }

    fn explain(self, data: &Value) -> Option<String> {
        Some(match self {
            Self::Brightness => {
                let delta = data["delta"].as_f64()?;
                let direction = if delta > 0. { "brighter" } else { "darker" };
                format!(
                    "The candidate averages {:.0} levels {direction} on a 0–255 scale.",
                    delta.abs()
                )
            }
            Self::Colour => {
                let shift = data["mean_chroma"].as_f64()?;
                format!("The colour shift averages {shift:.0} channel levels across 25 regions.")
            }
            Self::Composition => {
                let count = data["changed_cells"].as_u64()?;
                let mean = data["residual"].as_f64()?;
                format!("After allowing for brightness, {count} of 25 regions differ by over 75 levels. Mean difference {mean:.0}.")
            }
            Self::Aspect => {
                let from = data["reference_ratio"].as_f64()?;
                let to = data["candidate_ratio"].as_f64()?;
                format!("Width to height changes from {from:.2} to {to:.2}.")
            }
        })
    }
}

struct Pair {
    reference: usize,
    kind: Kind,
    detail: String,
}

#[derive(Default)]
pub(super) struct Index {
    pairs: HashMap<usize, Pair>,
    counts: [usize; 4],
    edits: bool,
}

impl Index {
    pub(super) fn new(rows: &HashMap<usize, Value>) -> Self {
        let mut index = Self::default();
        if !rows.values().any(|r| r["variation"].is_object()) {
            return index;
        }
        let paths: HashMap<_, _> = rows
            .iter()
            .map(|(&i, row)| (string(row, "path"), i))
            .collect();
        for (&i, row) in rows {
            let data = &row["variation"];
            let Some(&reference) = paths.get(string(data, "reference")) else {
                continue;
            };
            if reference == i || rows[&reference]["group"] == row["group"] {
                continue;
            }
            let kind = match string(data, "kind") {
                "brightness" => Kind::Brightness,
                "colour" => Kind::Colour,
                "composition" => Kind::Composition,
                "aspect ratio" => Kind::Aspect,
                _ => continue,
            };
            if let Some(detail) = kind.explain(data) {
                index.counts[kind as usize] += 1;
                index.pairs.insert(
                    i,
                    Pair {
                        reference,
                        kind,
                        detail,
                    },
                );
            }
        }
        index
    }

    pub(super) fn includes(&self, i: usize, kind: Option<Kind>) -> bool {
        self.pairs
            .get(&i)
            .is_some_and(|pair| kind.is_none_or(|k| k == pair.kind))
    }

    pub(super) fn label(&self, i: usize) -> &'static str {
        self.pairs.get(&i).map_or("Candidate", |p| p.kind.name())
    }

    pub(super) fn queue(&self, ui: &mut Ui, source: &Source) -> Option<Source> {
        if self.pairs.is_empty() {
            return None;
        }
        if ui
            .selectable_label(
                matches!(source, Source::Variations(_)),
                format!("Variations  ·  {}", self.pairs.len()),
            )
            .on_hover_text("Compare similar frames that Kehpt kept in separate groups.")
            .clicked()
        {
            return Some(Source::Variations(None));
        }
        if let Source::Variations(filter) = source {
            let mut next = *filter;
            egui::ComboBox::from_id_salt("variation-filter")
                .width(ui.available_width())
                .selected_text(filter.map_or("All changes", Kind::name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut next, None, "All changes");
                    for kind in Kind::ALL {
                        let count = self.counts[kind as usize];
                        if count > 0 {
                            ui.selectable_value(
                                &mut next,
                                Some(kind),
                                format!("{}  ·  {count}", kind.name()),
                            );
                        }
                    }
                });
            if next != *filter {
                return Some(Source::Variations(next));
            }
        }
        None
    }

    pub(super) fn panel(
        &mut self,
        ui: &mut Ui,
        i: usize,
        photos: &[Value],
        source: &Source,
        view: View,
    ) -> bool {
        let Some(pair) = self.pairs.get(&i) else {
            return false;
        };
        ui.strong(format!("{} change", pair.kind.name()));
        ui.label(&pair.detail);
        ui.weak("Measured on original previews.");
        ui.label("Compared with");
        ui.add(
            egui::Label::new(string(&photos[pair.reference], "path"))
                .wrap()
                .selectable(true),
        );
        let go = if matches!(source, Source::Variations(_)) && view == View::Compare {
            theme::check(ui, &mut self.edits, "Show both with edits");
            ui.weak("Rate the photo on the right. Use the arrow keys to change pairs.");
            false
        } else {
            ui.button("Compare variation").clicked()
        };
        ui.separator();
        go
    }
}

impl Room {
    pub(super) fn variation_queue(&self) -> bool {
        matches!(self.source, Source::Variations(_))
    }

    pub(super) fn variation_reference(&self) -> Option<usize> {
        if self.variation_queue() && self.view == View::Compare {
            Some(self.assisted.variations.pairs.get(&self.active)?.reference)
        } else {
            None
        }
    }

    pub(super) fn original_view(&self, i: usize) -> bool {
        if let Some(reference) = self.variation_reference() {
            return !self.assisted.variations.edits && (i == self.active || i == reference);
        }
        self.before && i == self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        let mut room = Room {
            module: Module::Cull,
            photos: vec![
                json!({"path":"A/001.jpg","stamp":1,"settings":{"exposure":0.5}}),
                json!({"path":"A/001.jpg","stamp":1,"name":"Mono"}),
                json!({"path":"B/002.jpg","stamp":2,"settings":{"exposure":-0.5}}),
                json!({"path":"C/003.jpg","stamp":3}),
                json!({"path":"A/004.jpg","stamp":4}),
            ],
            reference: Some(3),
            ..Default::default()
        };
        room.receive_suggestions(json!({"analysis":[
            {"path":"C/003.jpg","stamp":3,"group":8,"variation":{"kind":"colour","mean_chroma":55.0,"reference":"B/002.jpg"}},
            {"path":"A/004.jpg","stamp":4,"group":8},
            {"path":"B/002.jpg","stamp":2,"group":7,"variation":{"kind":"brightness","delta":-42.0,"reference":"A/001.jpg"}},
            {"path":"A/001.jpg","stamp":1,"group":6}
        ]}));
        room
    }

    #[test]
    fn dynamic_reference_can_be_another_candidate_and_never_receives_its_rating() {
        let mut room = room();
        let untouched = room.photos.clone();
        room.review_set(Source::Variations(None));
        assert_eq!(room.visible, [2, 3]);
        assert_eq!(room.comparison(0), [0, 2]);
        assert!(room.original_view(0) && room.original_view(2));
        assert!(!room.original_view(1));
        assert_eq!(room.photos, untouched);
        assert!(room.pending.is_empty());
        room.assisted.variations.edits = true;
        assert!(!room.original_view(0) && !room.original_view(2));
        room.step(1);
        assert_eq!(room.active, 3);
        assert_eq!(room.comparison(1), [2, 3]);
        room.decision("star", json!(4));
        assert_eq!(room.photos[3]["star"], 4);
        assert_eq!(room.photos[2], untouched[2]);
        room.undo_action(false);
        assert_eq!(room.photos, untouched);
        room.review_set(Source::Variations(Some(Kind::Colour)));
        assert_eq!(room.visible, [3]);
        assert_eq!(room.comparison(0), [2, 3]);
        room.pin_reference();
        room.clear_reference();
        assert_eq!(room.reference, Some(3));
        room.review_set(Source::Variations(Some(Kind::Brightness)));
        assert_eq!(room.visible, [2]);
        room.source = Source::All;
        room.filter();
        assert_eq!(room.comparison(2), [3, 2]);
        assert!(room.is_reference(3));
    }

    #[test]
    fn stale_results_do_not_replace_pairs_and_fresh_analysis_clears_the_queue() {
        let mut room = room();
        room.review_set(Source::Variations(None));
        let mut result = json!({"analysis":[
            {"path":"A/001.jpg","stamp":1,"group":1},
            {"path":"B/002.jpg","stamp":2,"group":2,"variation":{"kind":"brightness","reference":"missing","delta":40}},
            {"path":"C/003.jpg","stamp":3,"group":3,"variation":{"kind":"colour","reference":"C/003.jpg","mean_chroma":39}},
            {"path":"A/004.jpg","stamp":9,"group":3,"variation":{"kind":"composition","reference":"C/003.jpg","residual":27,"changed_cells":1}}
        ]});
        room.receive_suggestions(result.clone());
        assert_eq!(room.variation_reference(), Some(0));
        result["analysis"][3]["stamp"] = json!(4);
        room.receive_suggestions(result);
        assert!(room.assisted.variations.pairs.is_empty());
        assert!(room.source == Source::All);
        assert_eq!(room.reference, Some(3));
        assert!(room.pending.is_empty());
    }

    #[test]
    fn narrow_controls_show_the_evidence_and_original_pair() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = room();
        room.review_set(Source::Variations(None));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let controls = ui.scope(|ui| {
                    ui.set_width(166.);
                    ui.spacing_mut().button_padding = egui::vec2(6., 4.);
                    assert!(room.assisted.variations.queue(ui, &room.source).is_none());
                    assert!(!room.assisted.variations.panel(
                        ui,
                        2,
                        &room.photos,
                        &room.source,
                        room.view
                    ));
                });
                assert!(
                    controls.response.rect.width() < 168.,
                    "{:?}",
                    controls.response.rect
                );
            });
        });
    }
}
