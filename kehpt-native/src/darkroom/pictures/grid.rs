//! Justified contact sheet layout, navigation and scroll position.
use super::*;

// Preview indices are dense positions in the current project. Keep a single
// ratio per version after texture eviction. Zero means no preview yet.
#[derive(Default)]
pub(super) struct Aspects(Vec<f32>);
impl Aspects {
    fn get(&self, i: usize) -> f32 {
        match self.0.get(i) {
            Some(&ratio) if ratio > 0. => ratio,
            _ => 1.,
        }
    }

    fn observe(&mut self, i: usize, ratio: f32) -> bool {
        if self.0.len() <= i {
            self.0.resize(i + 1, 0.);
        }
        if self.0[i] != 0. {
            return false;
        }
        self.0[i] = ratio.clamp(0.12, 8.);
        self.0[i] != 1.
    }
}

const GUTTER: f32 = 5.;
#[derive(Default)]
pub(super) struct GridLayout {
    width: f32,
    cell: f32,
    rows: Vec<GridRow>,
    changed: Option<usize>,
    project_order: bool,
    edge: u32,
    anchor: Option<ScrollAnchor>,
    height: f32,
}
struct ScrollAnchor {
    position: usize,
    centre_y: f32,
}
#[derive(Clone, Debug, PartialEq)]
struct GridRow {
    span: std::ops::Range<usize>,
    top: f32,
    height: f32,
}
// Bound the visible set using square RGBA images, including room for the
// next row. Quantise sizes to avoid creating a new disk cache on every resize.
fn contact_edge(count: usize, budget: preview::Budget, previous: u32) -> u32 {
    let fits = |edge: u32, n: usize| {
        let bytes = 4 * (edge as usize).pow(2) + std::mem::size_of::<scopes::Histogram>();
        n <= budget.bytes() / bytes
    };
    let edge = [300, 224, 160, 112, 80]
        .into_iter()
        .find(|&e| fits(e, count))
        .unwrap_or(64);
    // Avoid alternating sizes as a row scrolls into and out of view.
    if previous > 0 && previous < edge && !fits(edge, count + count / 8) {
        previous
    } else {
        edge
    }
}

impl GridLayout {
    fn row(&self, pos: usize) -> Option<&GridRow> {
        self.rows
            .get(self.rows.partition_point(|r| r.span.end <= pos))
    }

    // Remember the selected photo's screen position. If the user scrolled
    // away from it, keep the middle row in view instead.
    fn remember_scroll(&mut self, offset: f32, height: f32, active: Option<usize>) {
        if offset <= 0. {
            self.anchor = None;
            return;
        }
        let centre = |r: &GridRow| r.top + r.height * 0.5 - offset;
        self.anchor = active
            .and_then(|pos| {
                let y = centre(self.row(pos)?);
                (0.0..=height).contains(&y).then_some(ScrollAnchor {
                    position: pos,
                    centre_y: y,
                })
            })
            .or_else(|| {
                let mid = offset + height * 0.5;
                let row = self
                    .rows
                    .get(self.rows.partition_point(|r| r.top + r.height < mid))?;
                Some(ScrollAnchor {
                    position: row.span.start,
                    centre_y: centre(row),
                })
            });
    }

    fn update(
        &mut self,
        indices: &[usize],
        aspects: &Aspects,
        width: f32,
        cell: f32,
    ) -> Option<f32> {
        let changed = self.changed.take();
        if self.width != width || self.cell != cell {
            self.rows.clear();
            self.project_order = indices.is_sorted();
            self.width = width;
            self.cell = cell;
            self.height = 0.;
        } else {
            let index = changed?;
            // Preview arrivals are coalesced by the smallest project index.
            // In a reordered Lightroom stack that can be the final tile.
            let pos = if self.project_order {
                indices.partition_point(|&i| i < index)
            } else {
                0
            };
            let keep = self.rows.partition_point(|row| row.span.end <= pos);
            self.height = self.rows.get(keep)?.top;
            self.rows.truncate(keep);
        }
        let mut start = self.rows.last().map_or(0, |row| row.span.end);
        let mut sum = 0.;
        for (i, &k) in indices.iter().enumerate().skip(start) {
            sum += aspects.get(k);
            let height = (width - GUTTER * (i - start) as f32) / sum;
            if height <= cell * 1.16 || i + 1 == indices.len() {
                let height = height.min(cell * 1.16);
                self.rows.push(GridRow {
                    span: start..i + 1,
                    top: self.height,
                    height,
                });
                self.height += height + GUTTER;
                sum = 0.;
                start = i + 1;
            }
        }
        let anchor = self.anchor.take()?;
        let row = self.row(anchor.position)?;
        Some(row.top + row.height * 0.5 - anchor.centre_y)
    }

    pub(super) fn observe_preview(&mut self, aspects: &mut Aspects, i: usize, ratio: f32) -> bool {
        if !aspects.observe(i, ratio) {
            return false;
        }
        self.changed = Some(self.changed.map_or(i, |old| old.min(i)));
        true
    }
}
impl Cache {
    pub(in crate::darkroom) fn invalidate_grid(&mut self) {
        self.grid.anchor = None;
        self.grid.width = 0.;
    }
    fn aspect(&self, i: usize) -> f32 {
        self.aspects.get(i)
    }
}

impl Room {
    // Use the actual tile centres. Portrait and landscape frames can make
    // adjacent rows have different numbers of photos.
    pub(in crate::darkroom) fn step_row(&mut self, delta: isize) {
        let Ok(pos) = self.visible_position(self.active) else {
            return;
        };
        let rows = &self.pictures.grid.rows;
        let index = rows.partition_point(|row| row.span.end <= pos);
        let Some(target) = index.checked_add_signed(delta).and_then(|i| rows.get(i)) else {
            return;
        };
        let Some(row) = rows.get(index) else { return };
        if row.span.end > self.visible.len() || target.span.end > self.visible.len() {
            return;
        }
        let pictures = &self.pictures;
        let visible = &self.visible;
        let centres = |r: &GridRow| {
            let height = r.height;
            r.span.clone().scan(0., move |x, i| {
                let width = pictures.aspect(visible[i]) * height;
                let centre = *x + width * 0.5;
                *x += width + GUTTER;
                Some((i, centre))
            })
        };
        let Some((_, x)) = centres(row).find(|(i, _)| *i == pos) else {
            return;
        };
        if let Some((i, _)) =
            centres(target).min_by(|(_, a), (_, b)| (a - x).abs().total_cmp(&(b - x).abs()))
        {
            self.select(self.visible[i]);
        }
    }

    pub(super) fn photo_grid(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let wide = ui.available_width() >= 470.;
            let show_sort = self.sort_available();
            let title = match &self.source {
                Source::All => "All photos",
                Source::Picked => "Picks",
                Source::Rejected => "Rejected",
                Source::Offline => "Offline photos",
                Source::Review { skipped_only: true } => "Incomplete edits",
                Source::Review {
                    skipped_only: false,
                } => "Check imported edits",
                Source::Suggested => "Suggested picks",
                Source::SecondLook => "Second Look",
                Source::Variations(_) => "Variations",
                Source::Client => "Client favourites",
                Source::Burst(_) => "Burst",
                Source::Stack(id) => &format!("Lightroom stack {id}"),
                Source::Copies(None) => "Exact copies",
                Source::Copies(Some(_)) => "Matching originals",
                Source::Folder(f) | Source::Album(f) => f,
            };
            ui.add_space(6.);
            ui.allocate_ui_with_layout(
                vec2(
                    (ui.available_width() - if show_sort && wide { 320. } else { 165. }).max(10.),
                    32.,
                ),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(title).font(theme::bold(15.))).truncate(),
                    );
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.);
                let n = self.visible.len();
                let total = match self.source {
                    Source::Stack(id) => self.index.stacks.members(id).len(),
                    _ => self.photos.len(),
                };
                let count = if n < total {
                    format!("{n} of {total} photos")
                } else if n == 1 {
                    "1 photo".to_owned()
                } else {
                    format!("{n} photos")
                };
                if show_sort {
                    self.sort_menu(ui, true);
                }
                if wide || !show_sort {
                    ui.label(RichText::new(count).color(theme::sub(ui)).size(12.));
                }
            });
        });
        let width = ui.available_width();
        let cell = self.cell.max(120.);
        let selected = self.visible_position(self.active).ok();
        let layout = &mut self.pictures.grid;
        let preserved = layout.update(&self.visible, &self.pictures.aspects, width, cell);
        ui.spacing_mut().item_spacing = vec2(GUTTER, GUTTER);
        let mut grid = egui::ScrollArea::vertical().id_salt("library-grid");
        let height = ui.available_height();
        let offset = if self.grid_scroll {
            self.grid_scroll = false;
            selected
                .and_then(|i| layout.row(i))
                .map(|r| r.top - (height - r.height) * 0.5)
        } else {
            preserved
        };
        if let Some(offset) = offset {
            grid = grid.vertical_scroll_offset(offset.clamp(0., (layout.height - height).max(0.)));
        }
        let output = grid.show_viewport(ui, |ui, view| {
            let rows = &self.pictures.grid.rows;
            let start = rows.partition_point(|r| r.top + r.height < view.top());
            let end = rows.partition_point(|r| r.top <= view.bottom());
            // Loading one tile can complete another preview. Freeze widths for the
            // visible rows so a new aspect ratio can't widen a half-drawn row.
            let visible: Vec<Vec<_>> = rows[start..end]
                .iter()
                .map(|row| {
                    row.span
                        .clone()
                        .map(|k| {
                            let i = self.visible[k];
                            (i, vec2(self.pictures.aspect(i) * row.height, row.height))
                        })
                        .collect()
                })
                .collect();
            ui.set_min_height(self.pictures.grid.height);
            if let Some(first) = rows.get(start) {
                ui.add_space(first.top);
            }
            let budget = preview::Preferences::get(ui.ctx()).budget;
            let count = visible.iter().map(Vec::len).sum::<usize>();
            let edge = contact_edge(count, budget, self.pictures.grid.edge);
            self.pictures.grid.edge = edge;
            ui.skip_ahead_auto_ids(start);
            for row in visible {
                ui.horizontal(|ui| {
                    for (index, size) in row {
                        self.tile(ui, index, size, Some(edge));
                    }
                });
            }
        });
        self.pictures.grid.remember_scroll(
            output.state.offset.y,
            output.inner_rect.height(),
            selected,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dense_grids_fit_the_pixel_budget_without_churning_at_row_boundaries() {
        use preview::Budget;
        for budget in [Budget::Low, Budget::Balanced, Budget::High] {
            let mut previous = 0;
            for n in 1..=3000 {
                let edge = contact_edge(n, budget, previous);
                let cost = 4 * (edge as usize).pow(2) + std::mem::size_of::<scopes::Histogram>();
                assert!(n * cost <= budget.bytes());
                if previous > edge {
                    assert_eq!(contact_edge(n - 1, budget, edge), edge);
                }
                previous = edge;
            }
            assert_eq!(contact_edge(32, budget, previous), 300);
        }
        assert!(contact_edge(400, Budget::Low, 0) < contact_edge(400, Budget::High, 0));
    }

    #[test]
    fn a_partial_update_matches_full_layout_for_filtered_and_late_previews() {
        let mut cache = Cache::default();
        let visible: Vec<_> = (0..2000).step_by(2).collect();
        cache.grid.update(&visible, &cache.aspects, 1120., 190.);
        for arrivals in [
            [1988, 1984],
            [1270, 1184],
            [890, 1282],
            [1700, 1699],
            [2001, 2003],
            [0, 2],
        ] {
            for (i, aspect) in arrivals.into_iter().zip([0.7, 1.8]) {
                cache.grid.observe_preview(&mut cache.aspects, i, aspect);
            }
            cache.grid.update(&visible, &cache.aspects, 1120., 190.);
            let mut full = GridLayout::default();
            full.update(&visible, &cache.aspects, 1120., 190.);
            assert_eq!(cache.grid.rows, full.rows);
            assert_eq!(cache.grid.height, full.height);
        }
        assert!(!cache.aspects.observe(0, 1.1));
        assert_eq!(cache.aspect(0), 0.7);
        assert!(!cache.aspects.observe(5, 1.0));
    }

    #[test]
    fn reordered_stack_reflows_when_an_early_thumbnail_arrives_late() {
        let mut grid = GridLayout::default();
        let mut aspects = Aspects::default();
        let order = [90, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 89];
        grid.update(&order, &aspects, 520., 155.);
        let first = grid.rows[0].clone();
        grid.observe_preview(&mut aspects, 90, 2.4);
        grid.observe_preview(&mut aspects, 89, 0.5);
        grid.update(&order, &aspects, 520., 155.);
        assert_ne!(first, grid.rows[0]);
        let mut full = GridLayout::default();
        full.update(&order, &aspects, 520., 155.);
        assert_eq!(grid.rows, full.rows);
    }

    #[test]
    fn reflow_follows_the_visible_selection_or_the_scrolled_viewport() {
        let mut grid = GridLayout::default();
        let visible: Vec<_> = (0..500).collect();
        let mut aspects = Aspects::default();
        grid.update(&visible, &aspects, 815., 200.);
        let at = |grid: &GridLayout, pos| {
            let row = grid.row(pos).unwrap();
            row.top + row.height * 0.5
        };
        let offset = at(&grid, 254) - 190.;
        grid.remember_scroll(offset, 600., Some(254));
        aspects.observe(252, 0.5);
        grid.changed = Some(252);
        let adjusted = grid.update(&visible, &aspects, 815., 200.).unwrap();
        assert!((at(&grid, 254) - adjusted - 190.).abs() < 0.01);
        grid.remember_scroll(adjusted, 600., Some(254));
        let resized = grid.update(&visible, &aspects, 615., 200.).unwrap();
        assert!((at(&grid, 254) - resized - 190.).abs() < 0.01);
        let away = at(&grid, 90) - 300.;
        grid.remember_scroll(away, 600., Some(254));
        let adjusted = grid.update(&visible, &aspects, 815., 200.).unwrap();
        assert!((at(&grid, 90) - adjusted - 300.).abs() < 0.01);
        grid.remember_scroll(0., 600., Some(0));
        assert!(grid.update(&visible, &aspects, 715., 200.).is_none());
    }

    #[test]
    #[ignore = "manual frame timing with synthetic project and preview arrivals"]
    fn large_grid_profile() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut room = Room {
            root: "Synthetic".into(),
            left: true,
            cell: 180.,
            photos: (0..20_000)
                .map(|i| json!({"path":format!("Day {}/Frame {i:05}.nef", i/20), "name":"Original","settings":{}}))
                .collect(),
            ..Default::default()
        };
        room.filter();
        // Hold both decoder slots open. Supply textures directly so the
        // timing covers input, layout and tessellation without any file I/O.
        let mut pending = Vec::new();
        for i in 0..2 {
            let (tx, rx) = mpsc::channel();
            pending.push(tx);
            room.pictures.live.push(Render {
                thumbnail_path: None,
                measuring: None,
                superseded: false,
                ticket: None,
                key: (i, Direct(300), "{}".into(), None),
                rx,
            });
        }
        let frame = |room: &mut Room, i: usize| {
            let size = if i.is_multiple_of(3) { [2, 3] } else { [3, 2] };
            let texture = ctx.load_texture(
                "fixture",
                egui::ColorImage::new(size, Color32::WHITE),
                Default::default(),
            );
            let (tx, rx) = mpsc::channel();
            assert!(tx
                .send(Ok((
                    texture,
                    Some(std::sync::Arc::new(scopes::Histogram::measure(
                        &[0; 18], None
                    )))
                )))
                .is_ok());
            room.pictures.live.push(Render {
                thumbnail_path: None,
                measuring: None,
                superseded: false,
                ticket: None,
                key: (i, Direct(300), "{}".into(), None),
                rx,
            });
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280., 800.))),
                events: vec![egui::Event::Key {
                    key: Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let start = Instant::now();
            let output = ctx.run(raw, |ctx| {
                room.show(ctx, false);
            });
            std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
            start.elapsed()
        };
        for i in 0..3 {
            frame(&mut room, i);
        }
        for folders in [0, 1000] {
            room.info =
                json!({"folders": (0..folders).map(|i|format!("Day {i}")).collect::<Vec<_>>()});
            let start = room.active;
            let mut times: Vec<_> = (start..start + 50).map(|i| frame(&mut room, i)).collect();
            assert_eq!(room.active, start + 50);
            assert_eq!(room.pictures.live.len(), 2);
            times.sort_unstable();
            eprintln!(
                "20,000 versions | {folders} folders | median {:?} | p95 {:?}",
                times[24], times[47]
            );
        }
    }

    #[test]
    fn grid_fits_mixed_orientations_without_stretching_the_last_row() {
        let mut layout = GridLayout::default();
        let mut aspects = Aspects::default();
        aspects.observe(7, 0.5);
        aspects.observe(2, 1.5);
        layout.update(&[7, 2, 3], &aspects, 405., 200.);
        assert_eq!(layout.rows.len(), 2);
        assert_eq!(layout.rows[0].span, 0..2);
        assert_eq!(layout.rows[0].height, 200.);
        assert_eq!(layout.rows[1].top, 205.);
        assert!(layout.rows[1].height < 233.);
        layout.width = 0.;
        layout.update(&[3], &aspects, 405., 200.);
        assert_eq!(layout.rows[0].span, 0..1);
    }
    #[test]
    fn row_keys_choose_the_closest_tile_in_a_filtered_grid() {
        let mut room = Room {
            visible: vec![0, 2, 5, 6, 9],
            active: 2,
            ..Default::default()
        };
        room.pictures.aspects.observe(0, 0.5);
        room.pictures.aspects.observe(2, 1.5);
        room.pictures
            .grid
            .update(&room.visible, &room.pictures.aspects, 405., 200.);
        room.step_row(-1);
        assert_eq!(room.active, 2);
        room.step_row(1);
        assert_eq!(room.active, 6);
        room.step_row(1);
        assert_eq!(room.active, 9);
        room.step_row(1);
        assert_eq!(room.active, 9);
        room.step_row(-1);
        assert_eq!(room.active, 5);
    }
}
