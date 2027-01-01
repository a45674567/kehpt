//! Retain dormant sharpening settings in editable versions. Omit them
//! from rendering identities when amount is zero, including legacy proofs.
use anyhow::{ensure, Context, Result};
use kehpt_render::sharpen::KEYS;
use serde_json::{json, Map, Value};

const DEFAULTS: [f64; 4] = [0., 1., 25., 0.];

fn encode(key: &str, n: f64) -> Value {
    if key == "sharpen_radius" {
        json!(n)
    } else {
        json!(n as i32)
    }
}

pub(super) fn defaults(settings: &mut Value) {
    for (key, n) in KEYS.into_iter().zip(DEFAULTS) {
        settings[key] = encode(key, n);
    }
}

pub(super) fn validate(settings: &mut Value, optional: &mut Map<String, Value>) -> Result<()> {
    let fields = settings.as_object_mut().context("Invalid adjustments")?;
    for (key, default) in KEYS.into_iter().zip(DEFAULTS) {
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
    let inactive = proof && fields.get("sharpen").and_then(Value::as_f64).unwrap_or(0.) == 0.;
    for (key, n) in KEYS.into_iter().zip(DEFAULTS) {
        if inactive || fields.get(key).and_then(Value::as_f64) == Some(n) {
            fields.remove(key);
        }
    }
}

#[test]
fn no_sharpening_keeps_legacy_proofs_and_validates_the_next_edit() -> Result<()> {
    use super::{defaults, recipe, stored, validate};
    let mut old = defaults();
    for key in KEYS {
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
