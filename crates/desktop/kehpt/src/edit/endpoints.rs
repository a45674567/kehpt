//! Compose the endpoint controls into the existing display-tone table.
//! Each half is independent and joins the identity at the midpoint.
use serde_json::Value;

pub(super) fn apply(table: &mut [u8; 256], blacks: f64, whites: f64) -> bool {
    if blacks == 0. && whites == 0. {
        return false;
    }
    for entry in table {
        let x = f64::from(*entry) / 255.;
        let amount = if x < 0.5 { blacks } else { whites };
        // Limit displacement at each endpoint to 15% of the full range.
        // Even at +/-100 the cubic's slope correction is at most 0.9,
        // so a stronger edit never reverses neighbouring tones.
        let y = x + 0.0015 * amount * (2. * x - 1.).abs().powi(3);
        *entry = (y.clamp(0., 1.) * 255.).round() as u8;
    }
    true
}

// Older galleries hash all original default fields, including the mixer.
// Exclude only the newer controls when they don't affect the image.
pub(crate) fn omit_neutral(settings: &mut Value) {
    if let Some(fields) = settings.as_object_mut() {
        let active = ["curve_shadows", "darks", "lights", "curve_highlights"]
            .map(|key| fields.get(key).and_then(Value::as_f64) != Some(0.));
        for (i, (key, default)) in super::SPLITS
            .into_iter()
            .zip(kehpt_render::lightcraft::DEFAULT_SPLITS)
            .enumerate()
        {
            if (!active[i] && !active[i + 1])
                || fields.get(key).and_then(Value::as_f64) == Some(f64::from(default))
            {
                fields.remove(key);
            }
        }
        for key in ["blacks", "whites", "curve_shadows", "curve_highlights"] {
            if fields.get(key).and_then(Value::as_f64) == Some(0.) {
                fields.remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn endpoints_are_monotone_and_leave_the_opposite_half_untouched() {
        let ramp = std::array::from_fn(|i| i as u8);
        for amount in -100..=100 {
            let mut low = ramp;
            let mut high = ramp;
            assert_eq!(apply(&mut low, f64::from(amount), 0.), amount != 0);
            assert_eq!(apply(&mut high, 0., f64::from(amount)), amount != 0);
            assert_eq!(low[128..], ramp[128..]);
            assert_eq!(high[..128], ramp[..128]);
            for table in [low, high] {
                assert!(table.is_sorted());
                assert_eq!(table[127..=128], [127, 128]);
                for (value, original) in table.iter().zip(ramp) {
                    assert!((i32::from(*value) - i32::from(original)) * amount >= 0);
                }
            }
        }
        let mut both = ramp;
        apply(&mut both, 100., -100.);
        assert_eq!((both[0], both[255]), (38, 217));
        apply(&mut both, -100., 100.);
        assert!(both[0] < 38 && both[255] > 217);
    }

    #[test]
    fn older_edits_and_proofs_keep_their_neutral_fields() {
        let mut old = super::super::defaults();
        for key in ["whites", "blacks", "curve_shadows", "curve_highlights"]
            .into_iter()
            .chain(crate::edit::SPLITS)
        {
            old.as_object_mut().unwrap().remove(key);
        }
        let mut values = super::super::validate(&old).unwrap();
        assert_eq!(values["whites"], 0);
        values["blacks"] = json!(-0.0);
        values["shadow_split"] = json!(35);
        let mut active = values.clone();
        active["darks"] = json!(30);
        omit_neutral(&mut active);
        assert_eq!(active["shadow_split"], 35);
        omit_neutral(&mut values);
        assert_eq!(values, old);
        for bad in [
            json!(-101),
            json!(100.5),
            json!(1.25),
            Value::Null,
            json!("12"),
        ] {
            values["whites"] = bad;
            assert!(super::super::validate(&values).is_err());
        }
    }
}
