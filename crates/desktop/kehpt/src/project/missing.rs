//! Offline review only reads the local project and its last completed report.
//! A saved path is display data. Never resolve it or probe the source drive.
use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;

const LIMIT: u64 = 256 << 20;
const INVALID: &str = "The saved migration report does not match this project. Reconnect the catalog and check the migration again.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    catalog: String,
    written: bool,
    missing: Vec<String>,
    #[serde(default)]
    missing_root_ids: Vec<i64>,
    roots: BTreeMap<i64, String>,
}

pub(super) fn list(dir: &Path) -> Result<Value> {
    let info = within(dir, &dir.join(".kehpt/project.json"))?;
    let project = record::read(&info)?;
    ensure!(
        (project["format"] == "kehpt.project/1" || project["format"] == references::FORMAT)
            && project["complete"] == true,
        "Open a completed Lightroom copy"
    );
    let count = project["missingCount"]
        .as_u64()
        .or_else(|| project["missing"].as_array().map(|v| v.len() as u64))
        .context(INVALID)?;
    if count == 0 {
        return Ok(json!({"missing":[], "roots":{}, "missingRootIds":[], "verified":false}));
    }
    let signature = project["signature"].as_str().context(INVALID)?;
    ensure!(
        signature.len() == 64 && signature.bytes().all(|b| b.is_ascii_hexdigit()),
        INVALID
    );
    let path = within(
        dir,
        &dir.join(".kehpt/migration")
            .join(signature)
            .join("report.json"),
    )?;
    ensure!(
        path.is_file(),
        "Missing migration report. Reconnect the catalog and check the migration again."
    );
    let file = fs::File::open(&path)?;
    ensure!(
        file.metadata()?.len() <= LIMIT,
        "Migration report exceeds 256 MiB"
    );
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "Migration report exceeds 256 MiB"
    );
    let verified = if let Some(expected) = project.get("reportSha256") {
        ensure!(expected == &hash(&bytes), INVALID);
        true
    } else {
        false
    };
    // Skip unrelated adjustment and preset details in large reports.
    let report: Report = serde_json::from_slice(&bytes).context(INVALID)?;
    drop(bytes);
    ensure!(
        report.written
            && project
                .get("reportCatalog")
                .unwrap_or(&project["catalog"])
                .as_str()
                == Some(report.catalog.as_str())
            && report.missing.len() as u64 == count,
        INVALID
    );
    if let Some(paths) = project.get("missing") {
        ensure!(paths == &json!(report.missing), INVALID);
    }
    if let Some(expected) = project.get("missingFingerprint") {
        let mut fingerprint = Sha256::new();
        for p in &report.missing {
            fingerprint.update((p.len() as u64).to_le_bytes());
            fingerprint.update(p.as_bytes());
        }
        ensure!(
            expected == &format!("{:x}", fingerprint.finalize()),
            INVALID
        );
    }
    ensure!(
        record::read(&info)? == project,
        "The project changed. Reopen the report."
    );
    if !verified {
        // Older reports have no reliable drive association. Do not offer
        // a mapping based on an inferred path or unverified root ID.
        return Ok(
            json!({"missing":report.missing,"missingRootIds":[],"roots":{},"verified":false}),
        );
    }
    ensure!(
        report.missing_root_ids.len() == report.missing.len()
            && report
                .missing_root_ids
                .iter()
                .all(|id| report.roots.contains_key(id)),
        INVALID
    );
    Ok(
        json!({"missing":report.missing,"missingRootIds":report.missing_root_ids,"roots":report.roots,"verified":true}),
    )
}
