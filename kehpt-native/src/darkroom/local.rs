//! Local edits use oriented coordinates. One complete gesture becomes one
//! undo step. Cursor paths and the inspection overlay never enter a sidecar.
mod inspection;
pub(super) use inspection::Overlay;
mod luminance;
mod point;
mod swatches;
use super::*;
use egui::{pos2, Pos2, Rect, Response, Stroke};
type Point = [f64; 2];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Edit,
    Masks,
    Repair,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ColourTarget {
    New,
    Add(usize),
    Replace(usize, usize),
    Point(point::Pick),
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Idle,
    New(&'static str),
    Position,
    Paint,
    Erase,
    Fix,
    Sample,
    FilmBase,
    Colour(ColourTarget),
}

pub(super) struct Local {
    tab: Tab,
    tool: Tool,
    photo: Option<usize>,
    pub(super) mask: usize,
    spot: usize,
    overlay: bool,
    mask_view: inspection::Mode,
    radius: u16,
    size: f64,
    clone_pixels: bool,
    path: Vec<Point>,
    note: String,
}
impl Default for Local {
    fn default() -> Self {
        Self {
            tab: Tab::Edit,
            tool: Tool::Idle,
            photo: None,
            mask: 0,
            spot: 0,
            overlay: false,
            mask_view: Default::default(),
            radius: 40,
            size: 0.025,
            clone_pixels: false,
            path: vec![],
            note: String::new(),
        }
    }
}
fn items<'a>(s: &'a Value, key: &str) -> &'a [Value] {
    s[key].as_array().map_or(&[], Vec::as_slice)
}
fn remove(s: &mut Value, key: &str, i: usize) {
    let list = s[key].as_array_mut().unwrap();
    list.remove(i);
    if list.is_empty() {
        s.as_object_mut().unwrap().remove(key);
    }
}
fn append(s: &mut Value, key: &str, value: Value) -> usize {
    if s[key].is_null() {
        s[key] = json!([]);
    }
    let v = s[key].as_array_mut().unwrap();
    v.push(value);
    v.len() - 1
}
fn mask_name(layer: &Value, n: usize) -> String {
    let shape = match string(layer, "shape") {
        "matte" => "Automatic",
        "radial" => "Radial",
        "luminance" => "Luminance",
        "colour" if layer["point_colour"].is_object() => "Point Colour",
        "colour" => "Colour range",
        "linear" => "Linear",
        "subject" => "Subject",
        _ => "Brush",
    };
    let name = string(layer, "name");
    format!("{}   {}", n + 1, if name.is_empty() { shape } else { name })
}
fn can_reposition(mask: &Value) -> bool {
    matches!(string(mask, "shape"), "linear" | "radial" | "subject")
}
fn brush_usage(s: &Value) -> (usize, usize) {
    items(s, "gradients")
        .iter()
        .flat_map(|g| items(g, "strokes"))
        .fold((0, 0), |(n, p), b| (n + 1, p + items(b, "points").len()))
}
fn point(rect: Rect, p: Pos2) -> Point {
    let f = (p - rect.min) / rect.size();
    [f.x, f.y].map(|v| f64::from(v.clamp(0., 1.)))
}
fn position(rect: Rect, [x, y]: Point) -> Pos2 {
    pos2(
        rect.left() + rect.width() * x as f32,
        rect.top() + rect.height() * y as f32,
    )
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
impl Local {
    fn start(&mut self, tool: Tool) {
        self.tool = tool;
        self.path.clear();
        self.note.clear();
    }
    pub(super) fn panel_id(&self) -> u8 {
        self.tab as u8
    }
    pub(super) fn reset(&mut self) {
        self.start(Tool::Idle);
        self.tab = Tab::Edit;
        self.overlay = false;
    }
    pub(super) fn drawing(&self, i: usize) -> bool {
        (self.tab != Tab::Edit || self.sampling()) && self.photo == Some(i)
    }
    pub(super) fn scope_mask(&self, i: usize, settings: &Value) -> Option<usize> {
        (self.photo == Some(i)
            && self.tab == Tab::Masks
            && self.mask < items(settings, "gradients").len()
            && !matches!(self.tool, Tool::New(_) | Tool::Colour(_)))
        .then_some(self.mask)
    }
    pub(super) fn overlay(&self, s: &Value) -> Option<usize> {
        (self.tab == Tab::Masks
            && self.overlay
            && self.mask < items(s, "gradients").len()
            && !matches!(self.tool, Tool::New(_) | Tool::Colour(_)))
        .then_some(self.mask)
    }
    pub(super) fn toggle_overlay(&mut self) {
        if self.tab == Tab::Masks {
            self.overlay = !self.overlay;
        }
    }
    pub(super) fn sampling(&self) -> bool {
        matches!(self.tool, Tool::Sample | Tool::FilmBase | Tool::Colour(_))
    }
    pub(super) fn sampling_film(&self) -> bool {
        self.tool == Tool::FilmBase
    }
    pub(super) fn sample_film(&mut self) {
        self.start(Tool::FilmBase);
    }
    pub(super) fn sample(&mut self, enabled: bool) {
        self.start(if enabled { Tool::Sample } else { Tool::Idle });
    }
    fn brush(&self) -> bool {
        matches!(self.tool, Tool::New("brush") | Tool::Paint | Tool::Erase)
    }
    fn hint(&self) -> &str {
        match self.tool {
            Tool::New("linear") => "Drag from full strength toward the unaffected area.",
            Tool::New("radial") => "Drag from the centre to the outer edge.",
            Tool::New("subject") => "Drag from the subject to a nearby background colour.",
            Tool::New(_) | Tool::Paint => "Paint on the photo to add to the mask.",
            Tool::Erase => "Paint over the part to remove.",
            Tool::Position => "Drag to replace both points.",
            Tool::Fix => "Drag from the blemish to a clean sample.",
            Tool::Colour(ColourTarget::Point(point::Pick::Swatch { exclude: true, .. })) => {
                "Click the colour to exclude. Esc cancels."
            }
            Tool::Colour(_) => "Click the colour you want to select. Esc cancels.",
            Tool::Sample => "Click a midtone grey on the photo. Esc cancels.",
            Tool::FilmBase => "Click the clear film border, away from markings. Esc cancels.",
            Tool::Idle => "",
        }
    }
    fn finish(&mut self, s: &mut Value) -> Result<(), &'static str> {
        let path = std::mem::take(&mut self.path);
        let Some(&a) = path.first() else {
            return Ok(());
        };
        let b = *path.last().unwrap();
        if self.tool == Tool::Idle {
            return Ok(());
        }
        let mask_count = items(s, "gradients").len();
        if matches!(self.tool, Tool::New(_)) && mask_count >= 8 {
            return Err("This version already has eight masks.");
        }
        if !self.brush() && distance(a, b) < 0.005 {
            return Err("Drag further to place both points.");
        }
        if self.tab == Tab::Repair {
            if self.tool == Tool::Fix {
                if items(s, "spots").len() >= 96 {
                    return Err("This version already has 96 repairs.");
                }
                self.spot = append(
                    s,
                    "spots",
                    json!({"mode":if self.clone_pixels{"clone"}else{"heal"},"x":a[0],"y":a[1],"source_x":b[0],"source_y":b[1],"radius":self.size,"opacity":1.0}),
                );
            } else if self.tool == Tool::Position && self.spot < items(s, "spots").len() {
                let spot = &mut s["spots"][self.spot];
                for (k, v) in [
                    ("x", a[0]),
                    ("y", a[1]),
                    ("source_x", b[0]),
                    ("source_y", b[1]),
                ] {
                    spot[k] = json!(v);
                }
                self.start(Tool::Fix);
            }
            return Ok(());
        }
        if !matches!(self.tool, Tool::New(_)) && self.mask >= mask_count {
            return Err("Select an existing mask.");
        }
        let stroke = if self.brush() {
            let (n, p) = brush_usage(s);
            if n >= 96 || p + path.len() > 1200 {
                return Err("Stroke not added. Shorten it or remove another stroke.");
            }
            let points: Vec<_> = path
                .iter()
                .map(|p| p.map(|v| (v * 10000.).round() as u16))
                .collect();
            let invert =
                !matches!(self.tool, Tool::New(_)) && s["gradients"][self.mask]["invert"] == true;
            Some(
                json!({"radius":self.radius,"erase":(self.tool==Tool::Erase)^invert,"points":points}),
            )
        } else {
            None
        };
        if let Tool::New(shape) = self.tool {
            let mut layer = json!({"shape":shape,"feather":if shape=="linear"{100}else{55},"invert":false,"exposure":0.0,"saturation":0});
            if let Some(stroke) = stroke {
                layer["strokes"] = json!([stroke]);
            } else {
                layer["start"] = json!(a);
                layer["end"] = json!(b);
            }
            self.mask = append(s, "gradients", layer);
            self.start(if shape == "brush" {
                Tool::Paint
            } else {
                Tool::Idle
            });
            self.overlay = true;
        } else if let Some(stroke) = stroke {
            append(&mut s["gradients"][self.mask], "strokes", stroke);
        } else if self.tool == Tool::Position {
            let layer = &mut s["gradients"][self.mask];
            // Undo may restore a different kind of mask during a gesture.
            if !can_reposition(layer) {
                self.start(Tool::Idle);
                return Ok(());
            }
            layer["start"] = json!(a);
            layer["end"] = json!(b);
            self.start(Tool::Idle);
        }
        Ok(())
    }
}

impl Room {
    pub(super) fn rail(&mut self, ui: &mut Ui) {
        use icons::{button, Icon::*};
        ui.spacing_mut().item_spacing.y = ((ui.available_height() - 286.) / 10.).clamp(1., 11.);
        ui.spacing_mut().interact_size.y = 30.;
        ui.vertical_centered(|ui| {
            let edit = self.module == Module::Develop;
            let [left, right] = self.panel_widths(ui.ctx()).map(|n| n > 0.);
            let open = edit && right && !self.info_open;
            let mut drawer = None;
            if button(
                ui,
                Presets,
                "Presets",
                edit && left && self.drawer == Drawer::Presets,
                32.,
            ) {
                drawer = Some(Drawer::Presets);
            }
            for (tab, icon, name) in [
                (Tab::Edit, Sliders, "Develop   D"),
                (Tab::Repair, Repair, "Repair"),
                (Tab::Masks, Mask, "Masking"),
            ] {
                if tab == Tab::Repair {
                    ui.separator();
                }
                let selected = open && self.local.tab == tab;
                if button(ui, icon, name, selected, 32.) {
                    if !edit {
                        self.select_module(Module::Develop);
                    }
                    self.info_open = false;
                    self.set_sidebar(sidebars::Side::Inspector, !selected);
                    self.local.reset();
                    if self.right {
                        self.local.photo = Some(self.active);
                        self.local.tab = tab;
                        self.local.start(if tab == Tab::Repair {
                            Tool::Fix
                        } else {
                            Tool::Idle
                        });
                        self.before = false;
                        self.view = View::Loupe;
                        self.zoom = 1.;
                    }
                }
            }
            if button(ui, BeforeAfter, "Show original   Y", self.before, 32.) {
                self.before = !self.before;
                self.view = View::Loupe;
            }
            ui.separator();
            if button(
                ui,
                Versions,
                "Versions and snapshots",
                edit && left && self.drawer == Drawer::Versions,
                32.,
            ) {
                drawer = Some(Drawer::Versions);
            }
            if button(
                ui,
                Clock,
                "Edit history",
                edit && left && self.drawer == Drawer::History,
                32.,
            ) {
                drawer = Some(Drawer::History);
            }
            if let Some(d) = drawer {
                if !edit {
                    self.select_module(Module::Develop);
                }
                self.set_sidebar(sidebars::Side::Sources, !edit || !left || self.drawer != d);
                self.drawer = d;
            }
            ui.add_space((ui.available_height() - 36.).max(0.));
            let info =
                right && (self.info_open || matches!(self.module, Module::Library | Module::Cull));
            if button(ui, Info, "Photo information", info, 32.) {
                self.local.reset();
                self.info_open = !info && matches!(self.module, Module::Develop | Module::Deliver);
                self.set_sidebar(sidebars::Side::Inspector, !info);
            }
        });
    }
    pub(super) fn develop(&mut self, ui: &mut Ui) {
        if self.local.photo != Some(self.active) {
            self.local = Local {
                photo: Some(self.active),
                ..Default::default()
            };
        }
        ui.spacing_mut().interact_size.y = 24.;
        ui.spacing_mut().button_padding = egui::vec2(7., 4.);
        if self.local.tab != Tab::Edit {
            ui.label(
                RichText::new(if self.local.tab == Tab::Masks {
                    "Masking"
                } else {
                    "Repair"
                })
                .font(theme::bold(16.)),
            );
        }
        if self.local.tab == Tab::Edit {
            self.adjustments(ui);
            return;
        }
        ui.horizontal(|ui| {
            if ui.small_button("Undo").clicked() {
                self.undo(false);
            }
            if ui.small_button("Redo").clicked() {
                self.undo(true);
            }
            if ui.small_button("Done").clicked() {
                self.local.reset();
            }
        });
        if self.local.tab == Tab::Edit {
            return;
        }
        if self.view != View::Loupe || self.before {
            if ui.button("Return to edited photo").clicked() {
                self.view = View::Loupe;
                self.before = false;
            }
            return;
        }
        let mut s = self.photos[self.active]["settings"].clone();
        if self.local.tab == Tab::Masks {
            self.mask_panel(ui, &mut s)
        } else {
            self.local.repair_panel(ui, &mut s)
        }
        if !self.local.note.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.local.note);
        }
        self.adjust(s);
    }
    pub(super) fn display_mask(&mut self, index: usize) {
        self.local.mask = index;
        self.local.tab = Tab::Masks;
        self.local.photo = Some(self.active);
        self.local.start(Tool::Idle);
        self.local.overlay = true;
        self.before = false;
        self.view = View::Loupe;
    }
    fn mask_panel(&mut self, ui: &mut Ui, s: &mut Value) {
        let n = items(s, "gradients").len();
        self.local.mask = self.local.mask.min(n.saturating_sub(1));
        if matches!(self.local.tool, Tool::Colour(_)) {
            ui.label(self.local.hint());
            ui.weak(
                "Samples use full resolution after repairs, before masks and creative adjustments.",
            );
            if ui.button("Cancel").clicked() {
                self.local.start(Tool::Idle);
            }
            return;
        }
        if self
            .job
            .as_ref()
            .is_some_and(|j| matches!(j.kind, Task::Colour(..)))
        {
            ui.weak("Finishing the previous sample…");
            return;
        }
        ui.collapsing("Automatic masks", |ui| self.auto_masks(ui, s));
        section(ui, "New mask");
        ui.add_enabled_ui(n < 8, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (shape, name) in [
                    ("linear", "Linear"),
                    ("radial", "Radial"),
                    ("brush", "Brush"),
                    ("subject", "Subject"),
                ] {
                    let tool = Tool::New(shape);
                    if ui.selectable_label(self.local.tool == tool, name).clicked() {
                        self.local.start(tool);
                    }
                }
                if ui
                    .button("Luminance")
                    .on_hover_text("Select a range from dark to light")
                    .clicked()
                {
                    self.new_luminance(s);
                }
                if ui.button("Point Colour")
                    .on_hover_text("Sample a colour, refine its range and shift its hue, saturation or luminance.")
                    .clicked() {
                    self.local.pick_point(point::Pick::New);
                }
                if ui
                    .button("Colour range")
                    .on_hover_text("Sample a colour on the photo")
                    .clicked()
                {
                    self.local.start(Tool::Colour(ColourTarget::New));
                }
            });
        });
        if matches!(self.local.tool, Tool::New(_) | Tool::Colour(_)) {
            ui.label(self.local.hint());
            if self.local.brush() {
                self.local.brush_size(ui);
            }
            if ui.button("Cancel").clicked() {
                self.local.start(Tool::Idle);
            }
            return;
        }
        if items(s, "gradients").is_empty() {
            self.local.start(Tool::Idle);
            ui.weak("Draw on the photo or select a range of brightness or colour.");
            return;
        }
        let index = self.local.mask;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("layers")
                .width(ui.available_width())
                .selected_text(mask_name(&s["gradients"][index], index))
                .show_ui(ui, |ui| {
                    for (i, g) in items(s, "gradients").iter().enumerate() {
                        if ui
                            .selectable_value(&mut self.local.mask, i, mask_name(g, i))
                            .changed()
                        {
                            self.local.start(Tool::Idle);
                        }
                    }
                });
        });
        let i = self.local.mask;
        let mask = &mut s["gradients"][i];
        let shape = string(mask, "shape").to_owned();
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.local.overlay, "Show mask  O");
            let mut invert = mask["invert"] == true;
            if ui.checkbox(&mut invert, "Invert").changed() {
                mask["invert"] = json!(invert);
            }
        });
        self.local.mask_view_picker(ui);
        ui.horizontal_wrapped(|ui| {
            for (tool, title) in [
                (Tool::Paint, "Paint"),
                (Tool::Erase, "Erase"),
                (Tool::Position, "Reposition"),
            ] {
                if tool == Tool::Position && !can_reposition(mask) {
                    if self.local.tool == Tool::Position {
                        self.local.start(Tool::Idle);
                    }
                    continue;
                }
                let on = self.local.tool == tool;
                if ui.selectable_label(on, title).clicked() {
                    self.local.start(if on { Tool::Idle } else { tool });
                }
            }
        });
        if self.local.tool != Tool::Idle {
            ui.weak(if self.local.tool == Tool::Position {
                match shape.as_str() {
                    "linear" => "Drag from full strength toward the unaffected area.",
                    "subject" => "Drag from the subject to the background.",
                    _ => "Drag from the centre to the outer edge.",
                }
            } else {
                self.local.hint()
            });
            if self.local.brush() {
                self.local.brush_size(ui);
            }
        }
        if !mask["colour"].is_object() {
            self.local.point_panel(ui, mask);
        }
        if !mask["point_colour"].is_object() {
            self.local.swatch_panel(ui, mask);
        }
        if luminance::panel(ui, mask) {
            self.local.overlay = true;
            self.last_change = None;
        }
        if shape == "matte" {
            let mut refine = mask["refine"] == true;
            if ui
                .checkbox(&mut refine, "Refine edges with photo detail")
                .changed()
            {
                mask["refine"] = json!(refine);
            }
        }
        if shape == "subject" {
            let current = if mask["solid"] == true {
                3
            } else if mask["pattern"] == true {
                2
            } else if mask["refine"] == true {
                1
            } else {
                0
            };
            let mut choice = current;
            let modes = [
                "Standard",
                "Fine edges",
                "Patterned background",
                "Solid background",
            ];
            egui::ComboBox::from_id_salt("subject-mode")
                .width(ui.available_width())
                .selected_text(modes[current])
                .show_ui(ui, |ui| {
                    for (j, name) in modes.iter().enumerate() {
                        ui.selectable_value(&mut choice, j, *name);
                    }
                });
            if current != choice {
                mask["refine"] = json!(matches!(choice, 1 | 2));
                mask["pattern"] = json!(choice == 2);
                mask["solid"] = json!(choice == 3);
            }
        }
        ui.separator();
        for (key, title, lo, hi) in [
            ("exposure", "Exposure", -4., 4.),
            ("saturation", "Saturation", -100., 100.),
            ("warmth", "Warmth", -100., 100.),
            ("tint", "Tint", -100., 100.),
            ("feather", "Feather", 1., 100.),
            ("opacity", "Opacity", 0., 100.),
        ] {
            let range_mask = matches!(shape.as_str(), "luminance" | "colour");
            if key == "feather"
                && range_mask
                && items(mask, "strokes").is_empty()
                && !self.local.brush()
            {
                continue;
            }
            let default = match key {
                "opacity" => 100.,
                "feather" if shape == "linear" => 100.,
                "feather" => 55.,
                _ => 0.,
            };
            let title = if key == "saturation" && mask["point_colour"].is_object() {
                "Mask saturation"
            } else if range_mask && key == "feather" {
                "Brush feather"
            } else {
                title
            };
            Self::slider(ui, mask, key, title, lo..=hi, default);
        }
        if ui.button("Delete mask").clicked() {
            remove(s, "gradients", i);
            self.local.start(Tool::Idle);
            self.local.overlay = false;
            self.last_change = None;
        }
    }
}
impl Local {
    fn brush_size(&mut self, ui: &mut Ui) {
        if let Some(value) = adjustments::percent(
            ui,
            "Radius",
            f64::from(self.radius) / 10.,
            0.3..=15.,
            4.,
            0.1,
        ) {
            self.radius = (value * 10.).round() as u16;
        }
    }
    fn repair_panel(&mut self, ui: &mut Ui, s: &mut Value) {
        section(ui, "New repair");
        ui.horizontal(|ui| {
            for (clone, name) in [(false, "Heal"), (true, "Clone")] {
                if ui
                    .selectable_label(self.clone_pixels == clone && self.tool == Tool::Fix, name)
                    .clicked()
                {
                    self.clone_pixels = clone;
                    self.start(Tool::Fix);
                }
            }
        });
        ui.weak(if self.clone_pixels {
            "Copy source pixels exactly."
        } else {
            "Blend the sample with nearby colours."
        });
        ui.label(if self.tool == Tool::Position {
            "Redraw the selected repair from blemish to sample."
        } else {
            self.hint()
        });
        if let Some(size) =
            adjustments::percent(ui, "Radius", self.size * 100., 0.2..=8., 2.5, 0.01)
        {
            self.size = size / 100.;
        }
        let spots = items(s, "spots");
        if spots.is_empty() {
            // A redraw during the first drag must preserve its starting point.
            if self.tool != Tool::Fix {
                self.start(Tool::Fix);
            }
            return;
        }
        self.spot = self.spot.min(spots.len() - 1);
        section(ui, "Saved repairs");
        egui::ComboBox::from_id_salt("spot")
            .width(ui.available_width())
            .selected_text(format!(
                "{}   {} of {}",
                string(&spots[self.spot], "mode"),
                self.spot + 1,
                spots.len()
            ))
            .show_ui(ui, |ui| {
                for (i, item) in spots.iter().enumerate() {
                    ui.selectable_value(
                        &mut self.spot,
                        i,
                        format!("{}   {}", i + 1, string(item, "mode")),
                    );
                }
            });
        let spot = &mut s["spots"][self.spot];
        if let Some(size) = adjustments::percent(
            ui,
            "Size",
            spot["radius"].as_f64().unwrap() * 100.,
            0.2..=8.,
            2.5,
            0.01,
        ) {
            spot["radius"] = json!(size / 100.);
        }
        if let Some(opacity) = adjustments::percent(
            ui,
            "Opacity",
            spot["opacity"].as_f64().unwrap() * 100.,
            1.0..=100.,
            100.,
            1.,
        ) {
            spot["opacity"] = json!(opacity / 100.);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.tool == Tool::Position, "Reposition")
                .clicked()
            {
                self.start(if self.tool == Tool::Position {
                    Tool::Fix
                } else {
                    Tool::Position
                });
            }
            if ui.button("Delete repair").clicked() {
                remove(s, "spots", self.spot);
                self.start(Tool::Fix);
            }
        });
    }
}

impl Local {
    fn push(&mut self, p: Point) {
        if self.brush() {
            if self.path.len() <= 1200
                && self
                    .path
                    .last()
                    .is_none_or(|&last| distance(last, p) > 0.001)
            {
                self.path.push(p);
            }
        } else if self.path.len() == 2 {
            self.path[1] = p;
        } else {
            self.path.push(p);
        }
    }
    fn markers(&self, s: &Value) -> Option<(Point, Point, f32)> {
        if self.tab == Tab::Repair {
            let spot = items(s, "spots").get(self.spot)?;
            Some((
                [spot["x"].as_f64()?, spot["y"].as_f64()?],
                [spot["source_x"].as_f64()?, spot["source_y"].as_f64()?],
                spot["radius"].as_f64()? as f32,
            ))
        } else if matches!(self.tool, Tool::New(_)) {
            None
        } else {
            let g = items(s, "gradients").get(self.mask)?;
            Some((
                serde_json::from_value(g["start"].clone()).ok()?,
                serde_json::from_value(g["end"].clone()).ok()?,
                0.,
            ))
        }
    }
    fn gesture(&mut self, ui: &Ui, rect: Rect, rsp: &Response, s: &Value) -> bool {
        let visible = ui.clip_rect().intersect(rect);
        let map = crop::mapping(s, f64::from(rect.width()) / f64::from(rect.height()));
        let source = |p| map.source(point(rect, p)).map(|n| n.clamp(0., 1.));
        let marker = |p| position(rect, map.display(p));
        let pointer = rsp.interact_pointer_pos();
        let active = self.tool != Tool::Idle;
        if active && (rsp.drag_started() || rsp.clicked()) {
            let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
            self.path.clear();
            self.note.clear();
            if let Some(p) = origin.filter(|p| visible.contains(*p)) {
                self.push(source(p));
            }
        }
        if !self.path.is_empty() {
            if let Some(p) = pointer {
                self.push(source(visible.clamp(p)));
            }
        }
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let short = rect.width().min(rect.height()) / map.fit() as f32;
        let cursor = rsp.hover_pos().filter(|p| visible.contains(*p));
        // Radii are measured in the uncropped source. A circular repair near
        // a corrected edge can appear elliptical in the finished frame.
        let size = if crop::rotation(s).swaps_axes() {
            egui::vec2(rect.height(), rect.width())
        } else {
            rect.size()
        } / map.fit() as f32;
        let circle = |centre: Point, radius: f32, stroke: Stroke| {
            if val(s, "distortion") == 0 {
                painter.circle_stroke(marker(centre), radius, stroke);
                return;
            }
            let outline = (0..64)
                .map(|i| {
                    let offset =
                        egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 64.) * radius / size;
                    marker([
                        centre[0] + f64::from(offset.x),
                        centre[1] + f64::from(offset.y),
                    ])
                })
                .collect();
            painter.add(egui::Shape::closed_line(outline, stroke));
        };
        let ring = |p: Point, r: f32, col: Color32| {
            circle(p, r, Stroke::new(3_f32, Color32::BLACK));
            circle(p, r, Stroke::new(1.5_f32, col));
        };
        if active {
            if let Some(p) = cursor {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                if self.brush() {
                    ring(
                        source(p),
                        short * f32::from(self.radius) / 1000.,
                        Color32::WHITE,
                    );
                } else if self.tab == Tab::Repair {
                    ring(source(p), short * self.size as f32, Color32::WHITE);
                }
            }
        }
        if self.brush() && !self.path.is_empty() {
            let width = (short * f32::from(self.radius) / 500.).max(1.);
            let line: Vec<_> = self.path.iter().map(|&p| marker(p)).collect();
            let colour = if self.tool == Tool::Erase {
                Color32::from_rgb(80, 190, 255)
            } else {
                Color32::from_rgb(255, 60, 110)
            }
            .gamma_multiply(0.6);
            if line.len() > 1 {
                painter.add(egui::Shape::line(line, Stroke::new(width, colour)));
            } else {
                painter.circle_filled(line[0], width / 2., colour);
            }
        } else {
            let marks = if self.path.is_empty() {
                self.markers(s)
            } else {
                Some((
                    self.path[0],
                    *self.path.last().unwrap(),
                    if self.tab == Tab::Repair {
                        self.size as f32
                    } else {
                        0.
                    },
                ))
            };
            if let Some((a, b, r)) = marks {
                let line = [marker(a), marker(b)];
                let radius = (r * short).max(5.);
                painter.line_segment(line, Stroke::new(2.5_f32, Color32::BLACK));
                painter.line_segment(line, Stroke::new(1_f32, Color32::WHITE));
                ring(a, radius, Color32::WHITE);
                ring(b, radius, Color32::from_rgb(92, 193, 255));
                if self.tab == Tab::Masks
                    && (self.tool == Tool::New("radial")
                        || (!matches!(self.tool, Tool::New(_))
                            && s["gradients"][self.mask]["shape"] == "radial"))
                {
                    let delta = egui::vec2((b[0] - a[0]) as f32, (b[1] - a[1]) as f32);
                    circle(
                        a,
                        (size * delta).length(),
                        Stroke::new(1_f32, Color32::WHITE),
                    );
                }
            }
        }
        let end = rsp.drag_stopped() || rsp.clicked();
        if !end && !ui.input(|i| i.pointer.primary_down()) {
            self.path.clear();
        }
        end && !self.path.is_empty()
    }
}
impl Room {
    pub(super) fn on_photo(&mut self, ui: &mut Ui, visible: Rect, rsp: &Response) {
        let s = &self.photos[self.active]["settings"];
        let rect = crop::original_rect(visible, s);
        ui.set_clip_rect(ui.clip_rect().intersect(visible));
        if self.local.sampling() {
            if let Some(pos) = rsp
                .hover_pos()
                .filter(|p| rect.contains(*p) && ui.clip_rect().contains(*p))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                ui.painter()
                    .circle_stroke(pos, 7., Stroke::new(3_f32, Color32::BLACK));
                ui.painter()
                    .circle_stroke(pos, 7., Stroke::new(1_f32, Color32::WHITE));
                if rsp.clicked() && self.ready() {
                    let (task, command) = if let Tool::Colour(target) = self.local.tool {
                        (Task::Colour(self.active, target, s.clone()), "colour")
                    } else if self.local.sampling_film() {
                        self.local.sample(false);
                        (Task::FilmBase(self.active, s.clone()), "film-base")
                    } else {
                        self.local.sample(false);
                        (Task::Neutral(self.active, s.clone()), "neutral")
                    };
                    let [x, y] =
                        crop::mapping(s, f64::from(rect.width()) / f64::from(rect.height()))
                            .source(point(rect, pos))
                            .map(|n| n.clamp(0., 1.));
                    self.start(
                        ui.ctx(),
                        task,
                        vec![
                            command.into(),
                            self.root.clone(),
                            x.to_string(),
                            y.to_string(),
                        ],
                        Some(self.photos[self.active].clone()),
                    );
                }
            }
            return;
        }
        if self.local.gesture(ui, rect, rsp, s) {
            let mut settings = s.clone();
            match self.local.finish(&mut settings) {
                Err(msg) => self.local.note = msg.into(),
                Ok(()) => {
                    self.last_change = None;
                    self.adjust(settings);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_repair_survives_redraw_and_reposition_changes_only_coordinates() {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut local = Local {
            tab: Tab::Repair,
            tool: Tool::Fix,
            clone_pixels: true,
            ..Default::default()
        };
        let mut s = json!({});
        local.push([0.2, 0.4]);
        for _ in 0..3 {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(208.);
                    local.repair_panel(ui, &mut s);
                });
            });
        }
        local.push([0.6, 0.7]);
        local.finish(&mut s).unwrap();
        assert_eq!(s["spots"][0]["x"], 0.2);
        assert_eq!(s["spots"][0]["source_y"], 0.7);
        local.start(Tool::Position);
        local.push([0., 0.]);
        local.push([1., 1.]);
        local.finish(&mut s).unwrap();
        assert_eq!(items(&s, "spots").len(), 1);
        assert_eq!(s["spots"][0]["source_x"], 1.);
        assert_eq!(s["spots"][0]["mode"], "clone");
        remove(&mut s, "spots", 0);
        assert_eq!(s, json!({}));
    }
    #[test]
    fn dragging_on_a_turned_crop_places_repair_in_original_coordinates() {
        for (rotation, from, to) in [
            (json!([1, 0]), 0.25, 0.75),
            (json!([1, 0, true]), 0.75, 0.25),
        ] {
            check_repair(rotation, 0, from, to);
        }
        // 400 x 300 full frame, 50 x 75 offset from the centre.
        let scale =
            1. / (1.0_f64 + 0.4 * (50. * 50. + 75. * 75.) / (200. * 200. + 150. * 150.)).sqrt();
        check_repair(json!([1, 0]), 100, 0.5 - 0.25 * scale, 0.5 + 0.25 * scale);
    }
    fn check_repair(rotation: Value, lens: i16, from: f64, to: f64) {
        let ctx = Context::default();
        let mut room = Room {
            photos: vec![
                json!({"settings":{"crop":[0.25,0.0,0.75,1.0],"rotation":rotation,"distortion":lens}}),
            ],
            visible: vec![0],
            ..Default::default()
        };
        room.local.tab = Tab::Repair;
        room.local.start(Tool::Fix);
        let visible = Rect::from_min_max(pos2(100., 100.), pos2(300., 400.));
        let a = pos2(150., 175.);
        let b = pos2(250., 325.);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(a)],
            vec![button(a, true)],
            vec![egui::Event::PointerMoved(b)],
            vec![button(b, false)],
        ] {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let rsp = ui.interact(
                            visible,
                            ui.id().with("photo"),
                            egui::Sense::click_and_drag(),
                        );
                        room.on_photo(ui, visible, &rsp);
                    });
                },
            );
        }
        let spot = &room.photos[0]["settings"]["spots"][0];
        let dy = (to - from).abs() / 4.;
        for (key, expected) in [
            ("x", from),
            ("y", 0.5 + dy),
            ("source_x", to),
            ("source_y", 0.5 - dy),
        ] {
            let actual = spot[key].as_f64().unwrap();
            assert!(
                (actual - expected).abs() < 1e-10,
                "{key} was {actual}, expected {expected}"
            );
        }
        assert_eq!(room.changes.len(), 1);
    }

    #[test]
    fn draws_in_image_space_and_brush_respects_inversion() {
        let rect = Rect::from_min_max(pos2(100., 120.), pos2(500., 320.));
        let mut local = Local {
            tab: Tab::Masks,
            ..Default::default()
        };
        let mut s = json!({});
        for shape in ["radial", "linear", "subject", "brush"] {
            local.start(Tool::New(shape));
            local.push(point(rect, pos2(200., 220.)));
            local.push(point(rect, pos2(540., 100.)));
            local.finish(&mut s).unwrap();
            let g = &s["gradients"][local.mask];
            if shape == "brush" {
                assert_eq!(g["strokes"][0]["points"], json!([[2500, 5000], [10000, 0]]));
            } else {
                assert_eq!(g["start"], json!([0.25, 0.5]));
                assert_eq!(g["end"], json!([1.0, 0.0]));
            }
            assert_eq!(local.overlay(&s), Some(local.mask));
        }
        s["gradients"][3]["invert"] = json!(true);
        local.start(Tool::Erase);
        local.push([0.25, 0.6]);
        local.finish(&mut s).unwrap();
        assert_eq!(s["gradients"][3]["strokes"][1]["erase"], false);
        local.reset();
        assert_eq!(local.overlay(&s), None);
    }
    #[test]
    fn invalid_draws_leave_the_last_valid_version_intact() {
        let mut local = Local {
            tab: Tab::Masks,
            tool: Tool::New("linear"),
            ..Default::default()
        };
        let mut s = json!({});
        local.push([0.5, 0.5]);
        assert!(local.finish(&mut s).is_err());
        assert_eq!(s, json!({}));
        local.start(Tool::New("brush"));
        local.path = vec![[0.4, 0.7]; 1201];
        assert!(local.finish(&mut s).is_err());
        assert_eq!(s, json!({}));
        for _ in 0..8 {
            local.start(Tool::New("brush"));
            local.push([0.2, 0.6]);
            local.finish(&mut s).unwrap();
        }
        let before = s.clone();
        local.start(Tool::New("subject"));
        local.path = vec![[0.2, 0.3], [0.5, 0.6]];
        assert!(local.finish(&mut s).is_err());
        assert_eq!(before, s);
    }
}
