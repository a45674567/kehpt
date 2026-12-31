#![cfg(any(target_os = "linux", target_os = "macos"))]

use anyhow::Result;
use oml_rust::List;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

const EDIT: &str = "data/cut.otio";
fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../standards/open-media-list/examples/complete")
}
fn cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_oml-convert"));
    cmd.env_clear().env("PATH", "");
    cmd
}
fn run(cmd: &mut Command, code: i32) -> Result<Value> {
    let p = cmd.output()?;
    assert_eq!(
        p.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&p.stderr)
    );
    Ok(serde_json::from_slice(if p.stdout.is_empty() {
        &p.stderr
    } else {
        &p.stdout
    })?)
}

#[test]
fn discovery_preserves_identity_and_separates_media_from_the_edit() -> Result<()> {
    for ext in ["mlt", "otio"] {
        let tmp = tempfile::tempdir()?;
        let out = tmp.path().join("pair");
        let edit = format!("data/cut.{ext}");
        let file = source().join(&edit);
        let result = run(
            cli()
                .arg("discover")
                .arg(&file)
                .arg(&out)
                .arg("--paired-xml"),
            0,
        )?;
        assert_eq!(result["offlinePlan"]["externalBytes"], "108891");
        assert_eq!(result["verifiedFiles"], 4);
        let first = fs::read(out.join("complete/Project.ml"))?;
        let child = fs::read(out.join("offline/Project.ml"))?;
        let list = List::decode(&first)?;
        let next = List::decode(&child)?;
        let plan = next.plan(Some(&edit))?;
        assert_eq!(plan["selected"], result["offlinePlan"]["selected"]);
        assert_eq!(plan["projectId"], list.plan(None)?["projectId"]);
        for (&id, r) in list.records() {
            match r.kind {
                "file" | "asset" => assert_eq!(&next.records()[id], r),
                "project" => assert_eq!(next.records()[id].get("parent"), r.get("revision")),
                _ => assert!(!next.records().contains_key(id)),
            }
        }
        assert_eq!(fs::read(out.join("offline").join(&edit))?, fs::read(file)?);
        assert!(!out.join("offline/data/B").exists());
        assert!(!out.join("complete/data/A").exists());
        for path in [
            "data/B/C0001.MP4",
            "data/B/C0001.XML",
            "data/sound/tone.wav",
        ] {
            assert_eq!(
                fs::read(out.join("complete").join(path))?,
                fs::read(source().join(path))?
            );
        }
    }
    Ok(())
}

#[test]
fn unsupported_selection_never_falls_back_or_echoes_private_paths() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("src");
    fs::create_dir(&src)?;
    let mut doc: Value = serde_json::from_slice(&fs::read(source().join(EDIT))?)?;
    let tracks = doc["tracks"]["children"].as_array_mut().unwrap();
    tracks.truncate(1);
    let item = &mut tracks[0]["children"][0];
    item["active_media_reference_key"] = json!("unresolved");
    item["media_references"]["DEFAULT_MEDIA"]["target_url"] = json!("local.wav");
    item["media_references"]["OTHER"] =
        json!({"OTIO_SCHEMA":"ExternalReference.1","target_url":"https://private.invalid/b.wav"});
    let cut = src.join("cut.otio");
    fs::write(&cut, serde_json::to_vec(&doc)?)?;
    fs::write(src.join("local.wav"), b"sample")?;
    let out = tmp.path().join("pair");
    let receipt = run(cli().arg("discover").arg(&cut).arg(&out), 2)?;
    assert_eq!(receipt["coverage"], "unknown");
    assert_eq!(receipt["offlinePlan"]["externalBytes"], "0");
    assert_eq!(receipt["unlistedAlternativeIndices"], json!([2]));
    assert!(!receipt.to_string().contains("private.invalid"));
    assert!(out.join("complete/data/local.wav").is_file());
    let raw = fs::read_to_string(out.join("complete/Project.ml"))?;
    assert!(!raw.contains("private.invalid"));
    assert!(!raw.contains("\nrequires\t"));
    assert!(raw.contains("\nalternative\t"));
    Ok(())
}

#[test]
fn parse_errors_and_linked_inputs_do_not_publish() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("input");
    fs::create_dir(&src)?;
    let out = tmp.path().join("out");
    for (name, raw) in [
        ("cut.otio", r#"{"a":1,"\u0061":2}"#),
        ("cut.otio", r#"{"metadata":[1e900]}"#),
        (
            "cut.mlt",
            r#"<!DOCTYPE mlt SYSTEM "file:///private"><mlt/>"#,
        ),
        ("cut.mlt", "<mlt>&#65;</mlt>"),
    ] {
        let edit = src.join(name);
        fs::write(&edit, raw)?;
        let error = run(cli().arg("discover").arg(edit).arg(&out), 1)?;
        assert!(!error.to_string().contains("private"));
        assert!(!out.exists());
    }
    let cut = src.join("cut.otio");
    fs::copy(source().join(EDIT), &cut)?;
    symlink(source().join("data/B"), src.join("B"))?;
    run(cli().arg("discover").arg(&cut).arg(&out), 1)?;
    assert!(!out.exists());
    run(cli().arg("discover").arg(&cut).arg(src.join("nested")), 1)?;
    assert!(!src.join("nested").exists());
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    Ok(())
}

#[test]
fn audit_pins_edit_and_checks_required_files_only() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    for path in [
        EDIT,
        "data/B/C0001.MP4",
        "data/B/C0001.XML",
        "data/sound/tone.wav",
    ] {
        let target = folder.join(path);
        fs::create_dir_all(target.parent().unwrap())?;
        fs::copy(source().join(path), target)?;
    }
    let mut cmd = cli();
    cmd.arg("audit")
        .arg(folder)
        .args(["--select", EDIT, "--paired-xml", "--list"])
        .arg(source().join("Project.ml"));
    assert_eq!(run(&mut cmd, 0)?["ok"], true);
    let mut bytes = fs::read(folder.join(EDIT))?;
    bytes.push(b' ');
    fs::write(folder.join(EDIT), bytes)?;
    assert_eq!(
        run(&mut cmd, 1)?["issues"],
        json!(["Selected edit differs from the list"])
    );
    fs::write(folder.join("data/sound/tone.wav"), b"")?;
    assert_eq!(run(&mut cmd, 1)?["invalid"], json!(["data/sound/tone.wav"]));
    Ok(())
}
