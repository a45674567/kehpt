//! Deliberate shutter brackets. Require original capture metadata rather than
//! file dates. A pHash match alone cannot distinguish a bracket from a burst.
use crate::storage::{meta, text};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::BTreeMap;

pub const KEY: &str = "exposure_brackets:v1";
/// Group -> frame -> relative exposure in stops (midpoint = 0).
pub type Sets = BTreeMap<i64, BTreeMap<i64, f64>>;

pub fn read(conn: &Connection) -> Result<Sets> {
    let v = meta(conn, KEY)?;
    Ok(if v.is_null() {
        Sets::new()
    } else {
        serde_json::from_value(v)?
    })
}

#[derive(Clone, Debug)]
pub struct Capture {
    camera: String,
    lens: String,
    focal: Option<f64>,
    aperture: f64,
    iso: u64,
    shutter: f64,
    auto: bool,
}

impl Capture {
    pub fn from_exif(ex: &Value) -> Option<Self> {
        ex["capture_ts"].as_f64()?;
        let camera = text(&ex["camera"]);
        let aperture = ex["aperture"].as_f64()?;
        let iso = ex["iso"].as_u64()?;
        let shutter = ex["shutter"].as_f64()?;
        if camera.is_empty() || aperture <= 0. || iso == 0 || shutter <= 0. {
            return None;
        }
        Some(Self {
            camera: camera.into(),
            lens: text(&ex["lens"]).into(),
            focal: ex["focal_mm"].as_f64(),
            aperture,
            iso,
            shutter,
            auto: ex["exposure_mode"] == 2,
        })
    }

    fn compatible(&self, other: &Self) -> bool {
        self.camera == other.camera
            && self.lens == other.lens
            && self.focal == other.focal
            && self.aperture == other.aperture
            && self.iso == other.iso
    }
}

/// Input is in capture order. Sorting the exposures within a candidate
/// handles both dark-first and centre-first camera sequences.
pub fn detect<'a>(
    frames: impl Iterator<Item = (i64, Option<f64>, u64, Option<&'a Capture>)>,
    window: f64,
) -> Option<BTreeMap<i64, f64>> {
    let mut first = None;
    let mut samples = vec![];
    let mut auto_prefix = 0;
    for (id, time, hash, capture) in frames.take(9) {
        let (Some(t), Some(ex)) = (time, capture) else {
            break;
        };
        let (anchor, start, reference) = *first.get_or_insert((ex, t, hash));
        if t - start > window.min(4.)
            || !anchor.compatible(ex)
            || (reference ^ hash).count_ones() > 12
        {
            break;
        }
        samples.push((id, ex.shutter.log2()));
        if ex.auto && auto_prefix + 1 == samples.len() {
            auto_prefix += 1
        }
    }
    for n in [9, 7, 5, 3] {
        let Some(series) = samples.get(..n) else {
            continue;
        };
        let mut sorted = series.to_vec();
        sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
        let step = (sorted[n - 1].1 - sorted[0].1) / (n - 1) as f64;
        // Nominal shutter speeds such as 1/60 and 1/125 are rounded.
        if step < (if auto_prefix >= n { 0.28 } else { 0.58 })
            || step > 3.1
            || sorted
                .windows(2)
                .any(|w| (w[1].1 - w[0].1 - step).abs() > 0.14)
        {
            continue;
        }
        let centre = sorted[n / 2].1;
        return Some(
            sorted
                .into_iter()
                .map(|(id, ev)| (id, ((ev - centre) * 100.).round() / 100.))
                .collect(),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detect_ladders_but_reject_uncertain_or_unrelated_neighbours() {
        let mut ex = json!({"camera":"A","iso":100,"shutter":0.01,"capture_ts":900,"aperture":4.});
        let capture = Capture::from_exif(&ex).unwrap();
        let series = |speeds: &[f64], auto: bool| {
            speeds
                .iter()
                .map(|speed| Capture {
                    shutter: 1. / speed,
                    auto,
                    ..capture.clone()
                })
                .collect::<Vec<_>>()
        };
        let find = |set: &[Capture], hash: u64, time: f64| {
            detect(
                set.iter().enumerate().map(|(i, ex)| {
                    (
                        i as i64,
                        Some(if i == 0 { 0. } else { time }),
                        if i == 0 { 0 } else { hash },
                        Some(ex),
                    )
                }),
                3.,
            )
        };
        for n in [3, 5, 7, 9] {
            let set = series(
                &[125., 250., 60., 500., 30., 1000., 15., 2000., 8.][..n],
                false,
            );
            assert_eq!(find(&set, 0, 2.).unwrap().len(), n);
        }
        let mut set = series(&[125., 250., 60.], false);
        assert_eq!(find(&set, 2, 1.).unwrap()[&1], -1.);
        assert!(find(&set, 0, 4.).is_none());
        assert!(find(&set, u64::MAX, 1.).is_none());
        set[1].camera = "B".into();
        assert!(find(&set, 0, 1.).is_none());
        for speeds in [[125., 125., 60.], [125., 250., 30.], [125., 160., 100.]] {
            assert!(find(&series(&speeds, false), 0, 0.).is_none());
        }
        assert!(find(&series(&[125., 160., 100.], true), 0, 0.).is_some());
        ex["capture_ts"] = Value::Null;
        assert!(Capture::from_exif(&ex).is_none());
    }
}
