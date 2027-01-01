use super::*;
use crate::preset::{self, xmp, Mode};
use crop::adobe::{Frame, Source};
use std::collections::BTreeSet;
mod legacy;
pub fn discover() -> Result<Value> {
    let base = home()?.parent().unwrap().to_owned();
    let mut catalogs = BTreeSet::new();
    for folder in ["Pictures", "Documents/Lightroom", "Lightroom"] {
        let dir = base.join(folder);
        if !dir.is_dir() {
            continue;
        }
        for file in walk_files(walkdir::WalkDir::new(dir).max_depth(4)).flatten() {
            if photo::ext(&file) == "lrcat" {
                catalogs.insert(file);
            }
        }
    }
    Ok(json!({"catalogs":catalogs,"presets":locations(None)?}))
}
pub fn locations(catalog: Option<&Path>) -> Result<Vec<PathBuf>> {
    let home = home()?.parent().unwrap().to_owned();
    let mut locations = vec![
        home.join("Library/Application Support/Adobe"),
        home.join("AppData/Roaming/Adobe"),
    ];
    if let Some(p) = std::env::var_os("APPDATA") {
        locations.push(PathBuf::from(p).join("Adobe"))
    }
    let mut roots = vec![];
    for base in locations {
        for suffix in [
            "CameraRaw/Settings",
            "Lightroom/Develop Presets",
            "CameraRaw/CameraProfiles",
        ] {
            roots.push(base.join(suffix));
        }
    }
    if let Some(dir) = catalog.and_then(Path::parent) {
        for suffix in [
            "Lightroom Settings/Settings",
            "Lightroom Settings/Develop Presets",
        ] {
            roots.push(dir.join(suffix))
        }
    }
    roots.retain(|p| p.is_dir() && !p.is_symlink());
    roots.sort();
    roots.dedup();
    Ok(roots)
}
pub fn companion(path: &Path) -> Option<PathBuf> {
    [
        path.with_file_name(format!("{}.xmp", file_name(path).ok()?)),
        path.with_file_name(format!("{}.XMP", file_name(path).ok()?)),
        path.with_extension("xmp"),
        path.with_extension("XMP"),
    ]
    .into_iter()
    .find(|f| f.is_file() && !f.is_symlink())
}

fn is_xml(data: &str) -> bool {
    data.trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('<')
}

fn translate(data: &str, frame: Option<Frame<'_>>) -> Result<Value> {
    if is_xml(data) {
        preset::read_xmp(data, frame, Mode::Import)
    } else {
        legacy::translate(data, frame).map(|(adjustments, _)| adjustments)
    }
}
pub fn apply(v: &mut Value, data: &str, frame: Option<Frame<'_>>) {
    if data.trim().is_empty() && frame.is_none() {
        return;
    }
    apply_result(v, translate(data, frame));
}
fn apply_result(v: &mut Value, result: Result<Value>) {
    match result {
        Ok(result) => {
            if result["changes"] == json!({}) {
                if result["skipped"].as_array().is_some_and(Vec::is_empty) {
                    return;
                }
                v["status"] = json!("Untranslated");
                v["skipped"] = result["skipped"].clone();
                return;
            }
            v["settings"] = result["changes"].clone();
            v["status"] = json!(if result["skipped"].as_array().is_none_or(Vec::is_empty) {
                "Approximated"
            } else {
                "Partially converted"
            });
            v["skipped"] = result["skipped"].clone();
        }
        Err(e) => {
            v["status"] = json!("Untranslated");
            v["skipped"] = json!([e.to_string()]);
        }
    }
}
pub fn apply_xmp(v: &mut Value, path: &Path, original: &Path) {
    if !path.metadata().is_ok_and(|m| m.len() <= 512 * 1024) {
        v["status"] = json!("Untranslated");
        return;
    }
    let Ok(data) = fs::read_to_string(path) else {
        v["status"] = json!("Untranslated");
        return;
    };
    // An unrelated text file with an XMP extension must not turn an
    // otherwise untouched photo into a different version after a move.
    if !is_xml(&data) {
        return;
    }
    match xmp::document(&data) {
        Ok(doc) => {
            let source = Source::new(original);
            let frame = source.frame(&Value::Null);
            apply_result(v, preset::from_document(&doc, Some(frame), Mode::Import));
            xmp::metadata(&doc, v);
        }
        Err(error) => apply_result(v, Err(error)),
    }
}
mod review;
pub(super) use review::{library, Review};

pub fn install(dir: &Path, files: Vec<PathBuf>) -> Result<Value> {
    let mut targets = Vec::new();
    for p in files {
        ensure!(
            matches!(photo::ext(&p).as_str(), "xmp" | "lrtemplate")
                && p.is_file()
                && !p.is_symlink(),
            "Choose a Lightroom XMP or lrtemplate file"
        );
        ensure!(p.metadata()?.len() <= 512 * 1024, "Preset exceeds 512 KiB");
        let data = fs::read_to_string(&p)?;
        translate(&data, None).with_context(|| format!("Cannot apply {}", p.display()))?;
        let h = hash(data.as_bytes());
        let target = dir
            .join(".kehpt/presets")
            .join(&h)
            .join("Imported")
            .join(file_name(&p)?);
        targets.push((p, target, h));
    }
    let _guard = lock(dir)?;
    for (source, dest, h) in targets {
        copy_verified(&source, &within(dir, &dest)?, &h)?;
    }
    let mut warnings = vec![];
    let (presets, review) = library(dir, &mut warnings)?;
    Ok(json!({"presets":presets,"presetReview":review,"warnings":warnings}))
}
