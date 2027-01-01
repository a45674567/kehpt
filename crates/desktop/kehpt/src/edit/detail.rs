//! Retain dormant sharpening and noise reduction settings in editable versions. Omit them
//! from rendering identities when amount is zero, including legacy proofs.
use anyhow::{ensure, Context, Result};
use kehpt_render::{noise, sharpen};
use serde_json::{json, Map, Value};

fn fields_and_defaults() -> impl Iterator<Item = (&'static str, f64)> {
    sharpen::KEYS
        .into_iter()
        .zip([0., 1., 25., 0.])
        .chain(noise::CONTROLS.map(|(key, _, default)| (key, f64::from(default))))
}

fn encode(key: &str, n: f64) -> Value {
    if key == "sharpen_radius" {
        json!(n)
    } else {
        json!(n as i32)
    }
}

pub(super) fn defaults(settings: &mut Value) {
    for (key, n) in fields_and_defaults() {
        settings[key] = encode(key, n);
    }
}

pub(super) fn validate(settings: &mut Value, optional: &mut Map<String, Value>) -> Result<()> {
    let fields = settings.as_object_mut().context("Invalid adjustments")?;
    for (key, default) in fields_and_defaults() {
        let n = match fields.remove(key) {
            Some(v) => v.as_f64().with_context(|| format!("Invalid {key}"))?,
            None => default,
        };
        let valid = match key {
            "sharpen_radius" => (0.5..=3.).contains(&n) && (n * 10.).fract() == 0.,
            "sharpen" => (0.0..=150.).contains(&n) && n.fract() == 0.,
            _ => (0.0..=100.).contains(&n) && n.fract() == 0.,
        };
        ensure!(valid, "Invalid {key}");
        optional.insert(key.into(), encode(key, n));
    }
    Ok(())
}

pub(super) fn omit(fields: &mut Map<String, Value>, proof: bool) {
    let off = |key: &str| fields.get(key).and_then(Value::as_f64).unwrap_or(0.) == 0.;
    let sharpen_off = off("sharpen");
    let luma_off = off("noise_luma");
    let color_off =
        off("noise_color") || fields.get("look").and_then(Value::as_str) == Some("mono");
    for (key, n) in fields_and_defaults() {
        let inactive = if key.starts_with("noise_luma") {
            luma_off
        } else if key.starts_with("noise_color") {
            color_off
        } else {
            sharpen_off
        };
        if (proof && inactive) || fields.get(key).and_then(Value::as_f64) == Some(n) {
            fields.remove(key);
        }
    }
}

pub(super) fn reduce_noise(rgb: &mut [u8], width: usize, v: &Value) {
    let mono = v["look"] == "mono";
    let values = noise::CONTROLS.map(|(key, _, _)| {
        if mono && key == "noise_color" {
            0
        } else {
            super::number(&v[key]) as u8
        }
    });
    if values[0] == 0 && values[3] == 0 {
        return;
    }
    let workers = rayon::current_num_threads().min(16);
    if workers < 2 || rgb.len() < 3 * 256 * 1024 || width == 0 {
        noise::apply(rgb, width, values);
        return;
    }
    let rows = (rgb.len() / (width * 3)).div_ceil(workers).max(16);
    filter_strips(rgb, width, values, rows);
}

// Capture just the neighbouring rows before workers start overwriting
// the source. Keep the work inside the existing render pool.
fn filter_strips(rgb: &mut [u8], width: usize, values: [u8; 6], rows: usize) {
    use rayon::prelude::*;
    let stride = width * 3;
    let size = stride * rows;
    let edges: Vec<_> = (0..rgb.len())
        .step_by(size)
        .map(|start| {
            let end = (start + size).min(rgb.len());
            (
                rgb[start.saturating_sub(2 * stride)..start].to_vec(),
                rgb[end..(end + 2 * stride).min(rgb.len())].to_vec(),
            )
        })
        .collect();
    rgb.par_chunks_mut(size)
        .zip(edges)
        .for_each(|(strip, (above, below))| {
            noise::apply_strip(strip, width, values, &above, &below);
        });
}

#[test]
fn strips_match_a_whole_frame_even_with_one_last_row() {
    let width = 39;
    let src: Vec<_> = (0..width * 3 * 97)
        .map(|i| ((i * 29 + i / 7) % 43 + 97) as u8)
        .collect();
    for values in [
        [71, 45, 60, 93, 32, 80],
        [60, 25, 0, 0, 50, 0],
        [0, 0, 0, 68, 30, 0],
    ] {
        let mut expected = src.clone();
        noise::apply(&mut expected, width, values);
        assert_ne!(expected, src);
        for rows in [2, 16, 31, 48, 96, 97] {
            let mut split = src.clone();
            filter_strips(&mut split, width, values, rows);
            assert!(split == expected, "mismatch with {rows} rows per strip");
        }
    }
}

#[test]
fn no_sharpening_keeps_legacy_proofs_and_validates_the_next_edit() -> Result<()> {
    use super::{defaults, recipe, stored, validate};
    let mut old = defaults();
    for key in sharpen::KEYS {
        old.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(validate(&old)?, defaults());
    assert_eq!(stored(defaults()), stored(old.clone()));
    let proof =
        |settings: &Value| recipe::fingerprint(settings, Value::Null, Value::Null, &None, None);
    let mut next = old.clone();
    next["sharpen_radius"] = json!(1.7);
    next["sharpen_detail"] = json!(60);
    next["sharpen_masking"] = json!(50);
    assert_eq!(proof(&old)?, proof(&next)?);
    assert_eq!(stored(next.clone())["sharpen_detail"], 60);
    next["sharpen"] = json!(80);
    assert_ne!(proof(&old)?, proof(&next)?);
    for (key, value) in [
        ("sharpen", 151.),
        ("sharpen", -1.),
        ("sharpen_radius", 0.4),
        ("sharpen_radius", 1.45),
        ("sharpen_radius", 3.1),
        ("sharpen_detail", 0.1),
        ("sharpen_masking", 101.),
    ] {
        let mut bad = next.clone();
        bad[key] = json!(value);
        assert!(validate(&bad).is_err());
    }
    Ok(())
}

#[test]
fn proof_only_tracks_visible_noise_changes_and_stores_inactive_controls() -> Result<()> {
    use super::{defaults, recipe, stored, validate};
    let proof = |v: &Value| recipe::fingerprint(v, Value::Null, Value::Null, &None, None);
    let mut legacy = defaults();
    for (key, _, _) in noise::CONTROLS {
        legacy.as_object_mut().unwrap().remove(key);
        for bad in [json!(101), json!(-1), json!(1.2), json!("20"), Value::Null] {
            let mut invalid = legacy.clone();
            invalid[key] = bad;
            assert!(validate(&invalid).is_err());
        }
    }
    assert_eq!(validate(&legacy)?, defaults());
    assert_eq!(stored(legacy.clone()), stored(defaults()));
    let mut v = legacy.clone();
    v["noise_color_detail"] = json!(65);
    v["noise_luma_contrast"] = json!(40);
    assert_eq!(proof(&v)?, proof(&legacy)?);
    assert_eq!(stored(v.clone())["noise_color_detail"], 65);
    v["noise_luma"] = json!(80);
    let light = proof(&v)?;
    assert_ne!(light, proof(&legacy)?);
    v["noise_color_smoothness"] = json!(21);
    assert_eq!(light, proof(&v)?);
    v["noise_color"] = json!(40);
    assert_ne!(light, proof(&v)?);
    v["look"] = json!("mono");
    let mono = proof(&v)?;
    assert_eq!(stored(v.clone())["noise_color"], 40);
    v["noise_color"] = json!(0);
    assert_eq!(mono, proof(&v)?);
    Ok(())
}
