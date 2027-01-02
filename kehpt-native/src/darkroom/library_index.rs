//! Keep version identities in project order. Imported stacks can display
//! those same indices in Lightroom order without moving any edits.
use super::*;

struct Entry {
    text: String,
    metadata_len: usize,
    stars: i64,
    flag: i64,
    label: u8,
}

impl Entry {
    fn new(row: &Value) -> Self {
        let mut text = String::new();
        // Keep boundaries between fields and between individual keywords.
        // Serializing JSON here would make missing captions match "null".
        for key in [
            "path",
            "name",
            "title",
            "caption",
            "keywords",
            "collections",
            "label",
        ] {
            let mut append = |s: &str| {
                if !s.is_empty() {
                    text.push_str(s);
                    text.push('\0');
                }
            };
            match &row[key] {
                Value::String(s) => append(s),
                Value::Array(items) => items.iter().filter_map(Value::as_str).for_each(append),
                _ => {}
            }
        }
        if text.is_ascii() {
            text.make_ascii_lowercase();
        } else {
            text = text.to_lowercase();
        }
        // Keep import diagnostics searchable only within Check imported edits.
        // Save the byte boundary after case folding, which can change its length.
        let metadata_len = text.len();
        for item in row["status"].as_str().into_iter().chain(
            row["skipped"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        ) {
            text.push_str(&item.to_lowercase());
            text.push('\0');
        }
        Self {
            text,
            metadata_len,
            stars: val(row, "star"),
            flag: val(row, "flag"),
            label: filters::label(string(row, "label")),
        }
    }

    fn matches(&self, source: &Source, filters: Filters, terms: &[&str]) -> bool {
        let text = if matches!(source, Source::Review { .. }) {
            &self.text
        } else {
            &self.text[..self.metadata_len]
        };
        filters.matches(self.stars, self.flag, self.label)
            && terms.iter().all(|term| text.contains(term))
    }
}

pub(super) fn terms(query: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for (i, part) in query.split('"').enumerate() {
        if i % 2 == 0 {
            words.extend(part.split_whitespace());
        } else if !part.trim().is_empty() {
            words.push(part.trim());
        }
    }
    words
}

#[derive(Default)]
pub(super) struct Index {
    entries: Vec<Entry>,
    pub(super) stacks: stacks::Index,
}

impl Index {
    pub(super) fn new(photos: &[Value]) -> Self {
        Self {
            entries: photos.iter().map(Entry::new).collect(),
            stacks: stacks::Index::new(photos),
        }
    }

    pub(super) fn stars(&self, i: usize) -> i64 {
        self.entries.get(i).map_or(0, |e| e.stars)
    }

    pub(super) fn replace(&mut self, i: usize, row: &Value) {
        if let Some(entry) = self.entries.get_mut(i) {
            *entry = Entry::new(row);
        }
    }

    pub(super) fn search_stacks(&self, query: &str) -> Vec<(i64, usize)> {
        let query = query.to_lowercase();
        let terms = terms(&query);
        let wanted = query.trim().parse::<i64>().ok();
        self.stacks
            .order
            .iter()
            .filter_map(|&id| {
                let members = self.stacks.members(id);
                if terms.is_empty() || Some(id) == wanted {
                    return Some((id, members[0]));
                }
                members
                    .iter()
                    .copied()
                    .find(|&i| self.entries[i].matches(&Source::All, Filters::default(), &terms))
                    .map(|i| (id, i))
            })
            .collect()
    }

    fn extend(&mut self, photos: &[Value]) {
        if self.entries.len() > photos.len()
            || photos[self.entries.len()..]
                .iter()
                .any(|v| v["stack"].is_i64())
        {
            self.stacks = stacks::Index::new(photos);
        }
        self.entries.truncate(photos.len());
        self.entries
            .extend(photos[self.entries.len()..].iter().map(Entry::new));
    }
}

impl Room {
    fn in_source(&self, i: usize, entry: &Entry) -> bool {
        match &self.source {
            Source::All => true,
            Source::Folder(f) => string(&self.photos[i], "path")
                .strip_prefix(f)
                .is_some_and(|rest| rest.starts_with('/')),
            Source::Album(name) => self.photos[i]["collections"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s == name)),
            Source::Suggested => self.assisted.suggested(i),
            Source::SecondLook => self.assisted.second(i),
            Source::Burst(g) => self.assisted.group(i) == Some(*g),
            Source::Stack(id) => self.photos[i]["stack"].as_i64() == Some(*id),
            Source::Copies(set) => self.assisted.in_copies(i, *set),
            Source::Variations(kind) => self.assisted.variations.includes(i, *kind),
            Source::Client => self.client.contains(&i),
            Source::Review { skipped_only } => {
                let row = &self.photos[i];
                row["status"].is_string()
                    && (!skipped_only
                        || matches!(
                            row["status"].as_str(),
                            Some("Partially converted" | "Untranslated")
                        )
                        || row["skipped"]
                            .as_array()
                            .is_some_and(|items| !items.is_empty()))
            }
            Source::Offline => offline_original(&self.photos[i]),
            Source::Picked => entry.flag == 1,
            Source::Rejected => entry.flag == -1,
        }
    }

    pub(super) fn filter(&mut self) {
        self.pictures.invalidate_grid();
        self.delivery.invalidate();
        self.index.extend(&self.photos);
        let query = self.query.to_lowercase();
        let terms = terms(&query);
        let mut visible = std::mem::take(&mut self.visible);
        visible.clear();
        if !matches!(self.source, Source::Burst(_) | Source::Stack(_)) {
            self.group_return = None;
        }
        let group = match self.source {
            Source::Stack(id) => Some(self.index.stacks.members(id)),
            Source::Burst(id) => Some(self.assisted.bursts.members(id)),
            _ => None,
        };
        if let Some(members) = group {
            visible.extend(
                members
                    .iter()
                    .copied()
                    .filter(|&i| self.index.entries[i].matches(&self.source, self.filters, &terms)),
            );
        } else if self.source == Source::All && !self.filters.active() && terms.is_empty() {
            visible.extend(0..self.photos.len());
        } else {
            visible.extend(
                self.index
                    .entries
                    .iter()
                    .enumerate()
                    .filter_map(|(i, entry)| {
                        (entry.matches(&self.source, self.filters, &terms)
                            && self.in_source(i, entry))
                        .then_some(i)
                    }),
            );
        }
        self.order.prepare(&self.photos);
        if self.custom_order() {
            visible.sort_unstable_by(|&a, &b| self.order.compare(&self.index, a, b));
        }
        self.visible = visible;
        if self.visible_position(self.active).is_err() {
            self.select(self.visible.first().copied().unwrap_or_default());
        }
        self.ensure_candidate();
        self.scroll = true;
        self.grid_scroll = true;
    }

    // Undo can restore a filtered version that is no longer active.
    // Find its old position before changing the indexed rating.
    pub(super) fn refilter_decision(&mut self, i: usize) {
        self.index.extend(&self.photos);
        let previous = self.visible_position(i).ok();
        let moved = self.rating_order() && self.index.stars(i) != val(&self.photos[i], "star");
        self.index.replace(i, &self.photos[i]);
        let entry = &self.index.entries[i];
        let matches = entry.matches(
            &self.source,
            self.filters,
            &terms(&self.query.to_lowercase()),
        ) && self.in_source(i, entry);
        if matches && previous.is_some() && !moved {
            return;
        }
        if let Some(pos) = previous {
            self.visible.remove(pos);
            self.pictures.invalidate_grid();
        }
        if matches {
            if let Err(pos) = self.visible_position(i) {
                self.visible.insert(pos, i);
                self.pictures.invalidate_grid();
                if self.active == i {
                    self.grid_scroll = true;
                    self.scroll = true;
                }
            }
            return;
        }
        if let Some(pos) = previous.filter(|_| self.active == i) {
            // Stay at this place in the review queue, including at the last frame.
            let next = self
                .visible
                .get(pos)
                .or_else(|| self.visible.last())
                .copied()
                .unwrap_or_default();
            self.select(next);
            self.ensure_candidate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shoot() -> Room {
        let mut room = Room {
            photos: vec![
                json!({"path":"A/B001.nef","star":4,"flag":1,"keywords":["Côte","Harbour"],"title":"At the beach","label":"Green","collections":["Family album"]}),
                json!({"path":"A/B002.nef","star":4,"flag":1,"keywords":["Côte Harbour"],"caption":"Sunrise","label":"Green"}),
                json!({"path":"AB/B003.nef","star":5,"flag":1,"caption":"Harbour at dawn","name":"Warm version"}),
            ],
            ..Default::default()
        };
        room.filter();
        room
    }

    #[test]
    fn offline_view_preserves_virtual_copies_and_filters_their_individual_ratings() {
        let mut room = Room {
            source: Source::Offline,
            photos: vec![
                json!({"path":"Root-1/a.jpg","source":"a","stamp":null,"star":1}),
                json!({"path":"Root-1/a.jpg","source":"a","stamp":null,"star":5,"name":"Film"}),
                json!({"path":"Root-2/a.jpg","source":"b","stamp":[120,456],"star":5}),
                json!({"path":"sparse.jpg","source":"c","star":5}),
            ],
            ..Default::default()
        };
        room.filter();
        assert_eq!(room.visible, [0, 1]);
        room.filters = Filters::at_least(4);
        room.filter();
        assert_eq!(room.visible, [1]);
        room.photos[1]["stamp"] = json!([32, 10]);
        room.filter();
        assert!(room.visible.is_empty());
    }

    #[test]
    fn terms_can_span_fields_but_phrases_cannot_cross_keywords() {
        let mut room = shoot();
        for (query, expected) in [
            ("CÔTE harbour", vec![0, 1]),
            ("\"Côte Harbour\"", vec![1]),
            ("family B001 \"the beach\"", vec![0]),
            ("  sunrise   green", vec![1]),
            ("warm dawn", vec![2]),
            ("null", vec![]),
            ("  ", vec![0, 1, 2]),
        ] {
            room.query = query.into();
            room.filter();
            assert_eq!(room.visible, expected, "{query}");
        }
        room.source = Source::Folder("A".into());
        room.query = "harbour".into();
        room.filter();
        assert_eq!(room.visible, [0, 1]);
    }

    #[test]
    fn review_can_focus_on_skipped_controls_without_polluting_photo_search() {
        let mut room = Room {
            photos: vec![
                json!({"name":"Original", "star":5, "status":"Approximated", "skipped":[]}),
                json!({"name":"Film", "star":4, "status":"Partially converted", "skipped":["SharpenRadius","Texture"]}),
                json!({"name":"İstanbul", "star":3, "status":"Untranslated"}),
                json!({"name":"Other"}),
            ],
            ..Default::default()
        };
        room.query = "texture".into();
        room.filter();
        assert!(room.visible.is_empty());
        room.source = Source::Review {
            skipped_only: false,
        };
        room.query.clear();
        room.filter();
        assert_eq!(room.visible, [0, 1, 2]);
        room.source = Source::Review { skipped_only: true };
        room.filter();
        assert_eq!(room.visible, [1, 2]);
        room.query = "film sharpenradius".into();
        room.filter();
        assert_eq!(room.visible, [1]);
        room.filters = Filters::at_least(5);
        room.filter();
        assert!(room.visible.is_empty());
        room.filters = Filters::default();
        room.query = "untranslated".into();
        room.filter();
        assert_eq!(room.visible, [2]);
        room.decision("star", json!(5));
        assert_eq!(room.visible, [2]);
    }

    #[test]
    fn decisions_keep_position_when_a_frame_leaves_the_results() {
        let mut room = shoot();
        room.filters = Filters::at_least(3);
        room.source = Source::Picked;
        room.filter();
        room.select(1);
        room.auto = true;
        room.decision("star", json!(1));
        assert_eq!(room.visible, [0, 2]);
        assert_eq!(room.active, 2);
        room.decision("flag", json!(-1));
        assert_eq!(room.active, 0);
        assert_eq!(room.pending, [1, 2]);
        room.query = "green".into();
        room.filter();
        room.decision("label", json!("Yellow"));
        assert!(room.visible.is_empty());
        room.query = "yellow".into();
        room.filter();
        assert_eq!(room.visible, [0]);
        room.source = Source::Rejected;
        room.query.clear();
        room.filter();
        assert_eq!(room.visible, [2]);
    }

    #[test]
    fn index_follows_resolved_conflicts_and_appended_versions() {
        let mut room = shoot();
        room.accept_save(
            0,
            json!({"resolved":"both","disk":{"path":"a.jpg","title":"Replacement"},
            "local":{"path":"a.jpg","name":"Local copy","caption":"Coast"}}),
        );
        for (query, expected) in [
            ("replacement", vec![0]),
            ("local coast", vec![3]),
            ("B001", vec![]),
        ] {
            room.query = query.into();
            room.filter();
            assert_eq!(room.visible, expected);
        }
    }

    #[test]
    fn rating_in_a_search_preserves_scroll_and_consistent_results() {
        let mut room = shoot();
        room.query = "harbour".into();
        room.filter();
        room.scroll = false;
        room.grid_scroll = false;
        room.decision("star", json!(3));
        assert!(!room.scroll && !room.grid_scroll);
        let results = room.visible.clone();
        room.filter();
        assert_eq!(room.visible, results);
        assert_eq!(room.pending, [0]);
    }

    #[test]
    #[ignore = "manual Library timing, no media or project files required"]
    fn large_library_profile() {
        use std::hint::black_box;
        let n = 20_000;
        let mut room = Room {
            photos: (0..n)
                .map(|i| {
                    json!({
                        "path":format!("Day {}/Capture {i:05}.NEF",i%8),
                        "name":"Original", "star":i%6, "flag":0,
                        "keywords":["Coast", if i%10==0 {"Sunset"} else {"Beach"}],
                        "title":format!("Session {}",i%10),
                        "caption":"Evening on the headland",
                        "collections":["Portfolio"]
                    })
                })
                .collect(),
            ..Default::default()
        };
        let start = Instant::now();
        room.filter();
        let initial = start.elapsed();
        let start = Instant::now();
        for query in ["s", "su", "sun", "suns", "sunse", "sunset"] {
            room.query = query.into();
            room.filter();
            black_box(&room.visible);
        }
        let search = start.elapsed();
        assert_eq!(room.visible.len(), n / 10);
        room.select(19_000);
        let start = Instant::now();
        for i in 0..20 {
            room.decision("star", json!(i % 6));
            black_box(&room.visible);
        }
        let rating = start.elapsed();
        let start = Instant::now();
        for redo in [false, true] {
            for _ in 0..20 {
                room.undo_action(redo);
                black_box(&room.visible);
            }
        }
        let decisions = start.elapsed();
        assert_eq!(room.photos[19_000]["star"], 1);
        assert_eq!(room.pending, [19_000]);
        room.query.clear();
        room.filter();
        room.select(n - 2);
        let start = Instant::now();
        for _ in 0..1000 {
            room.step(1);
            room.step(-1);
            black_box(room.active);
        }
        let navigation = start.elapsed();
        assert_eq!(room.active, n - 2);
        eprintln!("{n} versions | first filter {initial:?} | six search updates {search:?} | 20 ratings {rating:?} | 20 undo and redo pairs {decisions:?} | 2000 steps {navigation:?}");
    }
}
