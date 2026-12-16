use crate::{cull, storage::*};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub fn config() -> Result<Value> {
    let path = std::env::var_os("KEHPT_CONFIG")
        .map(PathBuf::from)
        .unwrap_or(home()?.join("config.json"));
    let mut v = if path.exists() {
        read_json(&path, 65536)?
    } else {
        json!({})
    };
    ensure!(v.is_object(), "Expected a JSON object in settings");
    for key in [
        "genre",
        "target",
        "count",
        "workers",
        "score_workers",
        "phash_threshold",
        "timestamp_window",
        "maybe_margin",
        "taste_weight",
    ] {
        if let Ok(raw) = std::env::var(format!("KEHPT_{}", key.to_uppercase())) {
            if !raw.is_empty() {
                v[key] = if key == "genre" {
                    json!(raw)
                } else {
                    serde_json::from_str(&raw)?
                }
            }
        }
    }
    Ok(json!({"path":path,"defaults":v}))
}
pub fn stats(p: &Path) -> Result<Value> {
    let db = db(&root(p)?, false, false)?;
    let mut v = json!({});
    for key in ["camera", "lens", "iso", "focal_mm", "aperture"] {
        v[key]=json!(rows(&db,&format!("SELECT i.{key} value,count(*) total,sum(s.selected) kept,avg(s.selected) keep_rate FROM images i JOIN selections s ON i.id=s.image_id GROUP BY i.{key} ORDER BY total DESC"),[])?);
    }
    Ok(v)
}
fn stem(p: &Path) -> String {
    p.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
pub fn evaluate(dir: &Path, truth: &Path, min: u8, strict: bool) -> Result<Value> {
    let db = db(&root(dir)?, false, false)?;
    let mut actual = BTreeSet::new();
    let mut duplicate_truth = BTreeSet::new();
    let mut reference = |path: &Path| {
        let name = stem(path);
        if !actual.insert(name.clone()) {
            duplicate_truth.insert(name);
        }
    };
    let mut predicted = BTreeSet::new();
    let mut all = BTreeSet::new();
    if truth.is_dir() {
        for p in walk(&root(truth)?)? {
            if crate::photo::photo(&p) {
                reference(&p);
            }
        }
    } else if crate::photo::ext(truth) == "csv" {
        let mut rdr = csv::Reader::from_path(truth)?;
        let h = rdr.headers()?.clone();
        let name = h
            .iter()
            .position(|k| k.eq_ignore_ascii_case("filename"))
            .context("Missing filename column")?;
        let keep = h
            .iter()
            .position(|k| matches!(k.to_lowercase().as_str(), "selected" | "keep"));
        for r in rdr.records() {
            let r = r?;
            if keep.is_none_or(|i| {
                matches!(
                    r[i].trim().to_lowercase().as_str(),
                    "1" | "true" | "keep" | "yes" | "pick"
                )
            }) {
                reference(Path::new(&r[name]));
            }
        }
    } else {
        for s in fs::read_to_string(truth)?
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            reference(Path::new(s));
        }
    }
    ensure!(!actual.is_empty(), "No picks found in truth");
    let mut ambiguous = BTreeSet::new();
    let mut manual = 0;
    let mut reasons = BTreeMap::<String, usize>::new();
    let mut groups = BTreeMap::<i64, BTreeSet<String>>::new();
    let sets = crate::brackets::read(&db)?;
    let selected = selections(&db)?;
    let total: usize = db.query_row(
        "SELECT COUNT(*) FROM images WHERE id NOT IN (SELECT jpeg_id FROM raw_jpeg_pairs)",
        [],
        |r| r.get(0),
    )?;
    for r in &selected {
        let key = stem(Path::new(text(&r["filename"])));
        if !all.insert(key.clone()) {
            ambiguous.insert(key.clone());
        }
        if int(&r["human_override"]) != 0 {
            manual += 1;
        }
        if actual.contains(&key) {
            if let Some(group) = r["group_id"].as_i64() {
                if !sets
                    .get(&group)
                    .is_some_and(|set| set.contains_key(&int(&r["id"])))
                {
                    groups.entry(group).or_default().insert(key.clone());
                }
            }
            if r["selected"] != 1 || int(&r["star"]) < min as i64 {
                let reason = if r["selected"] == 1 {
                    "below-min-stars"
                } else {
                    text(&r["reason"])
                };
                *reasons.entry(reason.to_string()).or_default() += 1;
            }
        }
        if r["selected"] == 1 && int(&r["star"]) >= min as i64 {
            predicted.insert(key);
        }
    }
    let tp = predicted.intersection(&actual).count();
    let matched = actual.intersection(&all).count();
    let conflicts: Vec<_> = groups.into_values().filter(|g| g.len() > 1).collect();
    let complete = selected.len() == total
        && matched == actual.len()
        && manual == 0
        && duplicate_truth.is_empty()
        && ambiguous.is_empty();
    ensure!(!strict||complete,"Automatic comparison requires unique filename stems, complete results, no unmatched picks and no manual overrides. Run without --strict to inspect the report.");
    // Separate the one-nomination limit from ranking, quota and star cuts.
    // A stale group table cannot explain the current selection.
    let limited: usize = conflicts.iter().map(|g| g.len() - 1).sum();
    let reachable = matched - limited;
    let mut candidate =
        db.prepare("SELECT is_candidate FROM groups WHERE group_id=? AND image_id=?")?;
    let mut consistent = complete && matched > 0 && tp <= reachable;
    if consistent {
        for row in &selected {
            let Some(group) = row["group_id"].as_i64() else {
                consistent = false;
                break;
            };
            let id = int(&row["id"]);
            if row["selected"] == 1
                && !sets.get(&group).is_some_and(|set| set.contains_key(&id))
                && !candidate.query_row([group, id], |r| r.get::<_, bool>(0))?
            {
                consistent = false;
                break;
            }
        }
    }
    let ceiling = consistent.then(|| {
        json!({"max_hits":reachable,"ceiling_recall":reachable as f64/matched as f64,
        "group_limit_misses":limited,"other_misses":reachable-tp})
    });
    let reason = if !complete || matched == 0 {
        Some("Incomplete or ambiguous automatic comparison")
    } else if !consistent {
        Some("Missing or stale burst assignments")
    } else {
        None
    };
    Ok(json!({
        "grouping_ceiling":ceiling,"grouping_ceiling_unavailable":reason,
        "true_positives":tp,"predicted":predicted.len(),"matched":matched,
        "precision":tp as f64/predicted.len().max(1)as f64,
        "recall":tp as f64/matched.max(1)as f64,
        "f1":2.*tp as f64/(matched+predicted.len()).max(1)as f64,
        "missed":actual.intersection(&all).filter(|k|!predicted.contains(*k)).collect::<Vec<_>>(),
        "extra":predicted.difference(&actual).collect::<Vec<_>>(),
        "unmatched":actual.difference(&all).collect::<Vec<_>>(),
        "reference_coverage":matched as f64/actual.len()as f64,
        "automatic_comparison":complete,"manual_overrides":manual,
        "unscored_or_unselected":total.saturating_sub(selected.len()),
        "ambiguous_project_stems":ambiguous,"duplicate_reference_stems":duplicate_truth,
        "multiple_reference_picks_per_group":conflicts,"missed_frame_reasons":reasons
    }))
}
pub fn insights(p: &Path, apply: bool, reset: bool) -> Result<Value> {
    let dir = root(p)?;
    let db = db(&dir, false, false)?;
    let path = dir.join(".kehpt_weights.json");
    let mut cfg = if path.exists() {
        read_json(&path, 65536)?
    } else {
        json!({})
    };
    ensure!(cfg.is_object(), "Invalid weights");
    if reset {
        if path.exists() {
            fs::remove_file(path)?;
        }
        return Ok(json!({"reset":true}));
    }
    let groups=rows(&db,"WITH calls AS (SELECT s.*,sc.sharpness,sc.exposure,sc.expression,sc.composite,sc.blink_flag,(SELECT ai_decision FROM corrections c WHERE c.image_id=s.image_id ORDER BY c.id LIMIT 1) ai FROM selections s JOIN scores sc USING(image_id))
 SELECT CASE WHEN human_override=0 THEN CASE WHEN selected=1 THEN 'baseline' ELSE 'rejects' END WHEN ai IS NULL THEN 'confirmed' WHEN ai=selected THEN 'reverted' WHEN selected=1 THEN 'rescued' ELSE 'overruled' END bucket, count(*) n,avg(sharpness) sharpness,avg(exposure) exposure,avg(expression) expression,avg(blink_flag) blink_penalty,avg(composite) composite FROM calls GROUP BY bucket",[])?;
    let mut report = json!({});
    for row in groups {
        let key = text(&row["bucket"]).to_owned();
        report[key] = row;
    }
    let genre = meta(&db, "genre")?;
    let defaults = cull::weights(text(&genre));
    let mut changes = vec![];
    let rescued = &report["rescued"];
    let over = &report["overruled"];
    let baseline = &report["baseline"];
    if int(&rescued["n"]) + int(&over["n"]) >= 5 && int(&baseline["n"]) >= 3 {
        for (i, &k) in cull::KEYS.iter().enumerate() {
            let old = cfg[k].as_f64().unwrap_or(defaults[i]);
            if old == 0. {
                continue;
            }
            let weak = |r: &Value| int(&r["n"]) >= 3 && number(&baseline[k]) - number(&r[k]) >= 0.1;
            let down = if i == 2 {
                int(&rescued["n"]) >= 3 && number(&rescued[k]) >= 0.4
            } else {
                weak(rescued)
            };
            let up = i != 2 && weak(over);
            if down != up {
                let new = (old + if up { 0.05 } else { -0.05 }).clamp(0., 1.);
                changes.push(json!({"weight":k,"current":old,"proposed":new}));
                cfg[k] = json!(new);
            }
        }
    }
    if apply && !changes.is_empty() {
        write_json(&path, &cfg, true)?;
    }
    Ok(json!({"groups":report,"adjustments":changes,"applied":apply&&!changes.is_empty()}))
}
