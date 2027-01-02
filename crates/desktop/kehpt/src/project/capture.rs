//! On-demand capture order. Never derive a shooting date from the time of a copy.
use super::*;
use chrono::{DateTime, NaiveDateTime};
use std::collections::HashMap;

pub(super) fn normalized(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let time = DateTime::parse_from_rfc3339(raw)
        .map(|d| d.naive_utc())
        .or_else(|_| {
            DateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%.f%:z").map(|d| d.naive_utc())
        })
        .or_else(|_| {
            // Unzoned camera clocks must give the same order on every workstation.
            let clock = raw.strip_suffix(" UTC").unwrap_or(raw);
            [
                "%Y-%m-%d %H:%M:%S%.f",
                "%Y-%m-%dT%H:%M:%S%.f",
                "%Y:%m:%d %H:%M:%S%.f",
            ]
            .iter()
            .find_map(|fmt| NaiveDateTime::parse_from_str(clock, fmt).ok())
            .ok_or(())
        })
        .ok()?;
    Some(time.format("%Y-%m-%d %H:%M:%S%.f").to_string())
}

type Stamp = (u64, i64);
type Request = (String, Option<Stamp>, Option<String>);

#[derive(Default)]
struct Header {
    model: Option<String>,
    time: Option<String>,
}

fn camera(
    dir: &Path,
    sources: Option<&references::Map>,
    name: &str,
    expected: Stamp,
) -> Option<Header> {
    let path = match sources {
        Some(map) => map.by_name(name).ok()?,
        None => within(dir, &dir.join(name)).ok()?,
    };
    if !photo::photo(&path) || !path.is_file() || stamp(&path).ok()? != expected {
        return None;
    }
    let exif = photo::exif(&path);
    if stamp(&path).ok()? != expected {
        return None;
    }
    let model = exif["camera"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .map(str::to_owned);
    Some(Header {
        model,
        time: camera_time(&exif),
    })
}

fn camera_time(exif: &Value) -> Option<String> {
    let mut date = exif["date"].as_str()?.to_owned();
    if let Some(part) = exif["subsecond"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    {
        date.push('.');
        date.push_str(part);
    }
    if let Some(offset) = exif["offset"].as_str() {
        if let Some(time) = normalized(&format!("{date}{offset}")) {
            return Some(time);
        }
    }
    normalized(&date)
}

pub(super) fn run(dir: &Path, cameras: bool) -> Result<Value> {
    let requests: Vec<Request> = serde_json::from_reader(std::io::stdin().take(128 << 20))?;
    let stop = transfer::stop_token();
    let stage = if cameras {
        "Reading camera models"
    } else {
        "Reading capture times"
    };
    let mut scan = Scan::new(stage, requests.len());
    let sources = references::Map::load(dir)?;
    let mut originals = HashMap::new();
    let mut times = Vec::with_capacity(requests.len());
    let mut models = Vec::new();
    let check = || {
        if stop() {
            return Err(transfer::stopped("Scan stopped. Photo order is unchanged."));
        }
        Ok(())
    };
    for (path, stamp, stored) in requests {
        scan.update(times.len(), 0);
        check()?;
        let mut time = stored.as_deref().and_then(normalized);
        if cameras || time.is_none() {
            let header = originals
                .entry((path, stamp))
                .or_insert_with_key(|(name, stamp)| {
                    stamp
                        .and_then(|stamp| camera(dir, sources.as_ref(), name, stamp))
                        .unwrap_or_default()
                });
            if cameras {
                models.push(header.model.clone());
            }
            if time.is_none() {
                time.clone_from(&header.time);
            }
        }
        times.push(time);
    }
    check()?;
    scan.update(scan.total, 0);
    let mut result = json!({"times":times,"originals":originals.len()});
    if cameras {
        result["cameras"] = json!(models);
    } else {
        // Damage to optional viewing preferences must never block sorting.
        result["alignment"] = alignment::status(dir).unwrap_or(Value::Null);
    }
    Ok(result)
}
