//! Explanations for the optional Second Look queue. Keep the ranking and
//! human decisions intact. This is a projection over the current selections.
use super::*;
use std::collections::HashMap;

// The saved-pick comparison uses the same test for a burst even when
// the winner did not make the initial shortlist.
pub(crate) struct Winner {
    pub id: i64,
    score: f64,
    focus: f64,
    blink: bool,
}

impl From<&Value> for Winner {
    fn from(row: &Value) -> Self {
        Self {
            id: int(&row["id"]),
            score: number(&row["composite"]),
            focus: number(&row["sharpness"]),
            blink: int(&row["blink_flag"]) != 0,
        }
    }
}

impl Winner {
    pub(crate) fn alternative(&self, row: &Value) -> Option<(&'static str, String)> {
        if int(&row["blink_flag"]) != 0 {
            return None;
        }
        let sharp = number(&row["sharpness"]);
        if self.blink && int(&row["face_count"]) > 0 && sharp >= 0.25 {
            Some(("Compare eyes", "The keeper has a possible blink. No blink was flagged in this frame. Compare expressions in Survey.".to_owned()))
        } else if self.score - number(&row["composite"]) <= 0.05 && sharp >= self.focus + 0.10 {
            Some(("Sharper alternative", format!("Sharpness is {:.0} points higher than the keeper on a 100-point scale. Compare focus in Survey.", (sharp-self.focus)*100.)))
        } else {
            None
        }
    }
}

pub(crate) fn annotate(images: &mut [Value]) {
    let mut winners = HashMap::new();
    for r in images.iter() {
        if int(&r["selected"]) == 1
            && int(&r["human_override"]) == 0
            && r["reason"] != "exposure bracket"
        {
            if let Some(group) = r["group_id"].as_i64() {
                winners.insert(group, Winner::from(r));
            }
        }
    }
    for r in images {
        if int(&r["human_override"]) != 0 || r["reason"] == "exposure bracket" {
            continue;
        }
        let blink = int(&r["blink_flag"]) != 0;
        let sharp = number(&r["sharpness"]);
        if int(&r["selected"]) != 0 {
            if blink {
                r["review_hint"] = json!({"label":"Check eyes","detail":"Possible blink in a keeper. Inspect eyes at full size."});
            } else if r["sharpness"].is_number() && sharp < 0.3 {
                r["review_hint"] = json!({"label":"Check focus","detail":"Low sharpness in a keeper. Check the important detail at full size."});
            } else if r["exposure"].as_f64().is_some_and(|v| v < 0.25) {
                r["review_hint"] = json!({"label":"Check exposure","detail":"Exposure scored poorly. Inspect highlights and shadows before delivery."});
            }
        } else if maybe(r) {
            r["review_hint"] = json!({"label":"Near cutoff","detail":"Best in this burst, just outside the shortlist. Check whether this moment belongs in the set."});
        } else if r["reason"] == "duplicate-inferior" {
            let Some(winner) = r["group_id"].as_i64().and_then(|g| winners.get(&g)) else {
                continue;
            };
            let Some((label, detail)) = winner.alternative(r) else {
                continue;
            };
            r["review_hint"] = json!({"label":label,"detail":detail,"compared_to":winner.id});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queues_quality_risks_without_changing_picks_or_overriding_people() {
        let mut rows = vec![
            json!({"id":1,"group_id":1,"selected":1,"sharpness":0.7,"blink_flag":1,"composite":0.8}),
            json!({"id":2,"group_id":1,"selected":0,"sharpness":0.6,"face_count":1,"reason":"duplicate-inferior"}),
            json!({"id":3,"group_id":1,"selected":0,"sharpness":0.6,"face_count":0,"reason":"duplicate-inferior"}),
            json!({"id":4,"group_id":2,"selected":1,"sharpness":0.2,"composite":0.7}),
            json!({"id":5,"group_id":2,"selected":0,"sharpness":0.7,"composite":0.68,"reason":"duplicate-inferior"}),
            json!({"id":6,"group_id":2,"selected":0,"sharpness":0.9,"composite":0.2,"reason":"duplicate-inferior"}),
            json!({"id":7,"selected":1,"blink_flag":1,"human_override":1}),
            json!({"id":8,"selected":1,"reason":"exposure bracket","exposure":0.1}),
            json!({"id":9,"selected":0,"colour_label":"yellow","pick_flag":""}),
        ];
        let before = rows.clone();
        annotate(&mut rows);
        assert_eq!(rows[0]["review_hint"]["label"], "Check eyes");
        assert_eq!(rows[1]["review_hint"]["compared_to"], 1);
        assert_eq!(rows[3]["review_hint"]["label"], "Check focus");
        assert_eq!(rows[4]["review_hint"]["compared_to"], 4);
        assert_eq!(rows[8]["review_hint"]["label"], "Near cutoff");
        for i in [2, 5, 6, 7] {
            assert!(rows[i]["review_hint"].is_null());
        }
        for row in &mut rows {
            row.as_object_mut().unwrap().remove("review_hint");
        }
        assert_eq!(rows, before);
    }
}
