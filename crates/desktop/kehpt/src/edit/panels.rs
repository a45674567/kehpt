//! Validate even dormant settings, then neutralise them only on a working
//! copy for display, export and proof comparison. Saved values remain intact.
use anyhow::{ensure, Result};
use kehpt_render::panels::{switch_for, ALL};
use serde_json::{Map, Value};

pub(super) fn validate(settings: &mut Value, optional: &mut Map<String, Value>) -> Result<()> {
    let fields = settings.as_object_mut().unwrap();
    for panel in ALL {
        let value = fields.remove(panel.key).unwrap_or(Value::Bool(true));
        ensure!(value.is_boolean(), "Invalid {}", panel.key);
        optional.insert(panel.key.into(), value);
    }
    Ok(())
}

pub(super) fn effective(v: &mut Value) {
    let Some(fields) = v.as_object_mut() else {
        return;
    };
    if ALL
        .iter()
        .any(|p| fields.get(p.key) == Some(&Value::Bool(false)))
    {
        let defaults = super::defaults();
        for (key, value) in defaults.as_object().unwrap() {
            if switch_for(key).is_some_and(|panel| fields.get(panel) == Some(&Value::Bool(false))) {
                fields.insert(key.to_owned(), value.clone());
            }
        }
        if fields.get("enable_curves") == Some(&Value::Bool(false)) {
            fields.remove("point_curves");
        }
    }
    for panel in ALL {
        fields.remove(panel.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{defaults, recipe, render, stored};
    use serde_json::json;

    #[test]
    fn switches_preserve_old_proof_ids_and_reactivate_the_saved_controls() -> Result<()> {
        let mut legacy = defaults();
        for (key, _, _) in kehpt_render::calibration::CONTROLS {
            legacy.as_object_mut().unwrap().remove(key);
        }
        for p in ALL {
            legacy.as_object_mut().unwrap().remove(p.key);
        }
        assert_eq!(super::super::validate(&legacy)?, defaults());
        assert_eq!(stored(legacy.clone()), stored(defaults()));
        let proof = |v: &Value| recipe::fingerprint(v, Value::Null, Value::Null, &None, None);
        assert_eq!(proof(&legacy)?, proof(&defaults())?);
        let pixels = |v: &Value| -> Result<_> {
            let mut photo = image::RgbImage::from_fn(64, 48, |x, y| {
                let c = (x * 31 + y * 17) as u8 % 115;
                image::Rgb([c + 95, c + 17, c])
            });
            render(&mut photo, v, None)?;
            Ok(photo)
        };
        for (key, value) in [
            ("point_curves", json!({"rgb":[[0,0],[128,175],[255,255]]})),
            ("darks", json!(75)),
            ("saturation_red", json!(-82)),
            ("bw_red", json!(90)),
            ("dehaze", json!(-46)),
            ("calibration_red_hue", json!(-46)),
            ("grade_global_lum", json!(35)),
            ("noise_luma", json!(100)),
            ("sharpen", json!(110)),
            ("vignette", json!(-65)),
            ("grain", json!(75)),
        ] {
            let panel = switch_for(key).unwrap();
            let mut base = legacy.clone();
            base["saturation"] = json!(0.87);
            if key == "bw_red" {
                base["look"] = json!("mono");
            }
            let mut v = base.clone();
            v[key] = value.clone();
            v[panel] = json!(false);
            assert_eq!(proof(&v)?, proof(&base)?, "{key}");
            assert!(pixels(&v)? == pixels(&base)?, "{key}");
            let saved = stored(v.clone());
            assert_eq!(saved[key], value);
            assert_eq!(saved[panel], false);
            v[panel] = json!(true);
            assert_ne!(proof(&v)?, proof(&base)?, "{key}");
            assert!(pixels(&v)? != pixels(&base)?, "{key}");
            assert!(stored(v.clone()).get(panel).is_none());
            for bad in [json!(1), json!("false"), Value::Null] {
                v[panel] = bad;
                assert!(super::super::validate(&v).is_err());
            }
        }
        Ok(())
    }
}
