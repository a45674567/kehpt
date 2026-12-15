//! The Sigma SD9 stores capture data in the Foveon property list, outside
//! the TIFF/EXIF containers. Read the directory and a single plain PROP
//! section only. All offsets are relative to the file or UTF-16 string pool.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn string(pool: &[u16], at: u32) -> Option<String> {
    let tail = pool.get(at as usize..)?;
    let end = tail.iter().take(257).position(|u| *u == 0)?;
    let s = String::from_utf16(&tail[..end]).ok()?;
    let s = s.trim();
    (!s.is_empty() && !s.chars().any(char::is_control)).then(|| s.to_owned())
}

fn positive(s: &str) -> Option<f64> {
    let n = s.parse::<f64>().ok()?;
    (n.is_finite() && n > 0.).then_some(n)
}

fn properties(data: &[u8]) -> Option<Value> {
    let head = data.get(..24)?;
    // Version 2, uncompressed UTF-16LE.
    if &head[..4] != b"SECp" || word(&head[4..]) != 0x20000 || word(&head[12..]) != 0 {
        return None;
    }
    let count = word(&head[8..]) as usize;
    let units = word(&head[20..]) as usize;
    if !(1..=1024).contains(&count) || units > data.len() / 2 {
        return None;
    }
    let end = 24 + 8 * count;
    let pairs = data.get(24..end)?;
    let pool: Vec<_> = data
        .get(end..end + units * 2)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    let mut fields = HashMap::new();
    for pair in pairs.as_chunks::<8>().0 {
        let key = string(&pool, word(pair))?;
        if !matches!(
            key.as_str(),
            "CAMMODEL" | "LENSMODEL" | "ISO" | "AP_DESC" | "SH_DESC" | "FLENGTH" | "TIME"
        ) {
            continue;
        }
        if let Some(value) = string(&pool, word(&pair[4..])) {
            if fields.insert(key, value).is_some() {
                return None;
            }
        }
    }
    let get = |k: &str| fields.get(k).map(String::as_str);
    let mut out = json!({});
    if let Some(camera) = get("CAMMODEL") {
        out["camera"] = json!(camera);
    }
    if let Some(lens) = get("LENSMODEL").filter(|s| *s != "0") {
        out["lens"] = if lens.bytes().all(|b| b.is_ascii_digit()) {
            json!(format!("Lens ID {lens}"))
        } else {
            json!(lens)
        };
    }
    if let Some(iso) = get("ISO")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| *n > 0)
    {
        out["iso"] = json!(iso);
    }
    // Use the nominal camera readouts, without guessing units for the
    // separate internal APERTURE and EXPTIME values.
    for (key, field) in [("AP_DESC", "aperture"), ("FLENGTH", "focal_mm")] {
        if let Some(n) = get(key).and_then(positive).filter(|n| *n <= 10000.) {
            out[field] = json!(n)
        }
    }
    if let Some(s) = get("SH_DESC") {
        let seconds = match s.split_once('/') {
            Some((a, b)) => positive(a).zip(positive(b)).map(|(a, b)| a / b),
            None => positive(s),
        };
        if let Some(n) = seconds.filter(|s| (1e-9..=86400.).contains(s)) {
            out["shutter"] = json!(n)
        }
    }
    if let Some(seconds) = get("TIME")
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| *n > 0 && *n != u32::MAX)
    {
        out["capture_ts"] = json!(seconds);
        if let Some(utc) = chrono::DateTime::from_timestamp(i64::from(seconds), 0) {
            out["date"] = json!(utc.format("%Y-%m-%d %H:%M:%S UTC").to_string());
        }
    }
    Some(out)
}

pub(super) fn read(mut file: impl Read + Seek) -> Option<Value> {
    let mut signature = [0; 4];
    file.read_exact(&mut signature).ok()?;
    if &signature != b"FOVb" {
        return None;
    }
    let end = file.seek(SeekFrom::End(-4)).ok()?;
    file.read_exact(&mut signature).ok()?;
    let offset = u64::from(word(&signature));
    if offset < 8 || offset + 12 > end {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut record = [0; 12];
    file.read_exact(&mut record).ok()?;
    if &record[..4] != b"SECd" || word(&record[4..]) != 0x20000 {
        return None;
    }
    let count = word(&record[8..]);
    if count > 1024 || offset + 12 + u64::from(count) * 12 > end {
        return None;
    }
    let mut location = None;
    for _ in 0..count {
        file.read_exact(&mut record).ok()?;
        if &record[8..] != b"PROP" {
            continue;
        }
        let start = u64::from(word(&record));
        let size = word(&record[4..]);
        if location.is_some()
            || start < 8
            || !(24..=1024 * 1024).contains(&size)
            || start + u64::from(size) > offset
        {
            return None;
        }
        location = Some((start, size));
    }
    let (start, size) = location?;
    let mut data = vec![0; size as usize];
    file.seek(SeekFrom::Start(start)).ok()?;
    file.read_exact(&mut data).ok()?;
    properties(&data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn fixture(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut bytes = b"FOVb\x01\x00\x02\x00SECp\0\0\x02\0".to_vec();
        bytes.extend((pairs.len() as u32).to_le_bytes());
        bytes.extend([0; 12]);
        let mut pool = vec![];
        for (name, value) in pairs {
            for s in [name, value] {
                bytes.extend((pool.len() as u32).to_le_bytes());
                pool.extend(s.encode_utf16().chain([0]));
            }
        }
        bytes[28..32].copy_from_slice(&(pool.len() as u32).to_le_bytes());
        for u in pool {
            bytes.extend(u.to_le_bytes())
        }
        let directory = bytes.len() as u32;
        bytes.extend(b"SECd\0\0\x02\0\x01\0\0\0\x08\0\0\0");
        bytes.extend((directory - 8).to_le_bytes());
        bytes.extend(b"PROP");
        bytes.extend(directory.to_le_bytes());
        bytes
    }
    #[test]
    fn plain_properties_are_allowlisted_and_use_display_exposures() {
        let bytes = fixture(&[
            ("CAMMODEL", "SIGMA SD9"),
            ("CAMSERIAL", "private"),
            ("LENSMODEL", "16"),
            ("ISO", "100"),
            ("TIME", "1050151205"),
            ("SH_DESC", "1/30"),
            ("AP_DESC", "4.5"),
            ("FLENGTH", "53"),
        ]);
        assert_eq!(
            read(Cursor::new(bytes)).unwrap(),
            json!({"camera":"SIGMA SD9","lens":"Lens ID 16","iso":100,"capture_ts":1050151205,"date":"2003-04-12 12:40:05 UTC","shutter":1./30.,"aperture":4.5,"focal_mm":53.0})
        );
        let bad = fixture(&[
            ("ISO", "-2"),
            ("AP_DESC", "NaN"),
            ("SH_DESC", "1/0"),
            ("TIME", "0"),
            ("CAMMODEL", "Cámara"),
        ]);
        assert_eq!(read(Cursor::new(bad)).unwrap(), json!({"camera":"Cámara"}));
    }
    #[test]
    fn malformed_x3f_is_ignored() {
        let bytes = fixture(&[("CAMMODEL", "Test")]);
        for len in 0..bytes.len() {
            assert!(read(Cursor::new(&bytes[..len])).is_none())
        }
        let n = bytes.len();
        for at in [
            0,
            8,
            12,
            16,
            20,
            28,
            32,
            n - 28,
            n - 20,
            n - 16,
            n - 12,
            n - 4,
        ] {
            let mut modified = bytes.clone();
            modified[at..at + 4].fill(255);
            assert!(read(Cursor::new(modified)).is_none(), "offset {at}");
        }
    }
}
