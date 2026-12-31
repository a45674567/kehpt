#![cfg(any(target_os = "linux", target_os = "macos"))]

use anyhow::Result;
use oml_rust::List;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const META: &str = "ro-crate-metadata.json";
const PROFILE: &str = "open-media-list.html";
const EXT: &str = "oml:x-org.example.oml03-edit";

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../standards/open-media-list/examples")
        .join(name)
}
fn run(source: &Path, target: &Path, version: Option<&str>, ok: bool) -> Result<Value> {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_oml-convert"));
    cli.env_clear()
        .env("PATH", "")
        .args([
            "legacy",
            if version.is_some() {
                "export"
            } else {
                "import"
            },
        ])
        .arg(source)
        .arg(target);
    if let Some(v) = version {
        cli.args(["--version", v]);
    }
    let output = cli.output()?;
    assert_eq!(
        output.status.code(),
        Some(i32::from(!ok)),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    if ok {
        Ok(serde_json::from_slice(&output.stdout)?)
    } else {
        assert!(!target.exists());
        let err: Value = serde_json::from_slice(&output.stderr)?;
        assert!(err["error"].is_string());
        Ok(err)
    }
}
fn entity<'a>(doc: &'a mut Value, address: &str) -> &'a mut Value {
    doc["@graph"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|n| n["@id"] == address)
        .unwrap()
}

#[test]
fn both_profiles_keep_files_and_history_but_renew_local_instances() -> Result<()> {
    let source = example("complete/Project.ml");
    let original = fs::read(&source)?;
    let first = List::decode(&original)?;
    for version in ["0.1", "0.2"] {
        let tmp = tempfile::tempdir()?;
        let legacy = tmp.path().join("legacy");
        let dest = tmp.path().join("restored");
        let export = run(&source, &legacy, Some(version), true)?;
        assert_eq!(export["verified"].as_array().unwrap().len(), 9);
        assert_eq!(export["externalUnchecked"].as_array().unwrap().len(), 5);
        assert_eq!(export["retired"].as_array().unwrap().len(), 18);
        assert_eq!(
            export["extendedEdits"].as_array().unwrap().len(),
            if version == "0.1" { 2 } else { 0 }
        );
        assert!(!legacy.join("Project.ml").exists());
        assert_eq!(
            fs::read(legacy.join(PROFILE))?,
            fs::read(example(&format!("../legacy/profiles/{version}.html")))?
        );
        let import = run(&legacy, &dest, None, true)?;
        assert_eq!(import["sourceRevision"], export["revision"]);
        assert_eq!(import["projectId"], export["projectId"]);
        assert_ne!(import["revision"], export["revision"]);
        assert_eq!(import["externalUnchecked"], export["externalUnchecked"]);
        let restored = fs::read(dest.join("Project.ml"))?;
        let last = List::decode(&restored)?;
        for (&key, r) in first.records() {
            let local = r.get("store") == "package"
                || first
                    .records()
                    .get(r.get("copy"))
                    .is_some_and(|c| c.get("store") == "package");
            if local {
                assert!(!last.records().contains_key(key));
            } else if r.kind == "project" {
                assert_eq!(last.records()[key].get("parent"), export["revision"]);
            } else {
                assert_eq!(r, &last.records()[key]);
            }
            if r.kind == "file" {
                let path = r.get("path");
                assert_eq!(
                    fs::read(dest.join(path))?,
                    fs::read(source.parent().unwrap().join(path))?
                );
            }
        }
        for id in export["verified"].as_array().unwrap() {
            assert!(import["retired"].as_array().unwrap().contains(id));
            assert!(!last.records().contains_key(id.as_str().unwrap()));
        }
    }
    Ok(())
}

#[test]
fn partial_edits_and_external_only_media_stay_unverified() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let old = tmp.path().join("old");
    let dest = tmp.path().join("new");
    let a = run(
        &example("partial-offline/Project.ml"),
        &old,
        Some("0.1"),
        true,
    )?;
    let b = run(&old, &dest, None, true)?;
    for report in [a, b] {
        assert_eq!(
            report["externalOnlyFiles"],
            json!(["data/B/C0001.MP4", "data/B/C0001.XML"])
        );
        assert_eq!(
            report["unresolved"],
            json!([
                "Reference 2 is unavailable",
                "data/cut.otio coverage partial"
            ])
        );
        assert_eq!(report["verified"].as_array().unwrap().len(), 1);
    }
    assert!(!dest.join("data/B").exists());
    assert!(dest.join("data/cut.otio").is_file());
    let external = tmp.path().join("external");
    let receipt = run(&example("Single.ml"), &external, Some("0.2"), true)?;
    assert_eq!(receipt["verified"], json!([]));
    assert!(!external.join("data").exists());
    Ok(())
}

#[test]
fn rejects_ambiguous_bindings_and_extensions_before_publishing() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let old = tmp.path().join("old");
    let target = tmp.path().join("out");
    run(&example("complete/Project.ml"), &old, Some("0.1"), true)?;
    let path = old.join(META);
    let raw = fs::read_to_string(&path)?;
    let doc: Value = serde_json::from_str(&raw)?;
    for (key, field, value) in [
        ("./", "hasPart", json!([{"@id":PROFILE}])),
        ("./", "oml:assets", json!([])),
        ("./", "oml:x-org.example.note", json!("one\nsecond")),
        ("./", "oml:previous", json!([doc["@graph"][0]["@id"]])),
        ("data/cut.otio", "oml:role", json!("original")),
        ("data/cut.otio", "localPath", json!("data/../cut.otio")),
        ("data/cut.otio", "contentSize", json!(0)),
        (
            "data/cut.otio",
            "oml:requires",
            json!([{"@id":"data/cut.otio"}]),
        ),
        ("data/cut.otio", "oml:copies", json!([{"@id":"./"}])),
        (
            "data/cut.otio",
            EXT,
            json!(r#"{"discovery":"manual","discovery":"unspecified"}"#),
        ),
        (
            "data/cut.otio",
            EXT,
            json!(r#"{"discovery":"manual","alternative":[]}"#),
        ),
        ("data/cut.otio", EXT, json!(r#"{"discovery":"scan"}"#)),
        ("data/A/C0001.MP4", EXT, json!("misplaced")),
        (PROFILE, "version", json!("0.2")),
        (META, "oml:x-org.example.note", json!("unmappable")),
    ] {
        let mut bad = doc.clone();
        entity(&mut bad, key)[field] = value;
        fs::write(&path, serde_json::to_vec(&bad)?)?;
        run(&old, &target, None, false)?;
    }
    fs::write(
        &path,
        raw.replacen("\"@id\":", "\"@id\":\"overwritten\",\"@id\":", 1),
    )?;
    run(&old, &target, None, false)?;
    let mut extra = doc.clone();
    extra["@graph"].as_array_mut().unwrap().push(json!({
        "@id":"urn:uuid:11111111-1111-4111-8111-111111111111","@type":"oml:Copy",
        "oml:store":"shelf","oml:key":"unowned"
    }));
    fs::write(&path, serde_json::to_vec(&extra)?)?;
    run(&old, &target, None, false)?;
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    Ok(())
}

#[test]
fn missing_or_corrupt_payload_cannot_reuse_a_previous_verification() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let old = tmp.path().join("old");
    let target = tmp.path().join("out");
    run(&example("complete/Project.ml"), &old, Some("0.2"), true)?;
    let file = old.join("data/sound/tone.wav");
    let mut raw = fs::read(&file)?;
    raw[0] ^= 1;
    fs::write(&file, raw)?;
    let err = run(&old, &target, None, false)?;
    assert!(err["error"].as_str().unwrap().contains("MISMATCH"));
    fs::rename(&file, tmp.path().join("missing"))?;
    run(&old, &target, None, false)?;
    assert_eq!(fs::read_dir(tmp.path())?.count(), 2);
    Ok(())
}
