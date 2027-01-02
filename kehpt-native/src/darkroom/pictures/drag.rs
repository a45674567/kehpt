//! Fit previews and smaller slider drafts share one resident base.
//! The cache distinguishes which measurements accompany the same pixels.
use super::*;

// Compare renders directly at 800 px. A draft at the same dimensions is
// derived from Fit and must never satisfy that request or its cache key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Size {
    Direct(u32),
    // Final Fit pixels with all histogram bins but no clipping map or plots.
    HistogramFit,
    Draft(u32),
    // Same RGB request, but without spatial plots. A switch to Waveform
    // while the pointer is held must still request the full measurements.
    HistogramDraft(u32),
}

impl Size {
    pub(super) fn edge(self) -> u32 {
        match self {
            Self::HistogramFit => 1600,
            Self::Direct(n) | Self::Draft(n) | Self::HistogramDraft(n) => n,
        }
    }
    pub(super) fn full_fit(self) -> bool {
        matches!(self, Self::Direct(1600) | Self::HistogramFit)
    }
    pub(super) fn fit(self) -> bool {
        self.full_fit() || self.draft()
    }
    pub(super) fn same_slot(self, other: Self) -> bool {
        self == other || (self.fit() && other.fit())
    }
    pub(super) fn draft(self) -> bool {
        matches!(self, Self::Draft(_) | Self::HistogramDraft(_))
    }
    pub(super) fn spatial(self) -> bool {
        self.edge() > 400 && !matches!(self, Self::HistogramFit | Self::HistogramDraft(_))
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
    // A full set of measurements also satisfies a histogram request. When
    // clipping is on, the filmstrip and loupe must join the same live job.
    pub(super) fn fit_measurements(&self, key: &mut ImageKey) {
        if key.1 != Size::HistogramFit {
            return;
        }
        key.1 = Direct(1600);
        if !self.ready.contains_key(key)
            && !self.live.iter().any(|r| r.key == *key && !r.superseded)
        {
            key.1 = Size::HistogramFit;
        }
    }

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

    pub(in crate::darkroom) fn grade_drag(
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
        let mut key = (index, Size::HistogramFit, settings, None);
        self.fit_measurements(&mut key);
        if key.2 == drag.settings && !self.ready.get(&key).is_some_and(Result::is_ok) {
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
    fn histogram_fit_joins_full_measurements_and_keeps_the_same_photo_visible() {
        let ctx = Context::default();
        let mut cache = Cache::default();
        let row = json!({"path":"photo.dng", "settings":{"exposure":1}});
        let settings = row["settings"].to_string();
        let lite = (0, Size::HistogramFit, settings.clone(), None);
        let full = (0, Direct(1600), settings.clone(), None);
        assert!(lite.1.full_fit() && !lite.1.draft() && !lite.1.spatial());
        assert_eq!(lite.1.edge(), full.1.edge());
        assert!(lite.1.same_slot(full.1));
        let texture = |color| {
            ctx.load_texture(
                "fit",
                egui::ColorImage::new([1, 1], color),
                Default::default(),
            )
        };
        let photo = texture(Color32::WHITE);
        let hist = std::sync::Arc::new(scopes::Histogram::measure(&[255; 3], None));
        cache.order.push_back(lite.clone());
        let tile = Ok((photo.clone(), Some(hist)));
        cache.retained = Cache::tile_bytes(&tile);
        cache.ready.insert(lite.clone(), tile);
        let loupe = Placement::Loupe {
            developing: true,
            clipping: false,
        };
        let clipping = Placement::Loupe {
            developing: true,
            clipping: true,
        };
        assert_eq!(cache.placeholder(&full, clipping).unwrap().id(), photo.id());
        assert!(!cache.ready.contains_key(&full));
        cache.drag = Some(Drag {
            index: 0,
            edge: 800,
            settings: settings.clone(),
        });
        assert_eq!(cache.drag_size(0, &row, loupe, true), Direct(1600));

        let (tx, rx) = mpsc::channel();
        cache.live.push(Render {
            key: full.clone(),
            measuring: None,
            superseded: false,
            thumbnail_path: None,
            ticket: None,
            rx,
        });
        let request = |cache: &mut Cache| {
            let (key, _) = cache.fetch(&ctx, "", 0, &row, Size::HistogramFit, false, None);
            key
        };
        assert_eq!(request(&mut cache), full);
        assert_eq!(cache.live.len(), 1);
        assert!(!cache.live[0].superseded);
        let complete = texture(Color32::WHITE);
        let hist = std::sync::Arc::new(scopes::Histogram::measure(&[255; 3], Some(1)));
        tx.send(Ok((complete.clone(), Some(hist)))).unwrap();
        assert_eq!(request(&mut cache), full);
        assert!(cache.live.is_empty());
        assert_eq!(cache.order.len(), 1);
        assert_eq!(cache.usage(), (1, Cache::tile_bytes(&cache.ready[&full])));
        assert!(!cache.ready.contains_key(&lite));
        let (shown, reading) = cache.matching_preview(0, &settings, None, false).unwrap();
        assert_eq!(shown.id(), complete.id());
        assert!(reading.as_ref().unwrap().has_clipping());
        let mut changed = (0, Size::HistogramFit, "{}".to_string(), None);
        cache.fit_measurements(&mut changed);
        assert_eq!(changed.1, Size::HistogramFit);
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
