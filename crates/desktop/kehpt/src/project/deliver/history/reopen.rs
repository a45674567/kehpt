//! A receipt is evidence, never a set of instructions to load arbitrary paths.
//! Only a version in this project that reproduces the JPEG can be copied.
use super::*;
use crate::project::save as versions;

pub(super) fn run(
    dir: &Path,
    receipt: Receipt,
    id: &str,
    file: &str,
    expect: Option<&str>,
) -> Result<Value> {
    let mut matches = receipt.entries.into_iter().filter(|e| e.file == file);
    let entry = matches.next().context("File missing from this delivery")?;
    ensure!(matches.next().is_none(), "Ambiguous delivery filename");
    ensure!(
        receipt.edge.is_none_or(|n| (320..=16384).contains(&n)),
        "Invalid delivery size"
    );
    let _guard = expect.map(|_| lock(dir)).transpose()?;
    let path = walk(dir)?
        .into_iter()
        .find(|p| {
            photo::photo(p)
                && p.strip_prefix(dir)
                    .ok()
                    .and_then(|rel| relative(rel).ok())
                    .as_deref()
                    == Some(&entry.path)
        })
        .context("Original unavailable at its project location")?;
    let sc = within(dir, &sidecar(&path)?)?;
    let previous = sc.try_exists()?.then(|| document(&sc)).transpose()?;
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
        "delivery-reopen/1",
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
    let bytes = render_version(dir, &row, None, receipt.edge, None)?;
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
    if expect.is_some() {
        let local = versions::view(&copy, &path, dir, &doc["source"])?;
        ensure!(
            local["stamp"] == row["stamp"],
            "Original changed during verification"
        );
        commit(dir, &sc, &doc, previous.as_ref())?;
        result["written"] = json!(true);
        result["local"] = local;
    }
    Ok(result)
}
