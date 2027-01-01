//! Private fingerprints of effective edits. Never include paths, revisions,
//! output size or the return file in a proof's rendering identity.
use super::*;
use sha2::{Digest, Sha256};

pub(super) fn hash(data: &Value) -> String {
    format!("{:x}", Sha256::digest(data.to_string().as_bytes()))
}

pub(super) fn fingerprint(
    settings: &Value,
    local: Value,
    curves: Value,
    lut: &Option<String>,
    icc: Option<&str>,
) -> Result<Value> {
    let mut adjustments = validate(settings)?;
    super::omit_inactive(&mut adjustments);
    if let Some(points) = adjustments.as_object_mut().unwrap().remove("point_curves") {
        let tables = crate::curves::tables(&points)?;
        if tables
            .iter()
            .any(|t| t.iter().enumerate().any(|(i, &n)| i != n as usize))
        {
            adjustments["curve_tables"] = json!(tables.as_flattened());
        }
    }
    for v in adjustments.as_object_mut().unwrap().values_mut() {
        if let Some(n) = v.as_f64() {
            *v = json!(if n == 0. { 0. } else { n });
        }
    }
    let parts = json!({
        "adjustments":hash(&adjustments), "local":hash(&local),
        "style":(!curves.is_null()).then(||hash(&curves)), "lut":lut, "camera":icc
    });
    Ok(json!({"v":1,"render":1,"all":hash(&parts),"parts":parts}))
}

#[derive(Default)]
pub(super) struct Review {
    pub current: std::collections::BTreeMap<i64, Value>,
    pub legacy: usize,
    changed: usize,
    reasons: std::collections::BTreeSet<String>,
}
impl Review {
    pub fn add(&mut self, id: i64, issued: &Value, recipe: Value) {
        let old = &issued["recipe"];
        if old.is_null() {
            self.legacy += 1;
        } else if old != &recipe {
            self.changed += 1;
            if old["render"] != recipe["render"] || old["v"] != recipe["v"] {
                self.reasons.insert("renderer version".into());
            } else {
                for (key, value) in recipe["parts"].as_object().unwrap() {
                    if old["parts"][key] != *value {
                        self.reasons.insert(key.clone());
                    }
                }
            }
        }
        self.current.insert(
            id,
            json!({
                "gallery":issued["gallery"], "source":issued["digest"],
                "before":old, "after":recipe
            }),
        );
    }
    pub fn confirm(&self, accept: Option<&str>) -> Result<()> {
        if self.changed + self.legacy > 0 {
            let token = hash(&json!(self.current));
            let reasons = self.reasons.iter().cloned().collect::<Vec<_>>().join(", ");
            let warning = if self.legacy > 0 {
                format!(
                    "Kehpt cannot verify edits for {} favourites from an older proof",
                    self.legacy
                )
            } else {
                format!(
                    "{} of {} favourites differ from the proof ({reasons})",
                    self.changed,
                    self.current.len()
                )
            };
            ensure!(
                accept==Some(&token),
                "{warning}. No files written. Review the changes before delivering the current edits with --accept-changes {token}"
            );
        } else {
            ensure!(
                accept.is_none(),
                "The reviewed selection changed. Check the favourites again."
            );
        }
        Ok(())
    }
}

#[test]
fn effective_recipe_ignores_number_spelling_and_identity_curves() -> Result<()> {
    let mut a = defaults();
    let original = fingerprint(&a, Value::Null, Value::Null, &None, None)?;
    a["exposure"] = json!(0);
    a["point_curves"] = json!({"rgb":[[0,0],[255,255]]});
    assert_eq!(
        original,
        fingerprint(&a, Value::Null, Value::Null, &None, None)?
    );
    assert_ne!(
        original,
        fingerprint(&a, json!([1]), Value::Null, &None, None)?
    );
    Ok(())
}

#[test]
fn presence_only_enters_proof_hash_when_active() -> Result<()> {
    let mut legacy = defaults();
    for key in ["texture", "clarity", "dehaze"] {
        legacy.as_object_mut().unwrap().remove(key);
    }
    let mut current = validate(&legacy)?;
    assert_eq!(current, defaults());
    assert_eq!(stored(current.clone()), stored(legacy.clone()));
    super::omit_inactive(&mut current);
    assert!(
        current.get("texture").is_none()
            && current.get("clarity").is_none()
            && current.get("dehaze").is_none()
    );
    let recipe = |v: &Value| fingerprint(v, Value::Null, Value::Null, &None, None);
    for key in ["texture", "clarity", "dehaze"] {
        let mut changed = legacy.clone();
        changed[key] = json!(-12);
        assert_ne!(recipe(&legacy)?, recipe(&changed)?);
        changed[key] = json!(0.0);
        assert_eq!(recipe(&legacy)?, recipe(&changed)?);
    }
    Ok(())
}

#[test]
fn calibration_ignores_only_hues_of_fully_desaturated_primaries() -> Result<()> {
    let recipe = |v: &Value| fingerprint(v, Value::Null, Value::Null, &None, None);
    let mut neutral = defaults();
    super::omit_inactive(&mut neutral);
    for (key, _, _) in kehpt_render::calibration::CONTROLS {
        assert!(neutral.get(key).is_none());
    }
    for pair in kehpt_render::calibration::CONTROLS[1..].as_chunks::<2>().0 {
        let (hue, sat) = (pair[0].0, pair[1].0);
        let mut base = defaults();
        base[sat] = json!(-100);
        let mut altered = base.clone();
        altered[hue] = json!(45);
        assert_eq!(recipe(&base)?, recipe(&altered)?);
        assert_eq!(stored(altered.clone())[hue], 45);
        base[sat] = json!(-99);
        altered[sat] = json!(-99);
        assert_ne!(recipe(&base)?, recipe(&altered)?);
    }
    Ok(())
}

#[test]
fn grading_ignores_dormant_hues_and_keeps_them_for_reopening() -> Result<()> {
    use kehpt_render::grading::{controls, WHEELS};
    let mut old = defaults();
    for control in controls() {
        old.as_object_mut().unwrap().remove(control.key);
    }
    assert_eq!(validate(&old)?, defaults());
    assert_eq!(stored(old.clone()), stored(defaults()));
    let mut neutral = defaults();
    super::omit_inactive(&mut neutral);
    assert!(controls().all(|c| neutral.get(c.key).is_none()));
    let digest = |v: &Value| fingerprint(v, Value::Null, Value::Null, &None, None);
    let mut v = old.clone();
    v["grade_blending"] = json!(80);
    v["grade_balance"] = json!(-20);
    for [hue, sat, lum] in WHEELS {
        v[hue] = json!(263);
        assert_eq!(stored(v.clone())[hue], 263);
        assert_eq!(digest(&v)?, digest(&old)?);
        v[sat] = json!(20);
        assert_ne!(digest(&v)?, digest(&old)?);
        v[hue] = json!(360);
        let red = digest(&v)?;
        v[hue] = json!(0);
        assert_eq!(red, digest(&v)?);
        v[sat] = json!(0);
        v[lum] = json!(-5);
        assert_ne!(digest(&v)?, digest(&old)?);
        v[lum] = json!(0);
    }
    v["grade_global_sat"] = json!(14);
    let mut global = old;
    global["grade_global_sat"] = json!(14);
    assert_eq!(digest(&v)?, digest(&global)?);
    Ok(())
}
