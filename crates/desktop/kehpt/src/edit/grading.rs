//! Versioned, sparse storage for the four display colour wheels.
use anyhow::{ensure, Result};
use kehpt_render::grading::{controls, Grade, BALANCE, BLENDING, WHEELS};
use serde_json::{json, Map, Value};

#[derive(clap::Args, serde::Serialize)]
pub struct Grading {
    #[arg(long, default_value_t = 0)]
    grade_shadow_hue: i32,
    #[arg(long, default_value_t = 0)]
    grade_shadow_sat: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    grade_shadow_lum: i32,
    #[arg(long, default_value_t = 0)]
    grade_midtone_hue: i32,
    #[arg(long, default_value_t = 0)]
    grade_midtone_sat: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    grade_midtone_lum: i32,
    #[arg(long, default_value_t = 0)]
    grade_highlight_hue: i32,
    #[arg(long, default_value_t = 0)]
    grade_highlight_sat: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    grade_highlight_lum: i32,
    #[arg(long, default_value_t = 0)]
    grade_global_hue: i32,
    #[arg(long, default_value_t = 0)]
    grade_global_sat: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    grade_global_lum: i32,
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    grade_balance: i32,
    #[arg(long, default_value_t = 50)]
    grade_blending: i32,
}

pub(super) fn validate(settings: &mut Value, optional: &mut Map<String, Value>) -> Result<()> {
    for c in controls() {
        let key = c.key;
        let value = settings
            .as_object_mut()
            .unwrap()
            .remove(key)
            .unwrap_or_else(|| json!(c.default));
        ensure!(
            value.as_f64().is_some_and(
                |n| n.fract() == 0. && (f64::from(c.min)..=f64::from(c.max)).contains(&n)
            ),
            "Invalid {key}"
        );
        optional.insert(key.into(), value);
    }
    Ok(())
}

pub(super) fn grade(v: &Value) -> Option<Grade> {
    let read = |key: &str| v[key].as_f64().unwrap() as f32;
    Grade::new(
        WHEELS.map(|keys| keys.map(read)),
        read(BALANCE),
        read(BLENDING),
    )
}

pub(super) fn omit_defaults(values: &mut Map<String, Value>) {
    for c in controls() {
        if values.get(c.key).and_then(Value::as_f64) == Some(f64::from(c.default)) {
            values.remove(c.key);
        }
    }
}

// Compare what the client saw. Retain inactive controls in editable
// settings, including a hue chosen before increasing saturation.
pub(super) fn proof(values: &mut Map<String, Value>) {
    omit_defaults(values);
    let mut regional = false;
    for (index, [hue, sat, lum]) in WHEELS.into_iter().enumerate() {
        if !values.contains_key(sat) || values.get(hue).and_then(Value::as_f64) == Some(360.) {
            values.remove(hue);
        }
        regional |= index < 3 && (values.contains_key(sat) || values.contains_key(lum));
    }
    if !regional {
        values.remove(BALANCE);
        values.remove(BLENDING);
    }
}
