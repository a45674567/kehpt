//! Portable version saves and explicit resolution of concurrent edits.
use super::*;

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// Return a comparison instead of failing on a stale version.
    #[arg(long,conflicts_with_all=["keep_both","use_disk"])]
    review_conflicts: bool,
    /// Preserve my pending edit as a separate version after reviewing the conflict.
    #[arg(long, value_name = "TOKEN", conflicts_with = "use_disk")]
    keep_both: Option<String>,
    /// Return the reviewed version on disk without writing anything.
    #[arg(long, value_name = "TOKEN")]
    use_disk: Option<String>,
}

// Restore the same transient fields as project open, without rescanning a
// potentially large folder or replacing other queued edits in the desktop.
pub(super) fn view(version: &Value, path: &Path, dir: &Path, source: &Value) -> Result<Value> {
    let mut row = version.clone();
    row["revision"] = json!(hash(&serde_json::to_vec(version)?));
    row["path"] = json!(relative(path.strip_prefix(dir)?)?);
    row["source"] = source.clone();
    row["stamp"] = json!(stamp(path)?);
    Ok(row)
}

fn fork(versions: &mut Vec<Value>, mut local: Value, token: &str) -> Result<Value> {
    // A retry after a lost response should find the same copy. Keep the
    // imported identity and its refresh bookkeeping on the on-disk version.
    let id = format!("local-{}", hash(&serde_json::to_vec(&(token, &local))?));
    local["id"] = json!(id);
    for key in ["baseline", "imported"] {
        local.as_object_mut().unwrap().remove(key);
    }
    if let Some(existing) = versions.iter().find(|v| v["id"] == id) {
        local["name"] = existing["name"].clone();
        ensure!(
            existing == &local,
            "The saved copy was edited again. Reopen the folder."
        );
        return Ok(local);
    }
    let base = format!("{} · Local copy", text(&local["name"]));
    let mut name = base.clone();
    let mut number = 2;
    while versions.iter().any(|v| v["name"] == name) {
        name = format!("{base} {number}");
        number += 1;
    }
    local["name"] = json!(name);
    versions.push(local.clone());
    Ok(local)
}

// A first sidecar must preserve existing Classic decisions and XMP defaults.
pub(super) fn starting(
    dir: &Path,
    path: &Path,
    h: &str,
    unsaved: bool,
    from_classic: bool,
) -> Result<Value> {
    let classic = legacy_records(dir, Some(path))?.remove(&relative(path.strip_prefix(dir)?)?);
    ensure!(
        unsaved || (from_classic && classic.is_some()),
        "Sidecar is missing. Reopen the folder."
    );
    let original = if let Some(mut record) = classic {
        ensure!(
            record["source"].is_null() || record["source"] == h,
            "Classic original changed. Check the photo before saving."
        );
        record["versions"][0].take()
    } else {
        let mut v = initial();
        if let Some(x) = presets::companion(path) {
            presets::apply_xmp(&mut v, &x, path);
        }
        v
    };
    ensure!(
        original["legacy"] != true,
        "Use the classic editor for this photo"
    );
    Ok(original)
}

pub(super) fn run(options: Options, mut row: Value) -> Result<Value> {
    let dir = &root(&options.folder)?;
    let path = original(dir, &row)?;
    let _lock = lock(dir)?;
    ensure!(row["legacy"]!=true,"This photo has an existing database edit. Use the classic editor to preserve all local adjustments.");
    let before = stamp(&path)?;
    ensure!(
        row["stamp"] == json!(before),
        "Photo changed. Reopen the folder."
    );
    let h = digest(&path)?;
    ensure!(
        row["source"].is_null() || row["source"] == h,
        "Photo has changed"
    );
    validate_version(&row)?;
    masks::load(dir, &mut gradient::portable(&row["settings"])?)?;
    let sc = within(dir, &sidecar(&path)?)?;
    let existed = sc.try_exists()?;
    let mut doc = if existed {
        document(&sc)?
    } else {
        ensure!(row["new"] != true, "Save the original version first");
        let original = starting(
            dir,
            &path,
            &h,
            row["source"].is_null(),
            row["from_classic"] == true,
        )?;
        json!({"format":"kehpt.photo/1","source":h,"versions":[original]})
    };
    ensure!(
        doc["source"] == h,
        "Sidecar belongs to a different original"
    );
    let rev = row["revision"].clone();
    let fresh = row["new"] == true;
    let row_from_classic = row["from_classic"] == true;
    let o = row.as_object_mut().context("Invalid version")?;
    for k in ["revision", "source", "path", "stamp", "new", "from_classic"] {
        o.remove(k);
    }
    ensure!(
        row["id"].is_string()
            && row["star"].as_i64().is_some_and(|x| (0..=5).contains(&x))
            && row["flag"].as_i64().is_some_and(|x| (-1..=1).contains(&x)),
        "Invalid photo decision"
    );
    let previous = existed.then(|| doc.clone());
    let decision = options.keep_both.as_ref().or(options.use_disk.as_ref());
    let versions = doc["versions"].as_array_mut().unwrap();
    if let Some(saved) = versions.iter().find(|v| v["id"] == row["id"]) {
        let current = hash(&serde_json::to_vec(saved)?);
        if !fresh && rev != current && (options.review_conflicts || decision.is_some()) {
            ensure!(rev.is_string(), "Missing base version");
            let mut disk = view(saved, &path, dir, &json!(h))?;
            if !existed {
                if row_from_classic {
                    disk["from_classic"] = json!(true);
                } else {
                    disk["source"] = Value::Null;
                }
            }
            let token = hash(&serde_json::to_vec(&(
                "conflict/1",
                dir,
                &path,
                &h,
                &current,
                &rev,
                &row,
            ))?);
            ensure!(stamp(&path)? == before, "Photo changed during comparison");
            if decision != Some(&token) {
                return Ok(json!({"conflict":token,"disk":disk,"written":false}));
            }
            if options.use_disk.is_some() {
                return Ok(json!({"resolved":"disk","disk":disk,"written":false}));
            }
            let local = fork(versions, row, &token)?;
            let written = previous.as_ref() != Some(&doc);
            if written {
                commit(dir, &sc, &doc, previous.as_ref())?;
            }
            let local = view(&local, &path, dir, &json!(h))?;
            disk.as_object_mut().unwrap().remove("from_classic");
            disk["source"] = json!(h);
            return Ok(json!({"resolved":"both","disk":disk,"local":local,"written":written}));
        }
    }
    ensure!(
        decision.is_none(),
        "Conflict no longer applies. Retry the save."
    );
    if let Some(old) = versions.iter_mut().find(|v| v["id"] == row["id"]) {
        ensure!(
            !fresh && rev == hash(&serde_json::to_vec(&old)?),
            "Edit changed on disk. Reopen the project before saving."
        );
        if row["settings"] != old["settings"] {
            let mut history = old["history"].as_array().cloned().unwrap_or_default();
            let before = old["settings"]
                .as_object()
                .context("Invalid saved adjustments")?;
            let after = row["settings"].as_object().context("Invalid adjustments")?;
            let changed = before
                .keys()
                .chain(after.keys())
                .filter(|key| before.get(*key) != after.get(*key))
                .collect::<std::collections::BTreeSet<_>>();
            let name = if after.is_empty() {
                "Before reset".to_owned()
            } else if changed.len() == 1 {
                let key = changed.first().unwrap();
                match key.split_once('_') {
                    Some((control @ ("hue" | "saturation" | "luminance"), band)) => {
                        format!("Before {band} {control}")
                    }
                    _ if key.as_str() == "gradients" => "Before mask edit".into(),
                    _ if key.as_str() == "linear" => "Before linear colour edit".into(),
                    _ if key.as_str() == "spots" => "Before spot repair".into(),
                    _ => format!("Before {}", key.replace('_', " ")),
                }
            } else {
                "Previous adjustments".to_owned()
            };
            history.push(json!({"name":name,"settings":old["settings"]}));
            if history.len() > 40 {
                history.drain(..history.len() - 40);
            }
            row["history"] = json!(history);
        }
        *old = row.clone()
    } else {
        ensure!(fresh || versions.is_empty(), "Version changed on disk");
        versions.push(row.clone());
    }
    ensure!(stamp(&path)? == before, "Photo changed");
    commit(dir, &sc, &doc, previous.as_ref())?;
    Ok(json!({"revision":hash(&serde_json::to_vec(&row)?),"source":h,"history":row["history"]}))
}
