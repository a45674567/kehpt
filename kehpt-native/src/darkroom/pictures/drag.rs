//! Interactive sizes are private to the exposure drag. The engine derives
//! them from its full Fit base and keeps the latter ready for release.
use super::*;

// Compare renders directly at 800 px. A draft at the same dimensions is
// derived from Fit and must never satisfy that request or its cache key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Size {
    Direct(u32),
    Draft(u32),
    // Same RGB request, but without spatial plots. A switch to Waveform
    // while the pointer is held must still request the full measurements.
    HistogramDraft(u32),
}

impl Size {
    pub(super) fn edge(self) -> u32 {
        match self {
            Self::Direct(n) | Self::Draft(n) | Self::HistogramDraft(n) => n,
        }
    }
    pub(super) fn fit(self) -> bool {
        self == Self::Direct(1600) || self.draft()
    }
    pub(super) fn same_slot(self, other: Self) -> bool {
        self == other || (self.fit() && other.fit())
    }
    pub(super) fn draft(self) -> bool {
        matches!(self, Self::Draft(_) | Self::HistogramDraft(_))
    }
    pub(super) fn spatial(self) -> bool {
        self.edge() > 400 && !matches!(self, Self::HistogramDraft(_))
    }
}

pub(super) struct Drag {
    index: usize,
    edge: u32,
    settings: String,
}

// A process override lets a benchmark pin either the baseline or a draft
// without changing the photographer's saved preference.
fn exposure_edge(enabled: bool, override_edge: Option<&str>) -> Option<u32> {
    match override_edge {
        Some("1600") => None,
        Some("768") => Some(768),
        Some("1536") => Some(1536),
        Some("800") => Some(800),
        _ => enabled.then_some(800),
    }
}

impl Cache {
    pub(super) fn scope_size(&self, key: &ImageKey, mode: scopes::Mode) -> Size {
        match key.1 {
            Size::Draft(edge)
                if mode == scopes::Mode::Histogram
                    && !self.ready.get(key).is_some_and(Result::is_ok) =>
            {
                Size::HistogramDraft(edge)
            }
            size => size,
        }
    }

    pub(super) fn dragging(&self, index: usize, settings: &str) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|drag| drag.index == index && drag.settings == settings)
    }

    pub(in crate::darkroom) fn exposure_drag(
        &mut self,
        ctx: &Context,
        index: usize,
        settings: &Value,
    ) {
        let enabled = preview::Preferences::get(ctx).reduced_exposure || gpu::available(ctx);
        self.drag =
            exposure_edge(enabled, std::env::var("KEHPT_DRAG_EDGE").ok().as_deref()).map(|edge| {
                Drag {
                    index,
                    edge,
                    settings: settings.to_string(),
                }
            });
    }

    pub(super) fn drag_size(
        &mut self,
        index: usize,
        row: &Value,
        placement: Placement,
        held: bool,
    ) -> Size {
        if !held {
            self.drag = None;
        }
        let Some(drag) = &self.drag else {
            return placement.size();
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
            return placement.size();
        }
        // Prefer an exact cached Fit preview if the drag revisits a value.
        let settings = row["settings"].to_string();
        if settings == drag.settings
            && !self
                .ready
                .get(&(index, Direct(1600), settings, None))
                .is_some_and(Result::is_ok)
        {
            Size::Draft(drag.edge)
        } else {
            placement.size()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_preview_is_opt_in_and_benchmark_overrides_are_temporary() {
        assert_eq!(exposure_edge(false, None), None);
        assert_eq!(exposure_edge(true, None), Some(800));
        assert_eq!(exposure_edge(true, Some("1600")), None);
        assert_eq!(exposure_edge(false, Some("800")), Some(800));
        assert_eq!(exposure_edge(false, Some("768")), Some(768));
        assert_eq!(exposure_edge(true, Some("1536")), Some(1536));
        assert_eq!(exposure_edge(false, Some("1024")), None);
    }

    #[test]
    fn histogram_drags_skip_hidden_plots_and_switch_back_to_full_scopes() {
        use scopes::Mode;
        let ctx = Context::default();
        let mut cache = Cache::default();
        let settings = json!({"exposure":0.5}).to_string();
        let key = (0, Size::Draft(800), settings.clone(), None);
        let lightweight = cache.scope_size(&key, Mode::Histogram);
        assert!(lightweight.draft() && lightweight.fit() && !lightweight.spatial());
        assert!(lightweight.same_slot(Direct(1600)));
        assert!(!lightweight.same_slot(Direct(800)));
        let insert = |cache: &mut Cache, size: Size| {
            let key = (0, size, settings.clone(), None);
            let texture = ctx.load_texture(
                "scope",
                egui::ColorImage::new([1, 1], Color32::WHITE),
                Default::default(),
            );
            let id = texture.id();
            cache.order.push_back(key.clone());
            cache.ready.insert(key, Ok((texture, None)));
            id
        };
        let draft = insert(&mut cache, lightweight);
        let compare = insert(&mut cache, Direct(800));
        let shown = |cache: &Cache, drag| {
            cache
                .matching_preview(0, &settings, None, drag)
                .unwrap()
                .0
                .id()
        };
        assert_eq!(shown(&cache, true), draft);
        assert_eq!(shown(&cache, false), compare);
        for mode in [Mode::Waveform, Mode::Parade, Mode::Vector] {
            let size = cache.scope_size(&key, mode);
            assert!(size.spatial());
            assert_eq!(size, Size::Draft(800));
        }
        let full = insert(&mut cache, Size::Draft(800));
        assert_eq!(shown(&cache, true), full);
        // Returning to Histogram can reuse the more complete reading.
        assert_eq!(cache.scope_size(&key, Mode::Histogram), Size::Draft(800));
        let released = insert(&mut cache, Direct(1600));
        assert_eq!(shown(&cache, true), released);
        assert_eq!(shown(&cache, false), released);
    }

    #[test]
    fn draft_cannot_supply_a_comparison_or_a_clipping_overlay_at_the_same_size() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let key = (
            0,
            Size::Draft(800),
            json!({"exposure":0.5}).to_string(),
            None,
        );
        let texture = ctx.load_texture(
            "draft",
            egui::ColorImage::new([1, 1], Color32::BLACK),
            Default::default(),
        );
        cache.order.push_back(key.clone());
        cache.ready.insert(key.clone(), Ok((texture.clone(), None)));
        let comparison = (0, Direct(800), key.2.clone(), None);
        let fit = (0, Direct(1600), key.2.clone(), None);
        assert!(!cache.ready.contains_key(&comparison));
        assert!(cache
            .placeholder(&comparison, Placement::Comparison)
            .is_none());
        assert!(cache
            .placeholder(
                &fit,
                Placement::Loupe {
                    developing: true,
                    clipping: true
                }
            )
            .is_none());
        assert_eq!(
            cache
                .placeholder(
                    &fit,
                    Placement::Loupe {
                        developing: true,
                        clipping: false
                    }
                )
                .unwrap()
                .id(),
            texture.id()
        );
        assert!(cache.matching_preview(0, &key.2, None, false).is_none());
    }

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
        for edge in [768, 800, 1536] {
            cache.drag = Some(drag(edge));
            assert_eq!(cache.drag_size(4, &row, loupe, true), Size::Draft(edge));
            assert_eq!(
                cache.drag_size(4, &row, Placement::ActiveStrip, true),
                Size::Draft(edge)
            );
            assert_eq!(
                cache.drag_size(4, &row, Placement::Comparison, true),
                Direct(800)
            );
            assert_eq!(
                cache.drag_size(4, &row, Placement::Grid(300), true),
                Direct(300)
            );
            assert_eq!(cache.drag_size(5, &row, loupe, true), Direct(1600));
            assert_eq!(
                cache.drag_size(4, &json!({"settings":{}}), loupe, true),
                Direct(1600)
            );
            assert_eq!(cache.drag_size(4, &row, loupe, false), Direct(1600));
            assert!(cache.drag.is_none());
            cache.drag = Some(drag(edge));
            cache.cancel_loupe();
            assert_eq!(cache.drag_size(4, &row, loupe, true), Direct(1600));
            assert!(Size::Draft(edge).same_slot(Direct(1600)));
            assert!(!Size::Draft(edge).same_slot(Direct(800)));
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
        let key = (0, Direct(1600), settings, None);
        cache.order.push_back(key.clone());
        cache.ready.insert(key, Ok((texture.clone(), None)));
        assert_eq!(cache.drag_size(0, &row, loupe, true), Direct(1600));
        let next = (0, Size::Draft(768), json!({"exposure":2}).to_string(), None);
        assert_eq!(cache.placeholder(&next, loupe).unwrap().id(), texture.id());
        assert!(cache.placeholder(&next, Placement::Comparison).is_none());
    }
}
