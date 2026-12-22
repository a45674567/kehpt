//! Resolve conflicts by property. An approval binds the revision, file,
//! selected values and their origins, and gets invalidated on any change.
use super::{Asset, compat, tags, text};
use crate::vault::{Vault, audit};
use anyhow::{Context, Result, ensure};
use clap::Args;
use rusqlite::params;
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, fs, path::Path};
use uuid::Uuid;

pub type Fields = Map<String, Value>;
const SOURCES: &[(&str, &[&str])] = &[
    (
        "title",
        &["XMP-dc:Title", "IPTC:ObjectName", "IFD0:XPTitle"],
    ),
    (
        "creator",
        &["XMP-dc:Creator", "IPTC:By-line", "IFD0:Artist"],
    ),
    (
        "description",
        &[
            "XMP-dc:Description",
            "IPTC:Caption-Abstract",
            "IFD0:ImageDescription",
        ],
    ),
    (
        "rights",
        &["XMP-dc:Rights", "IPTC:CopyrightNotice", "IFD0:Copyright"],
    ),
    ("credit", &["XMP-photoshop:Credit", "IPTC:Credit"]),
    ("rating", &["XMP-xmp:Rating", "IFD0:Rating"]),
    (
        "captured",
        &[
            "ExifIFD:DateTimeOriginal",
            "XMP-exif:DateTimeOriginal",
            "XMP-photoshop:DateCreated",
        ],
    ),
    ("camera", &["IFD0:Model", "XMP-tiff:Model"]),
    (
        "timecode",
        &[
            "ffprobe.video",
            "ffprobe.format",
            "XMP-xmpDM:StartTimecodeTimeValue",
        ],
    ),
];

#[derive(Args)]
pub struct Share {
    rev: String,
    file: String,
    #[arg(long,num_args=1..,required_unless_present="clear",conflicts_with="clear")]
    fields: Vec<String>,
    #[arg(long, conflicts_with = "expect")]
    clear: bool,
    #[arg(long)]
    expect: Option<String>,
}

fn scalar(v: &Value) -> bool {
    v.is_string() || v.is_number() || v.is_boolean()
}

fn check_overrides(data: &Value) -> Result<()> {
    for (k, v) in data.as_object().context("Expected a metadata object")? {
        ensure!(
            SOURCES.iter().any(|(name, _)| k == *name),
            "Unknown metadata property"
        );
        if k == "rating" {
            ensure!(
                v.as_i64().is_some_and(|n| (-1..=5).contains(&n)),
                "Use an integer rating from -1 to 5"
            );
        } else {
            ensure!(
                v.as_str().is_some_and(|s| !s.trim().is_empty()),
                "Use nonempty metadata text"
            );
        }
    }
    Ok(())
}
fn value(raw: &Value) -> Option<Value> {
    if let Some(list) = raw.as_array() {
        let words = list
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()?
            .join(" / ");
        return (!words.trim().is_empty()).then_some(Value::String(words));
    }
    (scalar(raw) && raw.as_str().is_none_or(|s| !s.trim().is_empty())).then(|| raw.clone())
}

fn resolve(info: &Value) -> Fields {
    let mut result = Fields::new();
    for &(key, sources) in SOURCES {
        let mut candidates = Fields::new();
        let mut chosen = None;
        for origin in std::iter::once("operator").chain(sources.iter().copied()) {
            let raw = match origin {
                "operator" => &info["overrides"][key],
                "ffprobe.video" => info.get("stream_timecode").unwrap_or(&info["timecode"]),
                "ffprobe.format" => &info["format_timecode"],
                _ => &info["embedded"][origin],
            };
            if let Some(val) = value(raw) {
                chosen.get_or_insert(origin);
                candidates.insert(origin.into(), val);
            }
        }
        if let Some(origin) = chosen {
            let selected = &candidates[origin];
            let conflict = candidates.values().any(|v| v != selected);
            result.insert(key.into(),json!({"source":origin,"value":selected,"conflict":conflict,"candidates":candidates}));
        }
    }
    result
}

pub fn columns(info: &Value) -> Fields {
    let mut flat = Fields::new();
    if let Some(custom) = info["custom"].as_object() {
        for (key, v) in custom {
            flat.insert(format!("custom.{key}"), v.clone());
        }
    }
    for (name, record) in resolve(info) {
        for (prefix, prop) in [
            ("meta", "value"),
            ("source", "source"),
            ("conflict", "conflict"),
        ] {
            flat.insert(format!("{prefix}.{name}"), record[prop].clone());
        }
    }
    flat
}

pub fn check(fields: &[String]) -> Result<()> {
    ensure!(
        !fields.is_empty()
            && fields.iter().all(|s| !s.trim().is_empty())
            && fields.iter().collect::<BTreeSet<_>>().len() == fields.len(),
        "Select distinct nonempty fields"
    );
    Ok(())
}

fn technical(key: &str) -> bool {
    matches!(
        key,
        "width" | "height" | "duration" | "codec_name" | "avg_frame_rate" | "mode"
    )
}
pub fn shareable(key: &str) -> bool {
    technical(key)
        || matches!(
            key,
            "meta.title"
                | "meta.description"
                | "meta.rights"
                | "meta.credit"
                | "meta.rating"
                | "meta.timecode"
        )
        || key.strip_prefix("custom.").is_some_and(|k| {
            k.len() <= 64
                && k.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}
fn project(info: &Value, fields: &[String]) -> Result<Fields> {
    check(fields)?;
    let flat = columns(info);
    let mut result = Fields::new();
    for key in fields {
        ensure!(shareable(key), "Restricted field in sharing request");
        let v = if technical(key) {
            info.get(key)
        } else {
            flat.get(key)
        }
        .filter(|v| scalar(v))
        .context("Missing or unsupported field")?;
        let source = if let Some(name) = key.strip_prefix("meta.") {
            flat.get(&format!("source.{name}"))
                .and_then(Value::as_str)
                .context("Missing source")?
        } else if key.starts_with("custom.") {
            "operator"
        } else {
            "ffprobe"
        };
        result.insert(key.clone(), json!({"value":v,"source":source}));
    }
    Ok(result)
}

fn token(rev: &str, file: &str, values: &Fields) -> String {
    compat::digest(&json!([rev, file, values]), true)
}
pub fn approved(rev: &str, file: &str, info: &Value) -> Fields {
    let saved = &info["sharing"];
    let Some(fields) = saved["fields"].as_array().and_then(|a| {
        a.iter()
            .map(|s| s.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
    }) else {
        return Fields::new();
    };
    let Ok(values) = project(info, &fields) else {
        return Fields::new();
    };
    if saved["token"] != token(rev, file, &values) {
        return Fields::new();
    }
    values
        .into_iter()
        .map(|(k, mut entry)| (k, entry["value"].take()))
        .collect()
}
pub fn refresh(rev: &str, file: &str, info: &mut Value) {
    if info.get("sharing").is_some()
        && approved(rev, file, info).is_empty()
        && let Some(obj) = info.as_object_mut()
    {
        obj.remove("sharing");
    }
}
pub fn metadata(v: &Vault, rev: &str, file: &str) -> Result<Value> {
    let asset = Asset::read(&v.db, rev, file)?;
    let info = &asset.info;
    let shared: BTreeSet<_> = approved(rev, file, info)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    Ok(
        json!({"resolved":resolve(info),"custom":info.get("custom").cloned().unwrap_or_else(||json!({})),"shared":shared}),
    )
}

pub fn share(v: &Vault, options: &Share) -> Result<Value> {
    let Share {
        rev,
        file,
        fields,
        clear,
        expect,
    } = options;
    let _lock = v.exclusive()?;
    let db = v.transaction()?;
    let mut info = Asset::read(&db, rev, file)?.info;
    if *clear {
        info.as_object_mut()
            .context("Invalid asset")?
            .remove("sharing");
    } else {
        let approved = project(&info, fields)?;
        let current = token(rev, file, &approved);
        let Some(expected) = expect else {
            return Ok(json!({"revision":rev,"file":file,"preview":approved,"planToken":current}));
        };
        ensure!(
            *expected == current,
            "Values changed. Preview the fields again"
        );
        info["sharing"] =
            json!({"fields":fields,"token":current,"approval":Uuid::new_v4().simple().to_string()});
    }
    db.execute(
        "UPDATE assets SET info=? WHERE rev=? AND fid=?",
        params![info.to_string(), rev, file],
    )?;
    let result = json!({"revision":rev,"file":file,"shared":fields});
    audit(&db, "operator", "share-fields", &result)?;
    db.commit()?;
    Ok(result)
}

// FFprobe stores decimal seconds as text in both versions of the catalogue.
pub fn duration(info: &Value) -> Result<i64> {
    match &info["duration"] {
        Value::String(raw) => millis(&json!(raw.parse::<f64>()?)),
        n => millis(n),
    }
}
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn millis(seconds: &Value) -> Result<i64> {
    if let Some(n) = seconds.as_i64() {
        return n.checked_mul(1000).context("Timestamp out of range");
    }
    let ms = (seconds.as_f64().context("Invalid timestamp")? * 1000.0).round_ties_even();
    ensure!(
        (0.0..9_223_372_036_854_775_808.0).contains(&ms),
        "Timestamp out of range"
    );
    Ok(ms as i64)
}

pub fn annotate(v: &Vault, rev: &str, file: &str, input: &Path) -> Result<Value> {
    let data: Value = serde_json::from_slice(&fs::read(input)?)?;
    ensure!(data.is_object(), "Use a metadata object");
    let overrides = data.get("metadata").cloned().unwrap_or_else(|| json!({}));
    check_overrides(&overrides)?;
    let custom = data.get("custom").cloned().unwrap_or_else(|| json!({}));
    ensure!(
        custom.as_object().is_some_and(|m| m.values().all(scalar)),
        "Use typed scalar fields"
    );
    let _lock = v.exclusive()?;
    let db = v.transaction()?;
    let Asset { mut info, digest } = Asset::read(&db, rev, file)?;
    info["custom"] = custom;
    info["overrides"] = overrides;
    refresh(rev, file, &mut info);
    db.execute(
        "UPDATE assets SET info=? WHERE rev=? AND fid=?",
        params![info.to_string(), rev, file],
    )?;
    db.execute(
        "DELETE FROM spans WHERE rev=? AND fid=? AND kind!='shot'",
        [rev, file],
    )?;
    if let Some(items) = data.get("segments") {
        let mut stmt = db.prepare("INSERT INTO spans VALUES(?,?,?,?,?,?)")?;
        for span in items.as_array().context("Expected a segment list")? {
            let start = millis(&span["start"])?;
            let end = millis(&span["end"])?;
            let kind = span
                .get("kind")
                .map_or(Some("speech"), Value::as_str)
                .context("Invalid kind")?;
            ensure!(
                matches!(kind, "speech" | "tag" | "caption") && start >= 0 && start <= end,
                "Invalid span"
            );
            stmt.execute(params![rev, file, start, end, kind, text(span, "text")?])?;
        }
    }
    tags::prune(&db, rev, file, &digest)?;
    db.commit()?;
    Ok(json!({"updated":file}))
}
