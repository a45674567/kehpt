use super::*;
use crate::preset::Mode;
use crop::adobe::{Frame, Source};
use std::collections::{BTreeMap, BTreeSet};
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

// Lightroom serialises settings as Lua tables. Read flat scalar assignments
// only. Never load an interpreter or evaluate a template.
fn translate(data: &str, frame: Option<Frame<'_>>) -> Result<Value> {
    ensure!(data.len() <= 512 * 1024, "Adjustment data too large");
    if data.trim_start().starts_with('<') {
        return crate::preset::read_xmp(data, frame, Mode::Import);
    }
    let mut fields = BTreeMap::new();
    let mut curves = BTreeMap::new();
    let mut rest = data;
    while let Some((left, right)) = rest.split_once('=') {
        let key = left
            .split(['{', ',', '\n', ';'])
            .next_back()
            .unwrap_or("")
            .trim();
        rest = right.trim_start();
        if !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') || key.is_empty() {
            continue;
        }
        if rest.starts_with('{') {
            if matches!(key, "settings" | "value" | "s") {
                continue;
            }
            let mut depth = 0;
            let mut end = None;
            for (i, c) in rest.char_indices() {
                if c == '{' {
                    depth += 1
                }
                if c == '}' {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
            }
            let close = end.context("Incomplete preset table")?;
            let value = &rest[1..close];
            rest = &rest[close + 1..];
            if matches!(
                key,
                "ToneCurve"
                    | "ToneCurvePV2012"
                    | "ToneCurvePV2012Red"
                    | "ToneCurvePV2012Green"
                    | "ToneCurvePV2012Blue"
            ) {
                let values: Vec<i64> = value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::parse)
                    .collect::<std::result::Result<_, _>>()?;
                ensure!(
                    values.len() <= 512 && values.len().is_multiple_of(2),
                    "Invalid curve"
                );
                ensure!(
                    !fields.contains_key(key)
                        && curves
                            .insert(key, json!(values.as_chunks::<2>().0))
                            .is_none(),
                    "Duplicate adjustment {key}"
                );
            } else {
                ensure!(
                    fields.insert(key, "").is_none(),
                    "Duplicate adjustment {key}"
                );
            }
            continue;
        }
        let i = rest.find([',', '\n', '}', ';']).unwrap_or(rest.len());
        let val = rest[..i].trim().trim_matches(['"', '\'']);
        rest = &rest[i..];
        if matches!(
            key,
            "id" | "internalName" | "title" | "type" | "version" | "uuid" | "value"
        ) {
            continue;
        }
        ensure!(
            !curves.contains_key(key) && fields.insert(key, val).is_none(),
            "Duplicate adjustment {key}"
        );
    }
    crate::preset::translate(data, fields, curves, frame, Mode::Import)
}
pub fn apply(v: &mut Value, data: &str, frame: Option<Frame<'_>>) {
    if data.trim().is_empty() && frame.is_none() {
        return;
    }
    match translate(data, frame) {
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
    if data.contains("camera-raw-settings") || data.contains("http://ns.adobe.com/tiff/1.0/") {
        apply(v, &data, Some(Source::new(original).frame(&Value::Null)));
    }
    if let Ok(doc) = roxmltree::Document::parse(&data) {
        for n in doc.descendants().filter(|n| n.is_element()) {
            for a in n.attributes() {
                match a.name() {
                    "Rating" => {
                        if let Ok(r) = a.value().parse::<i64>() {
                            v["star"] = json!(r.clamp(0, 5));
                            if r < 0 {
                                v["flag"] = json!(-1)
                            }
                        }
                    }
                    "Label" => v["label"] = json!(a.value()),
                    "pick" | "Pick" => {
                        if let Ok(p) = a.value().parse::<i64>() {
                            v["flag"] = json!(p.clamp(-1, 1))
                        }
                    }
                    _ => (),
                }
            }
            if matches!(n.tag_name().name(), "subject" | "hierarchicalSubject") {
                v["keywords"] = json!(n
                    .descendants()
                    .filter(|a| a.tag_name().name() == "li")
                    .filter_map(|a| a.text())
                    .collect::<Vec<_>>());
            }
        }
    }
}
pub fn library(dir: &Path, warnings: &mut Vec<String>) -> Result<Vec<Value>> {
    let mut folders = vec![within(dir, &dir.join(".kehpt/presets"))?];
    // A migrated project travels with the exact preset versions chosen during copy.
    if !dir.join(".kehpt/project.json").is_file() {
        folders.extend(locations(None)?);
    }
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    for folder in folders.into_iter().filter(|p| p.is_dir()) {
        let paths = match walk(&folder) {
            Ok(files) => files,
            Err(err) => {
                warnings.push(format!(
                    "Cannot read presets in {}: {err}",
                    folder.display()
                ));
                continue;
            }
        };
        for path in paths {
            if !matches!(photo::ext(&path).as_str(), "xmp" | "lrtemplate") {
                continue;
            }
            if path.metadata()?.len() > 512 * 1024 {
                warnings.push(format!("Large preset skipped: {}", file_name(&path)?));
                continue;
            }
            let Ok(s) = fs::read_to_string(&path) else {
                warnings.push(format!("Unreadable preset: {}", file_name(&path)?));
                continue;
            };
            if !seen.insert(hash(s.as_bytes())) {
                continue;
            }
            let mut name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut group = path
                .parent()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if group.len() == 64 && group.bytes().all(|b| b.is_ascii_hexdigit()) {
                group = "User Presets".to_owned();
            }
            if let Ok(xml) = roxmltree::Document::parse(&s) {
                for el in xml.descendants().filter(|n| n.is_element()) {
                    let key = el.tag_name().name();
                    if matches!(key, "Name" | "Group") {
                        if let Some(t) = el
                            .descendants()
                            .filter_map(|n| n.text())
                            .map(str::trim)
                            .find(|s| !s.is_empty())
                        {
                            if key == "Name" {
                                name = t.to_owned()
                            } else {
                                group = t.to_owned()
                            }
                        }
                    }
                }
            }
            let mut v = json!({"name":name,"group":group});
            apply(&mut v, &s, None);
            if v["settings"].is_object() {
                out.push(v)
            } else {
                warnings.push(format!("Preset needs review: {name}"))
            }
        }
    }
    out.sort_by(|a, b| {
        (text(&a["group"]), text(&a["name"])).cmp(&(text(&b["group"]), text(&b["name"])))
    });
    Ok(out)
}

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
    Ok(json!({"presets":library(dir,&mut warnings)?,"warnings":warnings}))
}
