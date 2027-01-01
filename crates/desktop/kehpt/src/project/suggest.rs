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
    let mut prior = HashMap::new();
    for row in data["photos"].as_array().context("Missing version list")? {
        let path = original(&dir, row)?;
        let entry = prior.entry(path).or_insert_with(|| cull::Prior {
            stamp: row["stamp"].clone(),
            source: row["source"].clone(),
            keep: None,
        });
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
    let result = cull::suggest(&dir, &config, &prior)?;
    if opt.check_picks {
        compare(
            &data,
            result,
            &config,
            dir.join(".kehpt_weights.json").exists(),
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
    let covered = shortlist.kept + extra.kept;
    Ok(json!({
        "pick_check":{
            "genre":config.genre, "target":config.target,"custom_weights":custom_weights,
            "shortlist_recall":shortlist.kept as f64 / total.kept as f64,
            "review_recall":covered as f64 / total.kept as f64,
            "missed":total.kept-covered,
            "originals":total, "shortlist":shortlist, "extra":extra,
            "reused_scores":result["reused_scores"],
            "shared_scores":result["shared_scores"],
            "frames":frames
        }
    }))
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
            &cull::Options::default(),
            false,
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
