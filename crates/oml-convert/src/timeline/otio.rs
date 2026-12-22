//! JSON-only reference discovery. Never call a linker or load a plugin.
use super::{Evidence, json};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::collections::BTreeSet;

fn time(v: &Value) -> bool {
    v["OTIO_SCHEMA"] == "RationalTime.1"
        && v.as_object().is_some_and(|m| m.len() == 3)
        && v["rate"].as_f64().is_some_and(|f| f > 0.)
        && v["value"].is_number()
}
fn range(v: &Value) -> bool {
    v["OTIO_SCHEMA"] == "TimeRange.1"
        && v.as_object().is_some_and(|m| m.len() == 3)
        && time(&v["start_time"])
        && time(&v["duration"])
        && v["duration"]["value"].as_f64().is_some_and(|n| n >= 0.)
}

fn allowed(kind: &str, key: &str) -> bool {
    match key {
        "OTIO_SCHEMA" | "name" | "metadata" => true,
        "tracks" | "global_start_time" => kind == "Timeline.1",
        "children" => matches!(kind, "Track.1" | "Stack.1"),
        "kind" => kind == "Track.1",
        "media_reference" => kind == "Clip.1",
        "media_references" | "active_media_reference_key" => kind == "Clip.2",
        "available_range" | "available_image_bounds" | "target_url" => {
            kind == "ExternalReference.1"
        }
        "source_range" | "effects" | "markers" | "enabled" | "color" => {
            !matches!(kind, "Timeline.1" | "ExternalReference.1")
        }
        _ => false,
    }
}

#[derive(Default)]
struct Scan<'a> {
    evidence: Evidence,
    active: BTreeSet<&'a str>,
    inactive: BTreeSet<&'a str>,
}
impl<'a> Scan<'a> {
    fn warn(&mut self, label: &str) {
        if !self.evidence.issues.iter().any(|s| s == label) {
            self.evidence.issues.push(label.into());
        }
    }
    fn inspect(&mut self, v: &Value, kind: &str) {
        if v.as_object()
            .is_some_and(|m| m.keys().any(|k| !allowed(kind, k)))
        {
            self.warn("OTIO contains unsupported fields");
        }
        if ["name", "color"]
            .iter()
            .any(|k| !v[k].is_null() && !v[k].is_string())
        {
            self.warn("OTIO unsupported descriptive fields");
        }
        if v.get("metadata")
            .is_some_and(|x| !x.as_object().is_some_and(serde_json::Map::is_empty))
        {
            self.warn("OTIO custom metadata requires review");
        }
        for (key, msg) in [
            ("effects", "OTIO effects require review"),
            ("markers", "OTIO markers require review"),
        ] {
            if v.get(key)
                .is_some_and(|x| !x.as_array().is_some_and(Vec::is_empty))
            {
                self.warn(msg);
            }
        }
        if v.get("enabled").is_some_and(|x| x != true) {
            self.warn("OTIO disabled or ambiguous item included");
        }
        if ["source_range", "available_range"]
            .iter()
            .any(|k| !v[k].is_null() && !range(&v[k]))
        {
            self.warn("OTIO time range requires review");
        }
        if !v["available_image_bounds"].is_null() {
            self.warn("OTIO image bounds require review");
        }
    }
    fn reference(&mut self, r: &'a Value, active: bool) -> Result<()> {
        let kind = &r["OTIO_SCHEMA"];
        if kind.is_null() || kind == "MissingReference.1" {
            self.warn("OTIO missing media reference");
        } else if kind != "ExternalReference.1" {
            self.warn("OTIO unsupported media reference");
        } else {
            self.inspect(r, "ExternalReference.1");
            let url = r["target_url"].as_str().unwrap_or("");
            ensure!(
                !url.chars().any(char::is_control),
                "Invalid control character in OTIO target"
            );
            if url.trim().is_empty() {
                self.warn("OTIO missing media target");
            } else if active {
                if self.active.insert(url) {
                    self.evidence.refs.push(url.into());
                }
            } else if self.inactive.insert(url) {
                self.evidence.alternatives.push(url.into());
            }
        }
        Ok(())
    }
    fn variants(&mut self, v: &'a Value) -> Result<()> {
        let Some(options) = v["media_references"].as_object().filter(|m| !m.is_empty()) else {
            self.warn("OTIO missing media references");
            return Ok(());
        };
        let key = v["active_media_reference_key"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && options.contains_key(*s));
        if let Some(k) = key {
            self.reference(&options[k], true)?;
        } else {
            self.warn("OTIO active media selection unresolved");
        }
        let mut others: Vec<_> = options.keys().filter(|k| Some(k.as_str()) != key).collect();
        others.sort_unstable();
        for k in others {
            self.reference(&options[k], false)?;
        }
        Ok(())
    }
    fn visit(&mut self, v: &'a Value, expected: Option<&str>) -> Result<()> {
        let kind = v["OTIO_SCHEMA"].as_str().unwrap_or("");
        if expected.map_or(
            !matches!(kind, "Stack.1" | "Track.1" | "Clip.1" | "Clip.2" | "Gap.1"),
            |k| k != kind,
        ) {
            self.warn("OTIO unsupported or misplaced timeline item");
            return Ok(());
        }
        self.inspect(v, kind);
        match kind {
            "Timeline.1" => {
                if !v["global_start_time"].is_null() && !time(&v["global_start_time"]) {
                    self.warn("OTIO start time requires review");
                }
                self.visit(&v["tracks"], Some("Stack.1"))?;
            }
            "Track.1" | "Stack.1" => {
                if kind == "Track.1" && v.get("kind").is_some_and(|k| k != "Video" && k != "Audio")
                {
                    self.warn("OTIO track kind requires review");
                }
                if let Some(children) = v["children"].as_array() {
                    for child in children {
                        self.visit(child, None)?;
                    }
                } else {
                    self.warn("OTIO missing timeline children");
                }
            }
            "Clip.1" => self.reference(&v["media_reference"], true)?,
            "Clip.2" => self.variants(v)?,
            _ => (),
        }
        Ok(())
    }
}

// Walk every object independently for a clean audit, without relying on
// timeline placement or following any manifest edges.
fn crosscheck(root: &Value, scan: &Scan) -> bool {
    let mut pending = vec![root];
    let (mut active, mut other) = (BTreeSet::new(), BTreeSet::new());
    while let Some(v) = pending.pop() {
        if let Some(children) = v.as_array() {
            pending.extend(children);
        }
        if let Some(map) = v.as_object() {
            pending.extend(map.values());
            match v["OTIO_SCHEMA"].as_str() {
                Some("Clip.1") => {
                    active.insert(v["media_reference"]["target_url"].as_str().unwrap_or(""));
                }
                Some("Clip.2") => {
                    let Some(options) = v["media_references"].as_object() else {
                        return false;
                    };
                    for (key, r) in options {
                        let set = if key == &v["active_media_reference_key"] {
                            &mut active
                        } else {
                            &mut other
                        };
                        set.insert(r["target_url"].as_str().unwrap_or(""));
                    }
                }
                _ => (),
            }
        }
    }
    active == scan.active
        && other
            .difference(&active)
            .eq(scan.inactive.difference(&active))
}

pub(super) fn scan(raw: &[u8], audit: bool) -> Result<Evidence> {
    ensure!(
        raw.len() <= 8 * 1024 * 1024,
        "Expected at most 8 MiB of OTIO JSON"
    );
    let root = json::parse(raw)?;
    let mut s = Scan::default();
    s.visit(&root, Some("Timeline.1"))?;
    if s.active.is_empty() && s.inactive.is_empty() {
        s.warn("OTIO no external media targets found");
    }
    if audit && s.evidence.issues.is_empty() && !crosscheck(&root, &s) {
        s.warn("OTIO active reference cross-check failed");
    }
    s.evidence
        .alternatives
        .retain(|s0| !s.active.contains(s0.as_str()));
    Ok(s.evidence)
}
