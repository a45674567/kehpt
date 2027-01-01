//! Keep a refresh review proportional to the visible changes, even for a
//! newly connected drive with tens of thousands of originals.
use super::*;
use crate::canvas::quantity;

pub(super) fn size(bytes: i64) -> String {
    let bytes = bytes as f64;
    if bytes < 1e6 {
        format!("{:.1} KB", bytes / 1e3)
    } else if bytes < 1e9 {
        format!("{:.1} MB", bytes / 1e6)
    } else {
        format!("{:.2} GB", bytes / 1e9)
    }
}

fn rating(value: &Value) -> String {
    match value.as_u64() {
        Some(n @ 1..=5) => quantity(n as usize, "star"),
        _ => "Unrated".into(),
    }
}

fn description(key: &str, item: &Value) -> String {
    if key == "newOriginals" {
        return quantity(val(item, "versions") as usize, "version");
    }
    let name = string(item, "version");
    if key == "additions" {
        return format!("{name}  ·  {}", rating(&item["star"]));
    }
    let mut details = Vec::new();
    for field in item["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let detail = match field {
            "star" if key == "copies" => format!(
                "Kehpt {}  ·  Lightroom {}",
                rating(&item["previousStar"]),
                rating(&item["star"])
            ),
            "star" => format!(
                "{} → {}",
                rating(&item["previousStar"]),
                rating(&item["star"])
            ),
            "settings" => "Adjustments".into(),
            "label" => "Colour label".into(),
            "flag" => "Pick flag".into(),
            "keywords" => "Keywords".into(),
            "collections" => "Collections".into(),
            "stack" | "position" => {
                let (label, old, new) = if field == "stack" {
                    ("Stack", "previousStack", "stack")
                } else {
                    ("Position", "previousPosition", "position")
                };
                let number = |key: &str| {
                    item[key]
                        .as_number()
                        .map_or_else(|| "–".into(), ToString::to_string)
                };
                format!("{label} {} → {}", number(old), number(new))
            }
            "name" => format!("Previously {}", string(item, "previous")),
            _ => continue,
        };
        details.push(detail);
    }
    if details.is_empty() {
        details.push("Catalog metadata".into());
    }
    format!("{name}  ·  {}", details.join("  ·  "))
}

pub(super) fn show(ui: &mut Ui, changes: &Value) {
    section(ui, "What will change");
    let mut any = false;
    for (key, title) in [
        ("copies", "Keep both versions"),
        ("newOriginals", "New originals"),
        ("updates", "Updates to existing versions"),
        ("additions", "New versions on existing photos"),
    ] {
        let Some(rows) = changes[key].as_array().filter(|r| !r.is_empty()) else {
            continue;
        };
        any = true;
        if key == "copies" {
            ui.label("Your edits stay in place. Kehpt will save the Lightroom edits as separate versions.");
        }
        let mut label = format!("{title}  ·  {}", rows.len());
        if key == "newOriginals" {
            label.push_str(&format!("  ·  {}", size(val(changes, "newBytes"))));
        }
        egui::CollapsingHeader::new(label)
            .id_salt(("refresh", key))
            .default_open(key == "copies")
            .show(ui, |ui| {
                let height = ui.text_style_height(&egui::TextStyle::Body);
                let row_height = height * 2. + ui.spacing().item_spacing.y;
                egui::ScrollArea::vertical()
                    .id_salt(("versions", key))
                    .max_height(4. * (row_height + ui.spacing().item_spacing.y))
                    .show_rows(ui, row_height, rows.len(), |ui, range| {
                        for row in &rows[range] {
                            let path = string(row, "photo");
                            let details = description(key, row);
                            ui.add(egui::Label::new(RichText::new(path).strong()).truncate())
                                .on_hover_text(path);
                            ui.add(egui::Label::new(&details).truncate())
                                .on_hover_text(&details);
                        }
                    });
            });
    }
    if !any {
        ui.label("No changes to available photos or versions.");
    } else {
        ui.weak(format!(
            "Unchanged versions  ·  {}",
            val(changes, "unchanged")
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_positions_are_named_even_when_the_stack_number_has_not_changed() {
        let changed =
            json!({"version":"Portrait","fields":["position"],"previousPosition":10,"position":2});
        assert_eq!(
            description("updates", &changed),
            "Portrait  ·  Position 10 → 2"
        );
        let moved = json!({"version":"Portrait","fields":["stack","position"],"previousStack":12,"previousPosition":2});
        assert_eq!(
            description("copies", &moved),
            "Portrait  ·  Stack 12 → –  ·  Position 2 → –"
        );
    }

    #[test]
    fn copies_distinguish_two_ratings_from_an_update() {
        let row = json!({"version":"Film","fields":["star","settings"],"previousStar":5,"star":1});
        let both = description("copies", &row);
        assert!(both.contains("Kehpt 5 stars") && both.contains("Lightroom 1 star"));
        assert!(both.contains("Adjustments"));
        assert!(description("updates", &row).contains("5 stars → 1 star"));
    }

    #[test]
    fn large_refresh_limits_drawing_in_both_themes() {
        let row = json!({"version":"Film","photo":"Album/".repeat(35),"fields":["star","settings"],"previousStar":5,"star":1});
        let changes = json!({"copies":vec![row;10000],"newOriginals":[{"photo":"New","versions":2}],"newBytes":512000});
        for (width, light) in [(320., true), (800., false)] {
            let ctx = Context::default();
            theme::install(&ctx);
            theme::appearance(&ctx, light);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    show(ui, &changes);
                    assert!(ui.min_rect().width() <= available + 1.);
                });
            });
            assert!(!output.shapes.is_empty() && output.shapes.len() < 180);
        }
    }
}
