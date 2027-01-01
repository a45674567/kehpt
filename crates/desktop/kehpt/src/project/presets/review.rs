//! Use the same conversion for the pre-copy review and the Develop list.
//! Keep source paths, values, profile bytes and parser diagnostics out of
//! the portable review. Labels and filenames may still be private.
use super::*;

#[derive(Default)]
pub(in crate::project) struct Review {
    items: Vec<Value>,
    available: Vec<Value>,
    seen: BTreeSet<String>,
    warnings: Vec<String>,
    failed_folders: usize,
}

fn order(v: &Value) -> (&str, &str, &str) {
    (text(&v["group"]), text(&v["name"]), text(&v["filename"]))
}

fn decode(data: &str, name: &mut String, group: &mut String) -> Result<Value> {
    if is_xml(data) {
        let doc = xmp::document(data)?;
        xmp::preset_labels(&doc, name, group);
        preset::from_document(&doc, None, Mode::Report)
    } else {
        let (result, label) = legacy::parse(data, None, Mode::Report)?;
        if let Some(title) = label {
            *name = title;
        }
        Ok(result)
    }
}

const LIMIT: usize = 512 * 1024;
impl Review {
    pub(in crate::project) fn inspect(
        &mut self,
        path: &Path,
        display: &Path,
        expected: Option<&str>,
    ) -> Result<()> {
        let profile = match photo::ext(path).as_str() {
            "xmp" | "lrtemplate" => false,
            "dcp" | "icc" | "icm" | "cube" => true,
            _ => return Ok(()),
        };
        let mut name = display
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut group = display
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if group.len() == 64 && group.bytes().all(|b| b.is_ascii_hexdigit()) {
            group = if profile { "Profiles" } else { "User Presets" }.into();
        }
        let filename = display.file_name().unwrap_or_default().to_string_lossy();
        let mut row = json!({"filename":filename,"mapped":[],"skipped":[]});
        let mut converted = json!({});
        let mut data = vec![];
        let status = if profile {
            "profile"
        } else if fs::File::open(path)
            .and_then(|file| file.take((LIMIT + 1) as u64).read_to_end(&mut data))
            .is_err()
        {
            "unreadable"
        } else if data.len() > LIMIT {
            "oversized"
        } else {
            let digest = hash(&data);
            ensure!(
                expected.is_none_or(|v| v == digest),
                "Preset changed during review. Check the migration again."
            );
            match std::str::from_utf8(&data)
                .ok()
                .map(|s| decode(s, &mut name, &mut group))
            {
                None => "unreadable",
                Some(Err(_)) => "invalid",
                Some(Ok(result)) => {
                    let fields = result["changes"]
                        .as_object()
                        .context("Expected preset adjustments")?;
                    row["skipped"] = result["skipped"].clone();
                    if fields.is_empty() {
                        "unsupported"
                    } else {
                        row["mapped"] = json!(fields.keys().collect::<Vec<_>>());
                        if !self.seen.insert(digest) {
                            "duplicate"
                        } else {
                            apply_result(&mut converted, Ok(result));
                            if row["skipped"].as_array().is_some_and(Vec::is_empty) {
                                "available"
                            } else {
                                "partial"
                            }
                        }
                    }
                }
            }
        };
        match status {
            "available" | "partial" => {
                converted["filename"] = json!(filename);
                converted["name"] = json!(name);
                converted["group"] = json!(group);
                self.available.push(converted);
            }
            "profile" | "duplicate" => (),
            "oversized" => self
                .warnings
                .push(format!("Large preset skipped: {filename}")),
            "unreadable" => self.warnings.push(format!("Unreadable preset: {filename}")),
            _ => self.warnings.push(format!("Preset needs review: {name}")),
        }
        row["status"] = json!(status);
        row["name"] = json!(name);
        row["group"] = json!(group);
        self.items.push(row);
        Ok(())
    }

    pub(in crate::project) fn finish(mut self) -> (Vec<Value>, Value) {
        self.items.sort_by(|a, b| order(a).cmp(&order(b)));
        self.available.sort_by(|a, b| order(a).cmp(&order(b)));
        let mut counts = std::collections::BTreeMap::<&str, usize>::new();
        for item in &self.items {
            *counts.entry(text(&item["status"])).or_default() += 1;
        }
        let mut report = json!({"format":"kehpt.preset-review/1","counts":counts,"failedFolders":self.failed_folders});
        report["items"] = Value::Array(self.items);
        (self.available, report)
    }
}

pub(in crate::project) fn library(
    dir: &Path,
    warnings: &mut Vec<String>,
) -> Result<(Vec<Value>, Value)> {
    let profiles = within(dir, &dir.join(".kehpt/profiles"))?;
    let mut folders = vec![within(dir, &dir.join(".kehpt/presets"))?, profiles.clone()];
    // Migrated projects travel with the versions chosen during copy.
    if !dir.join(".kehpt/project.json").is_file() {
        folders.extend(locations(None)?);
    }
    let mut review = Review::default();
    for folder in folders.into_iter().filter(|p| p.is_dir()) {
        match walk(&folder) {
            Ok(files) => {
                for path in files {
                    // A profile's companion metadata must never become an
                    // executable choice in the Develop preset list.
                    if folder == profiles
                        && matches!(photo::ext(&path).as_str(), "xmp" | "lrtemplate")
                    {
                        continue;
                    }
                    review.inspect(&path, &path, None)?;
                }
            }
            Err(err) => {
                review.failed_folders += 1;
                warnings.push(format!(
                    "Cannot read presets in {}: {err}",
                    folder.display()
                ));
            }
        }
    }
    warnings.append(&mut review.warnings);
    Ok(review.finish())
}
