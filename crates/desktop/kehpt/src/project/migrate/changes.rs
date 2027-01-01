//! Preview the same merge used for publication, one sidecar at a time.
//! The report contains summaries only. Masks and edit histories stay local.
use super::*;

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Changes {
    new_originals: Vec<Value>,
    new_bytes: u64,
    additions: Vec<Value>,
    updates: Vec<Value>,
    copies: Vec<Value>,
    unchanged: usize,
}

pub(super) enum Action {
    Add,
    Update,
    Copy,
}

pub(super) fn revision(doc: &Value) -> Result<String> {
    Ok(hash(&serde_json::to_vec(doc)?))
}

impl Changes {
    pub(super) fn conflicts(&self) -> usize {
        self.copies.len()
    }

    pub(super) fn preview(&mut self, dir: &Path, item: &Original<'_>) -> Result<Option<String>> {
        let path = within(dir, &dir.join(&item.location))?;
        let sc = within(dir, &sidecar(&path)?)?;
        let name = relative(&item.location)?;
        let versions = &item.photo.versions;
        if !item.verified {
            self.new_originals
                .push(json!({"photo":name,"versions":versions.len()}));
            self.new_bytes += item.revision.0;
        }
        if !sc.try_exists()? {
            if item.verified {
                for v in versions {
                    self.additions.push(summary(&name, v));
                }
            }
            return Ok(None);
        }
        let mut doc = document(&sc).with_context(|| format!("Check saved edits for {name}"))?;
        ensure!(
            doc["source"] == item.digest,
            "Saved edits belong to a different original at {name}"
        );
        let before = revision(&doc)?;
        self.unchanged += versions.len();
        merge(&mut doc, versions, |action, old, new| {
            self.unchanged -= 1;
            let mut entry = summary(&name, new);
            if let Some(previous) = old {
                entry["previous"] = previous["name"].clone();
                entry["previousStar"] = previous["star"].clone();
                if previous["stack"] != new["stack"] || previous["position"] != new["position"] {
                    entry["previousStack"] = previous["stack"].clone();
                    entry["stack"] = new["stack"].clone();
                    entry["previousPosition"] = previous["position"].clone();
                    entry["position"] = new["position"].clone();
                }
                entry["fields"] = json!([
                    "settings",
                    "star",
                    "flag",
                    "label",
                    "keywords",
                    "collections",
                    "stack",
                    "position",
                    "name"
                ]
                .into_iter()
                .filter(|k| previous[*k] != new[*k])
                .collect::<Vec<_>>());
            }
            match action {
                Action::Add => self.additions.push(entry),
                Action::Update => self.updates.push(entry),
                Action::Copy => self.copies.push(entry),
            }
        })?;
        Ok(Some(before))
    }
}

fn summary(photo: &str, version: &Value) -> Value {
    json!({"photo":photo,"version":version["name"],"id":version["id"],"star":version["star"]})
}
