//! Local EXIF points. The coarse world view uses 12 × 6 cells and each
//! subsequent level divides a square into 8 × 8, preserving its aspect ratio.
use anyhow::{ensure, Result};
use exif::{Exif, In, Tag, Value as Field};
use serde_json::{json, Value};

pub fn coordinates(meta: &Exif) -> Option<(f64, f64)> {
    let field = |tag| meta.get_field(tag, In::PRIMARY).map(|f| &f.value);
    let axis = |tag, reference, pos: &[u8], neg: &[u8], max: f64| {
        let Field::Rational(v) = field(tag)? else {
            return None;
        };
        let Field::Ascii(r) = field(reference)? else {
            return None;
        };
        let [deg, min, sec] = v.as_slice() else {
            return None;
        };
        let [dir] = r.as_slice() else { return None };
        let [d, m, s] = [deg, min, sec].map(|r| r.to_f64());
        let n = d + m / 60. + s / 3600.;
        if !(0.0..60.).contains(&m) || !(0.0..60.).contains(&s) || !(0.0..=max).contains(&n) {
            return None;
        }
        if dir == pos {
            Some(n)
        } else if dir == neg {
            Some(-n)
        } else {
            None
        }
    };
    Some((
        axis(Tag::GPSLatitude, Tag::GPSLatitudeRef, b"N", b"S", 90.)?,
        axis(Tag::GPSLongitude, Tag::GPSLongitudeRef, b"E", b"W", 180.)?,
    ))
}

const LEVELS: usize = 6;
#[derive(Clone, Copy)]
struct Cell {
    west: f64,
    north: f64,
    size: f64,
}
const EARTH: Cell = Cell {
    west: -180.,
    north: 90.,
    size: 360.,
};

impl Cell {
    fn child(self, level: usize, index: u8) -> Self {
        let columns = if level == 0 { 12 } else { 8 };
        let size = self.size / f64::from(columns);
        Self {
            west: self.west + f64::from(index % columns) * size,
            north: self.north - f64::from(index / columns) * size,
            size,
        }
    }
}

pub fn key(lat: f64, lon: f64) -> String {
    let mut cell = EARTH;
    let mut out = String::new();
    for level in 0..LEVELS {
        let (cols, rows) = if level == 0 { (12, 6) } else { (8, 8) };
        let size = cell.size / f64::from(cols);
        let col = (((lon - cell.west) / size) as u8).min(cols - 1);
        let row = (((cell.north - lat) / size) as u8).min(rows - 1);
        let index = row * cols + col;
        out.push_str(&format!("{index:02}"));
        cell = cell.child(level, index);
    }
    out
}

pub fn prefix(place: &str) -> Result<&str> {
    if place == "world" {
        return Ok("");
    }
    ensure!(
        !place.is_empty()
            && place.len() <= LEVELS * 2
            && place.len().is_multiple_of(2)
            && place.bytes().all(|b| b.is_ascii_digit()),
        "Invalid map area"
    );
    for level in 0..place.len() / 2 {
        ensure!(
            place[level * 2..level * 2 + 2].parse::<u8>()? < if level == 0 { 72 } else { 64 },
            "Invalid map area"
        );
    }
    Ok(place)
}

pub fn view(place: &str, mut points: Vec<Value>) -> Result<Value> {
    let path = prefix(place)?;
    let mut cell = EARTH;
    for level in 0..path.len() / 2 {
        cell = cell.child(level, path[level * 2..level * 2 + 2].parse()?);
    }
    let height = if path.is_empty() { 180. } else { cell.size };
    let mut total = 0;
    for point in &mut points {
        let lon = crate::storage::number(&point["lon"]);
        let lat = crate::storage::number(&point["lat"]);
        point["x"] = json!(((lon - cell.west) / cell.size * 100.).clamp(2., 98.));
        point["y"] = json!(((cell.north - lat) / height * 100.).clamp(4., 96.));
        point["label"] = json!(format!("{lat:.5}°, {lon:.5}°"));
        total += crate::storage::int(&point["count"]);
    }
    let parent = if path.len() <= 2 {
        "world"
    } else {
        &path[..path.len() - 2]
    };
    let box_spec = format!(
        "{} {} {} {}",
        (cell.west + 180.) * 100.,
        (90. - cell.north) * 100.,
        cell.size * 100.,
        height * 100.
    );
    Ok(
        json!({"land":include_str!("../../../kehpt/ui/brand/land.path"),"box":box_spec,"points":points,"total":total,"parent":parent,"world":path.is_empty(),"last":path.len()==LEVELS*2}),
    )
}

#[test]
fn poles_dateline_and_malformed_cells() {
    assert_eq!(key(90., -180.), "000000000000");
    assert_eq!(key(-90., 180.), "716363636363");
    assert_eq!(key(0., 0.), "420000000000");
    for place in ["", "02%", "72", "0164", "-1", "00000000000000", "é"] {
        assert!(prefix(place).is_err());
    }
    let local = view("42", vec![json!({"lon":15.,"lat":-15.,"count":3})]).unwrap();
    assert_eq!(local["points"][0]["x"], 50.);
    assert_eq!(local["points"][0]["y"], 50.);
    assert_eq!(local["total"], 3);
}

// QuickTime stores signed decimal degrees with no separator. Require signs,
// degree widths and limits so compact degrees/minutes are never misread.
pub fn quicktime(location: &str) -> Option<(f64, f64)> {
    let s = location.strip_suffix('/').unwrap_or(location);
    let signed = |value: &str, width: usize| -> Option<f64> {
        let rest = value.strip_prefix(['-', '+'])?;
        let deg = rest.split_once('.').map_or(rest, |(whole, _)| whole);
        if deg.len() != width || !rest.bytes().all(|c| c == b'.' || c.is_ascii_digit()) {
            return None;
        }
        value.parse().ok()
    };
    let split = s.get(1..)?.find(['+', '-'])? + 1;
    let (lat, remaining) = s.split_at(split);
    let end = remaining[1..]
        .find(['+', '-'])
        .map_or(remaining.len(), |i| i + 1);
    if end < remaining.len() {
        let alt = remaining[end..].parse::<f64>().ok()?;
        if !alt.is_finite() {
            return None;
        }
    }
    let lat = signed(lat, 2)?;
    let lon = signed(&remaining[..end], 3)?;
    (lat.abs() <= 90. && lon.abs() <= 180.).then_some((lat, lon))
}

#[test]
fn quicktime_locations() {
    assert_eq!(quicktime("-33.2500+151.5000+004.2/"), Some((-33.25, 151.5)));
    assert_eq!(quicktime("+51.3000-000.25/"), Some((51.3, -0.25)));
    for bad in [
        "",
        "+91.00-010.0/",
        "-00.0+181.0",
        "é",
        "+1200-01000/",
        "0,0",
        "NaN",
        "-30.00+040.00+NaN/",
    ] {
        assert!(quicktime(bad).is_none());
    }
}
