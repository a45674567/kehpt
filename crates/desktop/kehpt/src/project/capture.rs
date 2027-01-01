//! On-demand capture order. Never derive a shooting date from the time of a copy.
use super::*;
use chrono::{DateTime, NaiveDateTime};
use std::collections::HashMap;

fn normalized(raw: &str) -> Option<String> {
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
type Request = (String, Stamp, Option<String>);

fn camera(dir: &Path, name: &str, expected: Stamp) -> Option<String> {
    let path = within(dir, &dir.join(name)).ok()?;
    if !photo::photo(&path) || !path.is_file() || stamp(&path).ok()? != expected {
        return None;
    }
    let exif = photo::exif(&path);
    let mut date = exif["date"].as_str()?.to_owned();
    if stamp(&path).ok()? != expected {
        return None;
    }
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

pub(super) fn run(dir: &Path) -> Result<Value> {
    let requests: Vec<Request> = serde_json::from_reader(std::io::stdin().take(128 << 20))?;
    let stop = transfer::stop_token();
    let mut scan = Scan::new("Reading capture times", requests.len());
    let mut originals = HashMap::new();
    let mut times = Vec::with_capacity(requests.len());
    for (path, stamp, stored) in requests {
        scan.update(times.len(), 0);
        if stop() {
            return Err(transfer::stopped(
                "Capture time scan stopped. Photo order is unchanged.",
            ));
        }
        let time = stored.as_deref().and_then(normalized).or_else(|| {
            originals
                .entry((path, stamp))
                .or_insert_with_key(|(name, stamp)| camera(dir, name, *stamp))
                .clone()
        });
        times.push(time);
    }
    scan.update(scan.total, 0);
    Ok(json!({"times":times, "originals": originals.len()}))
}
