//! Interactive sizes are private to the exposure drag. The engine derives
//! them from its full Fit base and keeps the latter ready for release.
use super::*;

pub(super) fn reduced(edge: u32) -> bool {
    matches!(edge, 768 | 1536)
}

pub(super) fn fit(edge: u32) -> bool {
    edge == 1600 || reduced(edge)
}

pub(super) fn same_slot(a: u32, b: u32) -> bool {
    a == b || (fit(a) && fit(b))
}

pub(super) struct Drag {
    index: usize,
    edge: u32,
    settings: String,
}

impl Cache {
    pub(in crate::darkroom) fn exposure_drag(&mut self, index: usize, settings: &Value) {
        let edge = std::env::var("KEHPT_DRAG_EDGE")
            .ok()
            .and_then(|v| v.parse().ok());
        self.drag = edge.filter(|&n| reduced(n)).map(|edge| Drag {
            index,
            edge,
            settings: settings.to_string(),
        });
    }

    pub(super) fn drag_edge(
        &mut self,
        index: usize,
        row: &Value,
        placement: Placement,
        held: bool,
    ) -> u32 {
        if !held {
            self.drag = None;
        }
        let Some(drag) = &self.drag else {
            return placement.edge();
        };
        if index != drag.index
            || !matches!(
                placement,
                Placement::ActiveStrip
                    | Placement::Loupe {
                        developing: true,
                        clipping: false
                    }
            )
        {
            return placement.edge();
        }
        // Prefer an exact cached Fit preview if the drag revisits a value.
        let settings = row["settings"].to_string();
        if settings == drag.settings
            && !self
                .ready
                .get(&(index, 1600, settings, None))
                .is_some_and(Result::is_ok)
        {
            drag.edge
        } else {
            placement.edge()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_is_shared_with_the_strip_and_ends_on_release_or_selection() {
        let mut cache = Cache::default();
        let row = json!({"settings":{"exposure":0.31}});
        let loupe = Placement::Loupe {
            developing: true,
            clipping: false,
        };
        let drag = |edge| Drag {
            index: 4,
            edge,
            settings: row["settings"].to_string(),
        };
        for edge in [768, 1536] {
            cache.drag = Some(drag(edge));
            assert_eq!(cache.drag_edge(4, &row, loupe, true), edge);
            assert_eq!(cache.drag_edge(4, &row, Placement::ActiveStrip, true), edge);
            assert_eq!(cache.drag_edge(4, &row, Placement::Comparison, true), 800);
            assert_eq!(cache.drag_edge(4, &row, Placement::Grid(300), true), 300);
            assert_eq!(cache.drag_edge(5, &row, loupe, true), 1600);
            assert_eq!(
                cache.drag_edge(4, &json!({"settings":{}}), loupe, true),
                1600
            );
            assert_eq!(cache.drag_edge(4, &row, loupe, false), 1600);
            assert!(cache.drag.is_none());
            cache.drag = Some(drag(edge));
            cache.cancel_loupe();
            assert_eq!(cache.drag_edge(4, &row, loupe, true), 1600);
            assert!(same_slot(edge, 1600));
            assert!(!same_slot(edge, 800));
        }
    }

    #[test]
    fn drag_reuses_a_previous_fit_without_losing_the_last_picture() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let row = json!({"settings":{"exposure":1}});
        let loupe = Placement::Loupe {
            developing: true,
            clipping: false,
        };
        let settings = row["settings"].to_string();
        cache.drag = Some(Drag {
            index: 0,
            edge: 768,
            settings: settings.clone(),
        });
        let texture = ctx.load_texture(
            "fit",
            egui::ColorImage::new([1, 1], Color32::WHITE),
            Default::default(),
        );
        let key = (0, 1600, settings, None);
        cache.order.push_back(key.clone());
        cache.ready.insert(key, Ok((texture.clone(), None)));
        assert_eq!(cache.drag_edge(0, &row, loupe, true), 1600);
        let next = (0, 768, json!({"exposure":2}).to_string(), None);
        assert_eq!(cache.placeholder(&next, loupe).unwrap().id(), texture.id());
        assert!(cache.placeholder(&next, Placement::Comparison).is_none());
    }
}
