//! Attribute filters apply to individual versions and never change photo metadata.
use super::*;
use egui::{vec2, Button};
use icons::{button, Icon};

const COLOURS: [(&str, [u8; 3]); 5] = [
    ("Red", [242, 97, 93]),
    ("Yellow", [244, 199, 86]),
    ("Green", [120, 208, 127]),
    ("Blue", [102, 172, 247]),
    ("Purple", [196, 142, 232]),
];

const UNLABELLED: u8 = 5;
const CUSTOM: u8 = 6;

// Keep the original label string on the photo, including localised names.
pub(super) fn label(raw: &str) -> u8 {
    let value = raw.trim();
    if value.is_empty() {
        return UNLABELLED;
    }
    COLOURS
        .iter()
        .position(|(name, _)| value.eq_ignore_ascii_case(name))
        .map_or(CUSTOM, |index| index as u8)
}

pub(super) fn swatch(index: u8) -> Option<Color32> {
    let (_, [r, g, b]) = *COLOURS.get(index as usize)?;
    Some(Color32::from_rgb(r, g, b))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Compare {
    #[default]
    AtLeast,
    Exactly,
    AtMost,
}

impl Compare {
    fn title(self) -> &'static str {
        match self {
            Self::AtLeast => "At least",
            Self::Exactly => "Exactly",
            Self::AtMost => "At most",
        }
    }
}

// An empty mask accepts every value. A selected group accepts any of its
// checked values. Intersect those groups with the rating and text query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Filters {
    stars: Option<i64>,
    compare: Compare,
    flags: u8,
    labels: u8,
}

impl Filters {
    #[cfg(test)]
    pub(super) fn at_least(n: i64) -> Self {
        Self {
            stars: Some(n),
            ..Default::default()
        }
    }

    pub(super) fn active(self) -> bool {
        self.stars.is_some() || self.flags != 0 || self.labels != 0
    }

    pub(super) fn matches(self, stars: i64, flag: i64, label: u8) -> bool {
        let rating = match self.stars {
            None => true,
            Some(0) => stars == 0,
            Some(n) => match self.compare {
                Compare::AtLeast => stars >= n,
                Compare::Exactly => stars == n,
                Compare::AtMost => stars <= n,
            },
        };
        rating
            && (self.flags == 0 || self.flags & (1 << (flag.signum() + 1)) != 0)
            && (self.labels == 0 || self.labels & (1 << label) != 0)
    }

    fn summary(self) -> String {
        let mut lines = vec!["Photo filters   ·   Ctrl/Cmd L".to_owned()];
        if let Some(n) = self.stars {
            lines.push(if n == 0 {
                "Unrated".into()
            } else {
                format!("{} {n} ★", self.compare.title())
            });
        }
        for (bit, name) in ["Rejected", "Unflagged", "Picked"].iter().enumerate() {
            if self.flags & (1 << bit) != 0 {
                lines.push(name.to_string());
            }
        }
        for (bit, name) in COLOURS
            .iter()
            .map(|c| c.0)
            .chain(["No label", "Custom label"])
            .enumerate()
        {
            if self.labels & (1 << bit) != 0 {
                lines.push(name.into());
            }
        }
        if self.active() {
            lines.push("Clear filters   ·   Ctrl/Cmd Shift L".into());
        }
        lines.join("\n")
    }

    fn rating(&mut self, ui: &mut Ui) {
        egui::ComboBox::from_id_salt("photo-rating-comparison")
            .width(91.)
            .selected_text(self.compare.title())
            .show_ui(ui, |ui| {
                for compare in [Compare::AtLeast, Compare::Exactly, Compare::AtMost] {
                    ui.selectable_value(&mut self.compare, compare, compare.title());
                }
            })
            .response
            .on_hover_text("Compare star ratings");
        for n in 1..=5 {
            let selected = self.stars == Some(n);
            let icon = if self.stars.unwrap_or_default() >= n {
                Icon::StarFilled
            } else {
                Icon::Star
            };
            if button(
                ui,
                icon,
                &format!("{} {n} ★", self.compare.title()),
                selected,
                24.,
            ) {
                self.stars = (!selected).then_some(n);
            }
        }
        let unrated = self.stars == Some(0);
        if ui.selectable_label(unrated, "Unrated").clicked() {
            self.stars = (!unrated).then_some(0);
        }
    }

    fn flag_controls(&mut self, ui: &mut Ui) {
        for (bit, name) in [(2, "Picked"), (1, "Unflagged"), (0, "Rejected")] {
            if ui
                .selectable_label(self.flags & (1 << bit) != 0, name)
                .clicked()
            {
                self.flags ^= 1 << bit;
            }
        }
    }

    fn label_controls(&mut self, ui: &mut Ui) {
        ui.label("Label");
        for (i, (name, _)) in COLOURS.iter().enumerate() {
            let selected = self.labels & (1 << i) != 0;
            let (rect, response) = ui.allocate_exact_size(vec2(24., 24.), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    ui.is_enabled(),
                    selected,
                    *name,
                )
            });
            let color = swatch(i as u8).unwrap();
            let painter = ui.painter();
            painter.rect_filled(rect.shrink(4.), 4., color);
            if selected {
                let c = rect.center();
                let stroke = egui::Stroke::new(2_f32, Color32::BLACK);
                painter.line_segment([c + vec2(-5., 0.), c + vec2(-1., 4.)], stroke);
                painter.line_segment([c + vec2(-1., 4.), c + vec2(5., -4.)], stroke);
            }
            if selected || response.hovered() || response.has_focus() {
                painter.rect_stroke(
                    rect,
                    5.,
                    (if selected { 2. } else { 1. }, accent(ui)),
                    egui::StrokeKind::Inside,
                );
            }
            if response
                .on_hover_text(*name)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.labels ^= 1 << i;
            }
        }
        for (bit, name, hint) in [
            (UNLABELLED, "None", "No colour label"),
            (CUSTOM, "Other", "Other label names imported with the photo"),
        ] {
            if ui
                .selectable_label(self.labels & (1 << bit) != 0, name)
                .on_hover_text(hint)
                .clicked()
            {
                self.labels ^= 1 << bit;
            }
        }
    }

    fn reset(&mut self, ui: &mut Ui) {
        if ui
            .add_enabled(self.active(), Button::new("Reset"))
            .on_hover_text("Clear photo filters and keep the search   ·   Ctrl/Cmd Shift L")
            .clicked()
        {
            *self = Self::default();
        }
    }
}

impl Room {
    pub(super) fn clear_filters(&mut self) {
        self.filters = Filters::default();
        self.filter();
    }

    pub(super) fn filter_button(&mut self, ui: &mut Ui) {
        let active = self.filters.active();
        let start = ui.next_widget_position();
        if button(
            ui,
            Icon::Filter,
            &self.filters.summary(),
            self.filters_open || active,
            28.,
        ) {
            self.filters_open = !self.filters_open;
        }
        if active {
            let point = start + vec2(-4., -9.);
            ui.painter()
                .circle_filled(point, 5., ui.visuals().panel_fill);
            ui.painter().circle_filled(point, 3., accent(ui));
        }
    }

    pub(super) fn filter_bar(&mut self, ui: &mut Ui) {
        let before = self.filters;
        let width = ui.available_width();
        ui.spacing_mut().item_spacing = vec2(3., 4.);
        ui.spacing_mut().interact_size.y = 26.;
        ui.spacing_mut().button_padding = vec2(6., 4.);
        if width >= 975. {
            ui.horizontal(|ui| {
                self.filters.rating(ui);
                ui.separator();
                self.filters.flag_controls(ui);
                ui.separator();
                self.filters.label_controls(ui);
                ui.add_space(10.);
                self.filters.reset(ui);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                self.filters.rating(ui);
                ui.add_space(8.);
                self.filters.reset(ui);
            });
            ui.horizontal_wrapped(|ui| {
                self.filters.flag_controls(ui);
                ui.add_space(8.);
                self.filters.label_controls(ui);
            });
        }
        if self.filters != before {
            self.filter();
        }
    }

    pub(super) fn label_menu(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.can_decide(), |ui| {
            ui.menu_button("Set colour label", |ui| {
                let current = self
                    .photos
                    .get(self.active)
                    .map_or(UNLABELLED, |v| label(string(v, "label")));
                for (i, name) in COLOURS
                    .iter()
                    .map(|c| c.0)
                    .chain(["Remove label"])
                    .enumerate()
                {
                    let action = if let Some(rgb) = swatch(i as u8) {
                        let response =
                            ui.selectable_label(current == i as u8, format!("      {name}"));
                        ui.painter().circle_filled(
                            response.rect.left_center() + vec2(10., 0.),
                            5.,
                            rgb,
                        );
                        response
                    } else {
                        ui.add_enabled(current != UNLABELLED, Button::new(name))
                    };
                    if action.clicked() {
                        self.decision(
                            "label",
                            json!(if i as u8 == UNLABELLED { "" } else { name }),
                        );
                        ui.close_menu();
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shoot() -> Room {
        let mut room = Room {
            root: "Shoot".into(),
            photos: vec![
                json!({"path":"Day/frame.nef","id":"master","star":4,"flag":1,"label":" Green ","stack":4,"position":2}),
                json!({"path":"Day/frame.nef","id":"local","star":4,"flag":0,"label":"PURPLE","stack":4,"position":1}),
                json!({"path":"Day/green.jpg","id":"master","star":2,"label":" Client approval "}),
                json!({"path":"Day/unseen.jpg","id":"master"}),
                json!({"path":"Day/other.jpg","id":"master","star":5,"flag":-1,"label":"green"}),
                json!({"path":"Night/frame.nef","id":"master","star":4,"label":"Purple"}),
            ],
            ..Default::default()
        };
        room.filter();
        room
    }

    #[test]
    fn combine_attributes_with_the_same_version_folder_and_search() {
        let mut room = shoot();
        let photos = room.photos.clone();
        room.source = Source::Folder("Day".into());
        room.query = "frame".into();
        room.filters = Filters {
            compare: Compare::Exactly,
            stars: Some(4),
            flags: 1 << 1,
            labels: 1 << label("green"),
        };
        room.filter();
        assert!(room.visible.is_empty());
        room.filters.labels |= 1 << label("purple");
        room.filter();
        assert_eq!(room.visible, [1]);
        room.filters.flags |= 1 << 2;
        room.filter();
        assert_eq!(room.visible, [0, 1]);
        room.filters.flags = 0;
        room.query.clear();
        room.filter();
        assert_eq!(room.visible, [0, 1]);
        room.filters.compare = Compare::AtLeast;
        room.filter();
        assert_eq!(room.visible, [0, 1, 4]);
        room.filters.compare = Compare::AtMost;
        room.filters.labels = 0;
        room.filter();
        assert_eq!(room.visible, [0, 1, 2, 3]);
        room.filters.stars = Some(0);
        room.filter();
        assert_eq!(room.visible, [3]);
        room.filters.stars = None;
        room.filters.labels = 1 << CUSTOM;
        room.filter();
        assert_eq!(room.visible, [2]);
        room.filters.labels = 1 << UNLABELLED;
        room.filter();
        assert_eq!(room.visible, [3]);
        room.filters.labels = 1 << label("Green");
        room.filter();
        assert_eq!(room.visible, [0, 4]);
        assert_eq!(room.photos, photos);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn label_changes_and_decision_undo_preserve_auto_advance_and_stack_order() {
        let mut room = shoot();
        room.module = Module::Cull;
        room.auto = true;
        room.query = "frame".into();
        room.filters = Filters {
            labels: 1 << label("purple") | 1 << label("green"),
            flags: 0b110,
            stars: Some(4),
            compare: Compare::Exactly,
        };
        room.filter();
        assert_eq!(room.visible, [0, 1, 5]);
        let prior = room.filters;
        room.decision("label", json!(""));
        assert_eq!(room.visible, [1, 5]);
        assert_eq!(room.active, 1);
        room.undo_action(false);
        assert_eq!(room.visible, [0, 1, 5]);
        assert_eq!(room.active, 0);
        assert_eq!(room.photos[0]["label"], " Green ");
        room.open_stack(4, 1);
        assert!(!room.filters.active());
        assert_eq!(room.visible, [1, 0]);
        room.filters.flags = 0b010;
        room.filter();
        assert_eq!(room.visible, [1]);
        room.decision("flag", json!(1));
        assert!(room.visible.is_empty());
        room.undo_action(false);
        assert_eq!(room.visible, [1]);
        room.leave_group();
        assert_eq!(room.query, "frame");
        assert_eq!(room.filters, prior);
        assert_eq!(room.visible, [0, 1, 5]);
        room.decision("star", json!(5));
        assert_eq!(room.visible, [1, 5]);
        room.undo_action(false);
        assert_eq!(room.visible, [0, 1, 5]);
        room.undo_action(true);
        assert_eq!(room.visible, [1, 5]);
    }

    #[test]
    fn keyboard_reset_leaves_source_and_search_intact_even_without_results() {
        let mut room = shoot();
        room.source = Source::Folder("Day".into());
        room.filters.labels = 1 << label("Blue");
        room.query = "frame".into();
        room.filter();
        assert!(room.visible.is_empty());
        let ctx = Context::default();
        for shift in [false, true] {
            let modifiers = egui::Modifiers {
                shift,
                ..egui::Modifiers::COMMAND
            };
            let _ = ctx.run(
                egui::RawInput {
                    modifiers,
                    events: [true, false]
                        .into_iter()
                        .map(|pressed| egui::Event::Key {
                            key: Key::L,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        })
                        .collect(),
                    ..Default::default()
                },
                |ctx| room.shortcuts(ctx),
            );
            assert!(room.filters_open && !room.hidden);
            assert_eq!(room.filters.active(), !shift);
        }
        assert_eq!(room.query, "frame");
        assert!(room.source == Source::Folder("Day".into()));
        assert_eq!(room.visible, [0, 1]);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn changing_attributes_invalidates_delivery_and_preserves_unrelated_selections() {
        let mut room = shoot();
        room.delivery.plan = json!({"plan":"checked"});
        room.filters = Filters {
            labels: 1 << label("purple"),
            ..Default::default()
        };
        room.filter();
        assert!(room.delivery.plan.is_null());
        room.select(5);
        room.filters.flags = 0b010;
        room.filter();
        assert_eq!(room.active, 5);
        room.clear_filters();
        assert_eq!(room.active, 5);
        assert!(room.pending.is_empty());
    }

    #[test]
    fn filter_controls_fit_compact_and_wide_themes() {
        for dark in [true, false] {
            let ctx = Context::default();
            theme::install(&ctx);
            if !dark {
                ctx.set_visuals(egui::Visuals::light());
            }
            theme::appearance(&ctx, dark);
            let mut room = shoot();
            room.filters = Filters {
                flags: 0b011,
                labels: 0b1001,
                stars: Some(5),
                compare: Compare::AtMost,
            };
            for width in [480., 600., 980., 1000., 1400.] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 500.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::TopBottomPanel::top("attributes").show(ctx, |ui| {
                            let available = ui.available_width();
                            room.filter_bar(ui);
                            assert!(
                                ui.min_size().x <= available + 1.,
                                "{:?} on {available}",
                                ui.min_size()
                            );
                            assert!(
                                ui.min_size().y <= if width >= 1000. { 36. } else { 100. },
                                "{:?}",
                                ui.min_size()
                            );
                        });
                    },
                );
            }
        }
    }
}
