//! Validate each document and version identity, including all saved history.
//! A folder scan can see the same settings thousands of times. Remember
//! successful checks only until this scan ends. Never cache file contents,
//! source checks or a decision to trust a particular version.
use super::*;

#[derive(Default)]
pub(super) struct ScanChecks {
    passed: std::collections::HashSet<Vec<u8>>,
}

impl ScanChecks {
    pub(super) fn read(&mut self, path: &Path) -> Result<Value> {
        let doc = read_json(path, 16 << 20)?;
        check_document(&doc, |value| self.check(value))?;
        Ok(doc)
    }

    fn check(&mut self, value: &Value) -> Result<()> {
        // Exact bytes distinguish integer and floating point fields. Limit
        // retained keys to 1 MiB even on a folder of unique adjustments.
        let mut bytes = [0; 4096];
        let mut remaining = bytes.as_mut_slice();
        if serde_json::to_writer(&mut remaining, value).is_err() {
            return settings(value).map(drop);
        }
        let unused = remaining.len();
        let key = &bytes[..bytes.len() - unused];
        if self.passed.contains(key) {
            return Ok(());
        }
        settings(value)?;
        if self.passed.len() < 256 {
            self.passed.insert(key.to_vec());
        }
        Ok(())
    }
}

pub(super) fn validate_version(v: &Value) -> Result<()> {
    check_version(v, &mut |value| settings(value).map(drop))
}

fn check_version(v: &Value, check: &mut impl FnMut(&Value) -> Result<()>) -> Result<()> {
    check(&v["settings"])?;
    if let Some(items) = v.get("snapshots") {
        for item in items.as_object().context("Invalid snapshots")?.values() {
            check(item)?;
        }
    }
    if let Some(items) = v.get("history") {
        for item in items.as_array().context("Invalid history")? {
            check(&item["settings"])?;
        }
    }
    Ok(())
}

pub(super) fn validate_document(doc: &Value) -> Result<()> {
    check_document(doc, |value| settings(value).map(drop))
}

fn check_document(doc: &Value, mut check: impl FnMut(&Value) -> Result<()>) -> Result<()> {
    ensure!(
        doc["format"] == "kehpt.photo/1"
            && doc["source"].as_str().is_some_and(|s| s.len() == 64)
            && doc["versions"].as_array().is_some_and(|v| !v.is_empty()),
        "Unrecognised photo sidecar"
    );
    let mut ids = std::collections::HashSet::new();
    for v in doc["versions"].as_array().unwrap() {
        ensure!(
            ids.insert(v["id"].as_str().context("Missing version identity")?),
            "Repeated version identity"
        );
        check_version(v, &mut check)?;
    }
    Ok(())
}

#[test]
fn repeated_adjustments_do_not_hide_invalid_versions_or_edits() {
    let mut scan = ScanChecks::default();
    let version = json!({"id":"one","settings":{"exposure":0.5},"history":[{"settings":{"exposure":0.5}}],"snapshots":{"start":{"exposure":0.5}}});
    let doc = json!({"format":"kehpt.photo/1","source":"a".repeat(64),"versions":[version]});
    let check = |cache: &mut ScanChecks, d: &Value| check_document(d, |value| cache.check(value));
    check(&mut scan, &doc).unwrap();
    assert_eq!(scan.passed.len(), 1);
    for path in [
        "/versions/0/settings",
        "/versions/0/history/0/settings",
        "/versions/0/snapshots/start",
    ] {
        let mut broken = doc.clone();
        broken.pointer_mut(path).unwrap()["exposure"] = json!(42);
        for _ in 0..2 {
            assert!(check(&mut scan, &broken).is_err());
        }
    }
    let mut duplicate = doc.clone();
    duplicate["versions"].as_array_mut().unwrap().push(version);
    assert!(check(&mut scan, &duplicate).is_err());
    for k in 0..300 {
        scan.check(&json!({"exposure":k as f64 / 100.})).unwrap();
    }
    assert_eq!(scan.passed.len(), 256);
    assert!(scan.check(&json!({"look":"x".repeat(5000)})).is_err());
    check(&mut scan, &doc).unwrap();
}
