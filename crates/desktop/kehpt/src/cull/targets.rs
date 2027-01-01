//! Replay selection against the same sorted burst winners without reading,
//! decoding, scoring or clustering the originals a second time.
use super::*;
use crate::web::attention::Winner;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Outcome {
    Shortlist,
    Extra,
    Neither,
}

pub(crate) struct Trial {
    pub target: u8,
    // One byte per original in the same order as the analysis rows.
    pub outcomes: Vec<Outcome>,
}

pub(super) struct Cut {
    pub chosen: HashSet<i64>,
    pub borderline: HashSet<i64>,
    pub cut: f64,
}

pub(super) fn count(originals: usize, percent: f64) -> usize {
    ((originals as f64 * percent / 100.) as usize).max(1)
}

pub(super) fn rank(candidates: &[&Frame], target: usize, reserved: usize, margin: f64) -> Cut {
    let quota = target.saturating_sub(reserved).min(candidates.len());
    let cut = if quota > 0 {
        candidates[quota - 1].score
    } else {
        0.
    };
    let chosen = candidates[..quota].iter().map(|f| f.id).collect();
    let borderline = candidates[quota..]
        .iter()
        .filter(|f| {
            quota > 0 && margin > 0. && f.quality.defect().is_none() && f.score >= cut - margin
        })
        .take(((target as f64 * 0.5).round_ties_even() as usize).max(1))
        .map(|f| f.id)
        .collect();
    Cut {
        chosen,
        borderline,
        cut,
    }
}

// An alternative is shown only at targets that select its burst winner.
// A change in quota never changes the winner within a burst.
pub(super) fn alternatives(rows: &[Value], candidates: &[&Frame]) -> HashMap<i64, i64> {
    let ids: HashSet<_> = candidates.iter().map(|f| f.id).collect();
    let winners: HashMap<_, _> = rows
        .iter()
        .filter(|r| ids.contains(&int(&r["id"])))
        .filter_map(|r| Some((r["group_id"].as_i64()?, Winner::from(r))))
        .collect();
    rows.iter()
        .filter(|r| r["reason"] == "duplicate-inferior")
        .filter_map(|r| {
            let winner = winners.get(&r["group_id"].as_i64()?)?;
            winner.alternative(r)?;
            Some((int(&r["id"]), winner.id))
        })
        .collect()
}

impl Cut {
    pub(super) fn replay(
        &self,
        rows: &[Value],
        protected: &HashSet<i64>,
        alternatives: &HashMap<i64, i64>,
    ) -> Vec<Outcome> {
        rows.iter()
            .map(|r| {
                let id = int(&r["id"]);
                if protected.contains(&id) || self.chosen.contains(&id) {
                    Outcome::Shortlist
                } else if self.borderline.contains(&id)
                    || alternatives
                        .get(&id)
                        .is_some_and(|winner| self.chosen.contains(winner))
                {
                    Outcome::Extra
                } else {
                    Outcome::Neither
                }
            })
            .collect()
    }
}

#[test]
fn compare_reserves_brackets_and_only_counts_alternatives_of_selected_winners() {
    use Outcome::*;
    let frame = |id, score, blink| Frame {
        id,
        score,
        time: None,
        hash: 0,
        signature: None,
        vector: None,
        manual: None,
        capture: None,
        quality: Quality {
            sharpness: 0.6,
            exposure: 0.6,
            blink,
            faces: 1,
        },
    };
    let top = frame(1, 0.82, false);
    let second = frame(2, 0.8, true);
    let third = frame(3, 0.78, false);
    let candidates = [&top, &second, &third];
    let protected = HashSet::from([6, 7, 8]);
    // Deliberately change row order relative to rank and group order.
    let rows = [
        json!({"id":2,"group_id":2,"composite":0.8,"blink_flag":1,"sharpness":0.6}),
        json!({"id":1,"group_id":1,"composite":0.82,"sharpness":0.6}),
        json!({"id":3,"group_id":3,"composite":0.78,"sharpness":0.6}),
        json!({"id":4,"group_id":1,"reason":"duplicate-inferior","composite":0.81,"sharpness":0.8}),
        json!({"id":5,"group_id":2,"reason":"duplicate-inferior","face_count":1,"sharpness":0.3}),
        json!({"id":6}),
        json!({"id":7}),
        json!({"id":8}),
    ];
    let pairs = alternatives(&rows, &candidates);
    let at = |n| rank(&candidates, n, protected.len(), 0.05).replay(&rows, &protected, &pairs);
    assert_eq!(
        at(1),
        [Neither, Neither, Neither, Neither, Neither, Shortlist, Shortlist, Shortlist]
    );
    assert_eq!(
        at(4),
        [Neither, Shortlist, Extra, Extra, Neither, Shortlist, Shortlist, Shortlist]
    );
    assert_eq!(
        at(5),
        [Shortlist, Shortlist, Extra, Extra, Extra, Shortlist, Shortlist, Shortlist]
    );
    assert_eq!(
        at(8),
        [Shortlist, Shortlist, Shortlist, Extra, Extra, Shortlist, Shortlist, Shortlist]
    );
}
