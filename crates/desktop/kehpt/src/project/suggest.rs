//! Rank originals without creating a catalog or writing decisions. A physical
//! exposure is scored once even when it has multiple Lightroom virtual copies.
use super::*;
use crate::cull;
use std::collections::HashMap;

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    #[arg(long,default_value="general",value_parser=cull::GENRES)]
    genre: String,
    /// Approximate percentage of original exposures, including existing picks.
    #[arg(long,default_value_t=25,value_parser=clap::value_parser!(u8).range(1..=100))]
    target: u8,
    /// Rank without using saved decisions, then compare with picks and ratings.
    #[arg(long)]
    check_picks: bool,
}

pub(super) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let data = open(&dir)?;
    let sources = references::Map::load(&dir)?;
    let mut prior = HashMap::new();
    for row in data["photos"].as_array().context("Missing version list")? {
        let path = match &sources {
            Some(map) => map.checked_path(row)?,
            None => local_original(&dir, row)?,
        };
        let entry = prior.entry(path).or_insert_with(|| cull::Prior {
            logical: text(&row["path"]).to_owned(),
            stamp: row["stamp"].clone(),
            source: row["source"].clone(),
            keep: None,
        });
        ensure!(
            entry.logical == row["path"],
            "Multiple project paths refer to the same original"
        );
        // An explicit pick or rated copy protects its exposure. A rejection
        // can never be promoted automatically, even by bracket protection.
        if priority(row) >= 2 {
            entry.keep = Some(true);
        } else if int(&row["flag"]) < 0 || row["legacy"] == true {
            entry.keep.get_or_insert(false);
        }
    }
    if opt.check_picks {
        ensure!(
            prior.values().any(|v| v.keep == Some(true)),
            "Save a pick or rate a photo before checking this shoot."
        );
        for v in prior.values_mut() {
            v.keep = None;
        }
    }
    let config = cull::Options {
        genre: opt.genre,
        target: Some(f64::from(opt.target)),
        phash_threshold: 12,
        timestamp_window: 3.,
        maybe_margin: 0.05,
        protect_variations: true,
        protect_brackets: true,
        workers: 2,
        score_workers: 2,
        no_export: true,
        no_taste: true,
        ..Default::default()
    };
    let mut trials = Vec::new();
    if opt.check_picks {
        for target in [10, 20, 30, 50, 75, 100] {
            if target != opt.target {
                trials.push(cull::Trial {
                    target,
                    outcomes: Vec::new(),
                });
            }
        }
    }
    let result = cull::suggest(&dir, &config, &prior, &mut trials, sources.is_some())?;
    if opt.check_picks {
        compare(
            &data,
            result,
            &config,
            dir.join(".kehpt_weights.json").exists(),
            trials,
        )
    } else {
        Ok(result)
    }
}

// Use one label per exposure. An explicit pick takes precedence over a
// rating and a rated copy over a rejection on another version.
fn priority(row: &Value) -> u8 {
    let flag = int(&row["flag"]);
    if flag > 0 {
        3
    } else if flag < 0 {
        1
    } else if int(&row["star"]) > 0 {
        2
    } else {
        0
    }
}

#[derive(Default, serde::Serialize)]
struct Counts {
    total: usize,
    kept: usize,
    rejected: usize,
    unlabelled: usize,
}
impl Counts {
    fn add(&mut self, label: &str) {
        self.total += 1;
        match label {
            "keep" => self.kept += 1,
            "reject" => self.rejected += 1,
            _ => self.unlabelled += 1,
        }
    }
}

fn compare(
    data: &Value,
    mut result: Value,
    config: &cull::Options,
    custom_weights: bool,
    trials: Vec<cull::Trial>,
) -> Result<Value> {
    let mut references: HashMap<&str, Vec<&Value>> = HashMap::new();
    for row in data["photos"]
        .as_array()
        .context("Missing photo versions")?
    {
        references.entry(text(&row["path"])).or_default().push(row);
    }
    let mut total = Counts::default();
    let mut shortlist = Counts::default();
    let mut extra = Counts::default();
    let mut frames = result["analysis"].take();
    for frame in frames.as_array_mut().context("Missing analysis results")? {
        let versions = references
            .remove(text(&frame["path"]))
            .context("Photo list changed during analysis")?;
        let mut reference = versions[0];
        for v in &versions {
            if priority(v) > priority(reference) {
                reference = v;
            }
        }
        let label = match priority(reference) {
            2 | 3 => "keep",
            1 => "reject",
            _ => "unlabelled",
        };
        total.add(label);
        if frame["suggested"] == true {
            shortlist.add(label);
        } else if frame["hint"].is_object() {
            // Second Look also warns about selected frames. They must not
            // count twice toward either review effort or keeper coverage.
            extra.add(label);
        }
        frame["reference"] = json!(label);
        frame["version"] = reference["id"].clone();
        frame["versions"] = Value::Array(
            versions
                .iter()
                .map(|v| json!([v["id"], v["revision"]]))
                .collect(),
        );
    }
    ensure!(references.is_empty(), "Photo list changed during analysis");
    ensure!(total.kept > 0, "No saved picks to check");
    // The reference decisions enter the comparison only after every target
    // has been ranked. Send aggregate counts, not another copy of every frame.
    let summary = |target: f64, shortlist: &Counts, extra: &Counts| {
        let covered = shortlist.kept + extra.kept;
        json!({
            "target": target,
            "shortlist_recall":shortlist.kept as f64 / total.kept as f64,
            "review_recall":covered as f64 / total.kept as f64,
            "missed":total.kept-covered,
            "shortlist":shortlist, "extra":extra,
        })
    };
    let mut check = summary(config.target.context("Missing target")?, &shortlist, &extra);
    let mut targets = vec![check.clone()];
    let rows = frames.as_array().context("Missing frames")?;
    for trial in trials {
        ensure!(
            trial.outcomes.len() == rows.len(),
            "Incomplete target comparison"
        );
        let mut selected = Counts::default();
        let mut additional = Counts::default();
        for (row, outcome) in rows.iter().zip(trial.outcomes) {
            let label = text(&row["reference"]);
            match outcome {
                cull::Outcome::Shortlist => selected.add(label),
                cull::Outcome::Extra => additional.add(label),
                cull::Outcome::Neither => (),
            }
        }
        targets.push(summary(f64::from(trial.target), &selected, &additional));
    }
    targets.sort_by(|a, b| number(&a["target"]).total_cmp(&number(&b["target"])));
    check["targets"] = Value::Array(targets);
    check["genre"] = json!(config.genre);
    check["custom_weights"] = json!(custom_weights);
    check["originals"] = json!(total);
    check["reused_scores"] = result["reused_scores"].take();
    check["shared_scores"] = result["shared_scores"].take();
    check["frames"] = frames;
    let mut response = json!({});
    response["pick_check"] = check;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_look_only_counts_extra_work_and_additional_keepers() {
        let mut photos = vec![];
        let mut frames = vec![];
        let cases = [
            (1, true, true),
            (1, false, true),
            (1, false, false),
            (-1, true, true),
            (-1, false, true),
            (0, false, true),
            (0, true, false),
        ];
        for (i, (flag, keep, hint)) in cases.into_iter().enumerate() {
            let path = format!("{i}.jpg");
            photos.push(json!({"path":path,"id":"master","flag":flag}));
            frames.push(json!({"path":path,"suggested":keep,"hint":hint.then(||json!({}))}));
        }
        let data = json!({"photos":photos});
        let report = compare(
            &data,
            json!({"analysis":frames}),
            &cull::Options {
                target: Some(25.),
                ..Default::default()
            },
            false,
            Vec::new(),
        )
        .unwrap();
        let check = &report["pick_check"];
        for set in ["shortlist", "extra"] {
            assert_eq!(
                check[set],
                json!({"total":3,"kept":1,"rejected":1,"unlabelled":1})
            );
        }
        assert_eq!(check["missed"], 1);
        assert_eq!(check["shortlist_recall"], 1. / 3.);
        assert_eq!(check["review_recall"], 2. / 3.);
    }
}
