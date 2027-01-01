//! Lightroom's serialized tables are data. Only descend into the known
//! Develop wrappers. Never interpret a script or flatten an unknown table.
use super::{preset, Frame, Mode};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Reader<'a>(&'a str);

#[derive(Clone, Copy)]
enum Entry<'a> {
    Scalar(&'a str),
    Table(&'a str),
}
type Fields<'a> = BTreeMap<&'a str, Entry<'a>>;

impl<'a> Reader<'a> {
    fn eat(&mut self, prefix: &str) -> bool {
        if let Some(rest) = self.0.strip_prefix(prefix) {
            self.0 = rest;
            return true;
        }
        false
    }

    fn space(&mut self) -> Result<()> {
        loop {
            self.0 = self.0.trim_start();
            if !self.eat("--") {
                return Ok(());
            }
            if self.eat("[[") {
                self.0 = self
                    .0
                    .split_once("]]")
                    .context("Incomplete preset comment")?
                    .1;
            } else {
                ensure!(!self.0.starts_with("[="), "Unsupported long comment");
                self.0 = self.0.trim_start_matches(|c| !matches!(c, '\r' | '\n'));
            }
        }
    }

    // The returned slice excludes the quotes. Escapes are decoded only
    // when displaying a title, never as a second round of assignments.
    fn quoted(&mut self) -> Result<&'a str> {
        let quote = self.0.as_bytes()[0];
        let mut escaped = false;
        for (i, b) in self.0.bytes().enumerate().skip(1) {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                let value = &self.0[1..i];
                self.0 = &self.0[i + 1..];
                return Ok(value);
            }
        }
        bail!("Incomplete quoted preset value")
    }

    fn table(&mut self) -> Result<&'a str> {
        let start = self.0;
        let mut depth = 1;
        loop {
            self.space()?;
            if self.eat("}") {
                depth -= 1;
                if depth == 0 {
                    return Ok(&start[..start.len() - self.0.len() - 1]);
                }
            } else if self.eat("{") {
                depth += 1;
                ensure!(depth <= 64, "Preset nesting too deep");
            } else if self.0.starts_with(['"', '\'']) {
                self.quoted()?;
            } else {
                ensure!(
                    !self.0.starts_with("[[") && !self.0.starts_with("[="),
                    "Unsupported long string"
                );
                let next = self.0.chars().next().context("Incomplete preset table")?;
                self.0 = &self.0[next.len_utf8()..];
            }
        }
    }

    fn scalar(&mut self) -> Result<&'a str> {
        if self.0.starts_with(['"', '\'']) {
            return self.quoted();
        }
        let end = self
            .0
            .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '+' | '-' | '.' | '_'))
            .unwrap_or(self.0.len());
        let end = self.0[..end].find("--").unwrap_or(end);
        ensure!(end != 0, "Expected a literal preset value");
        let (value, rest) = self.0.split_at(end);
        self.0 = rest;
        Ok(value)
    }

    fn separator(&mut self) -> Result<()> {
        self.space()?;
        ensure!(
            self.0.is_empty() || self.eat(",") || self.eat(";"),
            "Expected a preset separator"
        );
        self.space()
    }

    fn fields(mut self) -> Result<Fields<'a>> {
        let mut map = Fields::new();
        self.space()?;
        while !self.0.is_empty() {
            let bracket = self.eat("[");
            self.space()?;
            let key = self.scalar()?;
            ensure!(
                key.len() <= 128 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "Invalid preset field"
            );
            self.space()?;
            if bracket {
                ensure!(self.eat("]"), "Incomplete preset key");
                self.space()?;
            }
            ensure!(self.eat("="), "Expected a preset assignment");
            self.space()?;
            let entry = if self.eat("{") {
                Entry::Table(self.table()?)
            } else {
                Entry::Scalar(self.scalar()?)
            };
            ensure!(
                map.insert(key, entry).is_none(),
                "Duplicate adjustment {key}"
            );
            self.separator()?;
        }
        Ok(map)
    }
}

fn unwrap_table<'a>(entry: Entry<'a>) -> Result<Fields<'a>> {
    match entry {
        Entry::Table(inner) => Reader(inner).fields(),
        _ => bail!("Expected a Lightroom settings table"),
    }
}

fn title(fields: &Fields<'_>) -> Option<String> {
    ["title", "internalName"].into_iter().find_map(|key| {
        let Entry::Scalar(raw) = fields.get(key)? else {
            return None;
        };
        let mut chars = raw.trim().chars();
        let mut label = String::new();
        while let Some(c) = chars.next() {
            label.push(match c {
                '\\' => match chars.next()? {
                    '\\' => '\\',
                    '"' => '"',
                    '\'' => '\'',
                    'r' | 't' | 'n' => ' ',
                    _ => return None,
                },
                c if c.is_control() => ' ',
                _ => c,
            })
        }
        (!label.trim().is_empty()).then_some(label)
    })
}

fn curve(entry: Entry<'_>) -> Option<Value> {
    let Entry::Table(inner) = entry else {
        return None;
    };
    let mut reader = Reader(inner);
    reader.space().ok()?;
    let mut points = Vec::new();
    while !reader.0.is_empty() {
        if points.len() == 512 {
            return None;
        }
        points.push(reader.scalar().ok()?.parse::<i64>().ok()?);
        reader.separator().ok()?;
    }
    points
        .len()
        .is_multiple_of(2)
        .then(|| json!(points.as_chunks::<2>().0))
}

pub(super) fn translate(data: &str, frame: Option<Frame<'_>>) -> Result<(Value, Option<String>)> {
    parse(data, frame, Mode::Import)
}

pub(super) fn parse(
    data: &str,
    frame: Option<Frame<'_>>,
    mode: Mode,
) -> Result<(Value, Option<String>)> {
    ensure!(data.len() <= 512 * 1024, "Adjustment data too large");
    let mut reader = Reader(data.trim_start_matches('\u{feff}'));
    reader.space()?;
    let mut root = if reader.eat("{") {
        let block = reader.table()?;
        reader.separator()?;
        ensure!(reader.0.is_empty(), "Unexpected data after Lightroom table");
        Reader(block).fields()?
    } else {
        reader.fields()?
    };
    if let Some(s) = root.remove("s") {
        ensure!(root.is_empty(), "Unexpected data outside Lightroom table");
        root = unwrap_table(s)?;
    }
    if let Some(Entry::Scalar(kind)) = root.get("type") {
        ensure!(
            kind.eq_ignore_ascii_case("Develop"),
            "Expected a Develop preset"
        );
    }
    let name = title(&root);
    if let Some(value) = root.remove("value") {
        ensure!(!root.contains_key("settings"), "Ambiguous preset settings");
        root = unwrap_table(value)?;
    }
    if let Some(settings) = root.remove("settings") {
        root = unwrap_table(settings)?;
    }
    let mut fields = BTreeMap::new();
    let mut curves = BTreeMap::new();
    for (key, entry) in root {
        match key {
            "id" | "internalName" | "title" | "type" | "version" | "uuid" => (),
            "ToneCurve"
            | "ToneCurvePV2012"
            | "ToneCurvePV2012Red"
            | "ToneCurvePV2012Green"
            | "ToneCurvePV2012Blue" => {
                // Hand incomplete pairs to the existing per-channel recovery.
                curves.insert(key, curve(entry).unwrap_or(Value::Null));
            }
            _ => {
                let scalar = match entry {
                    Entry::Scalar(value) => value,
                    Entry::Table(_) => "",
                };
                fields.insert(key, scalar);
            }
        }
    }
    Ok((preset::translate(data, fields, curves, frame, mode)?, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_develop_settings_can_supply_adjustments() {
        let data = r#"-- Preset comment: Exposure2012=3
        s = { type='Develop', title="Côte, Exposure2012=2, \"été\"",
            Sharpness=50, value={ Exposure2012=1, settings={
                ["Contrast2012"]=22; -- Texture=5, }
                MaskGroupBasedCorrections={{ Name='}', Sharpness=120, settings={ Clarity2012=100 } }},
                --[[ Ignore } , Texture=77, ]]
                Vibrance=10, Exposure2012=-2.5e-1, EnableDetail=false,
            }}, }"#;
        let (parsed, label) = translate(data, None).unwrap();
        assert_eq!(label.as_deref(), Some("Côte, Exposure2012=2, \"été\""));
        assert_eq!(
            parsed["changes"],
            json!({"contrast":1.22,"vibrance":10,"exposure":-0.25,"enable_sharpen":false,"enable_noise":false})
        );
        assert_eq!(parsed["skipped"], json!(["MaskGroupBasedCorrections"]));
    }

    #[test]
    fn recovers_global_values_and_unaffected_channels() {
        for bad in ["{0,2,255}", "{0,2,bad,3}", "{}", "false"] {
            let data = format!("s = {{ settings={{ToneCurvePV2012Red={bad}, ToneCurvePV2012Blue={{0;2;255;248;}}, Shadows2012=-18}} }}");
            let (parsed, _) = translate(&data, None).unwrap();
            assert_eq!(parsed["skipped"], json!(["ToneCurvePV2012Red"]));
            assert_eq!(
                parsed["changes"],
                json!({"point_curves":{"blue":[[0,2],[255,248]]},"shadows":-18})
            );
        }
    }

    #[test]
    fn accepts_catalog_and_legacy_shapes_without_evaluating_expressions() {
        for data in [
            "Exposure2012=-1.25",
            "{Exposure2012='-1.25'}",
            "s = { Exposure2012=-1.25, }",
            "\u{feff}settings = { Exposure2012=-1.25 }",
        ] {
            assert_eq!(
                translate(data, None).unwrap().0["changes"],
                json!({"exposure":-1.25})
            );
        }
        for data in [
            "s={Vibrance=25",
            "s={Vibrance=2} }",
            "s={title='incomplete,Exposure2012=1,}",
            "s={Exposure2012=0,Exposure2012=1}",
            "s={settings={Vibrance=2},value={settings={Vibrance=3}}}",
            "s={type='Export',value={settings={Vibrance=3}}}",
            "s={Exposure2012=1} --[[ unfinished",
            "s={Vibrance=2} os.execute('ignored')",
            "s={Vibrance=2, Exposure2012=math.random()}",
            "s={Vibrance=2, Sharpness=1+2+value()}",
            "s={title='Snow, Exposure2012=1, winter'}",
            "s={settings={ToneCurvePV2012Red={0,2,255}}}",
        ] {
            assert!(translate(data, None).is_err(), "{data}");
        }
        let nested = format!(
            "s={{Vibrance=2,Mask={}{} }}",
            "{".repeat(65),
            "}".repeat(65)
        );
        assert!(translate(&nested, None).is_err());
    }
}
