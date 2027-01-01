//! A receipt is evidence, never a set of instructions to load arbitrary paths.
//! Only a version in this project that reproduces the JPEG can be copied.
use super::*;
use crate::project::save as versions;

// An occupied path or a stranded edit needs explicit repair. Never redirect
// either to another copy, even if it would reproduce the JPEG.
fn locate(
    dir: &Path,
    entry: &Entry,
    entries: &[Entry],
    stop: &impl Fn() -> bool,
) -> Result<PathBuf> {
    let old = within(dir, &dir.join(&entry.path))?;
    ensure!(
        relative(old.strip_prefix(dir)?)? == entry.path
            && !entry.path.split('/').any(|s| s.starts_with('.'))
            && photo::photo(&old),
        "Invalid original location"
    );
    if old.try_exists()? {
        ensure!(old.is_file(), "Original location is occupied");
        // Match the live directory entry exactly, even on case-insensitive volumes.
        for item in fs::read_dir(old.parent().context("Missing original folder")?)? {
            let item = item?;
            if item.file_name() == old.file_name().unwrap() && item.file_type()?.is_file() {
                return within(dir, &item.path());
            }
        }
        anyhow::bail!("Check the original filename and its letter case.");
    }
    ensure!(
        !within(dir, &sidecar(&old)?)?.try_exists()?,
        "Edits remain at the old location. Reconnect this photo first."
    );
    ensure!(
        !entries
            .iter()
            .any(|other| other.source == entry.source && other.path != entry.path),
        "Several originals in this delivery shared the same contents. Restore the original path."
    );
    let mut sources = BTreeMap::from([(entry.source.clone(), None)]);
    let sizes = entry.source_bytes.into_iter().collect();
    relocate::find(dir, &sizes, &mut sources, stop)?;
    let new = sources[&entry.source]
        .as_deref()
        .context("No matching original in this project")?;
    let path = within(dir, &dir.join(new))?;
    ensure!(
        photo::ext(&old) == photo::ext(&path),
        "The original file type changed"
    );
    Ok(path)
}

pub(super) fn run(
    dir: &Path,
    receipt: Receipt,
    id: &str,
    file: &str,
    expect: Option<&str>,
) -> Result<Value> {
    let mut matches = receipt.entries.iter().filter(|e| e.file == file);
    let entry = matches.next().context("File missing from this delivery")?;
    ensure!(matches.next().is_none(), "Ambiguous delivery filename");
    ensure!(
        receipt.edge.is_none_or(|n| (320..=16384).contains(&n)),
        "Invalid delivery size"
    );
    let stop = transfer::stop_token();
    checkpoint(&stop)?;
    let _guard = expect.map(|_| lock(dir)).transpose()?;
    let path = locate(dir, entry, &receipt.entries, &stop)?;
    let current = relative(path.strip_prefix(dir)?)?;
    let moved = current != entry.path;
    let sc = within(dir, &sidecar(&path)?)?;
    let previous = sc.try_exists()?.then(|| document(&sc)).transpose()?;
    ensure!(
        !entry.had_sidecar || previous.is_some(),
        "The saved edits are missing. Reconnect or restore the sidecar first."
    );
    let mut doc = match &previous {
        Some(doc) => doc.clone(),
        None => {
            let initial = versions::starting(dir, &path, &entry.source, true, false)?;
            json!({"format":"kehpt.photo/1","source":entry.source,"versions":[initial]})
        }
    };
    ensure!(doc["source"] == entry.source, "The original has changed");
    let base = doc["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == entry.version)
        .context("The delivered version is missing")?;
    ensure!(
        base["legacy"] != true,
        "Open this photo in the classic editor"
    );
    let mut row = versions::view(base, &path, dir, &doc["source"])?;
    if moved && previous.is_none() {
        ensure!(
            entry.revision.is_some() && row["revision"].as_str() == entry.revision.as_deref(),
            "Cannot verify the moved photo's settings. Restore the original location."
        );
    }
    let neutral = json!({});
    let (matched, adjustments) = if settings(&base["settings"])?.fingerprint()? == entry.recipe {
        (json!({"current":true}), &base["settings"])
    } else {
        issued_settings(dir, base, &neutral, &json!(entry.recipe))?.context(
            "The delivered adjustments are unavailable. Check saved snapshots and mask files.",
        )?
    };
    row["settings"] = adjustments.clone();
    let token = hash(&serde_json::to_vec(&(
        "delivery-reopen/2",
        &current,
        dir,
        id,
        file,
        &row["stamp"],
        &doc,
        previous.is_some(),
        &matched,
    ))?);
    if let Some(expected) = expect {
        ensure!(
            expected == token,
            "This version changed. Check the edit again."
        );
    }
    checkpoint(&stop)?;
    transfer::progress("Comparing delivered JPEG", 0, 1, 0);
    let bytes = render_version(dir, &row, None, receipt.edge, None)?;
    checkpoint(&stop)?;
    ensure!(
        hash(&bytes) == entry.sha256,
        "This render no longer matches the delivered JPEG."
    );
    let mut copy = base.clone();
    for key in ["baseline", "imported", "history", "snapshots"] {
        copy.as_object_mut().unwrap().remove(key);
    }
    let label = format!("Delivered · {file}");
    let mut name = label.clone();
    let all = doc["versions"].as_array_mut().unwrap();
    let mut number = 2;
    while all.iter().any(|v| v["name"] == name) {
        name = format!("{label} {number}");
        number += 1;
    }
    copy["id"] = json!(format!("local-{token}"));
    copy["name"] = json!(name);
    copy["settings"] = row["settings"].take();
    all.push(copy.clone());
    validate_document(&doc)?;
    let mut result = json!({"written":false,"plan":token,"file":file,"receipt":id,
        "path":entry.path,"version":entry.version,"name":name,"matched":matched});
    if moved {
        result["moved"] = json!({"from":entry.path, "to":current});
    }
    if expect.is_some() {
        let local = versions::view(&copy, &path, dir, &doc["source"])?;
        ensure!(
            local["stamp"] == row["stamp"],
            "Original changed during verification"
        );
        checkpoint(&stop)?;
        commit(dir, &sc, &doc, previous.as_ref())?;
        result["written"] = json!(true);
        result["local"] = local;
    }
    Ok(result)
}
