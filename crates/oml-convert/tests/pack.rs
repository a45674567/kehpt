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

fn kit() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../standards/open-media-list")
}
fn cli() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_oml-convert"));
    cmd.env_clear().env("PATH", "");
    cmd
}
fn run(cmd: &mut Command, code: i32) -> Result<Value> {
    let result = cmd.output()?;
    assert_eq!(
        result.status.code(),
        Some(code),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    if code == 1 {
        assert_eq!(result.stdout, b"");
        let failure: Value = serde_json::from_slice(&result.stderr)?;
        assert!(failure["error"].is_string());
        assert!(failure.get("output").is_none());
        return Ok(failure);
    }
    assert_eq!(result.stderr, b"");
    Ok(serde_json::from_slice(&result.stdout)?)
}

#[test]
fn portable_manifest_cases_match_the_published_plans() -> Result<()> {
    let root = kit().join("conformance");
    let cases: Value = serde_json::from_slice(&fs::read(root.join("cases.json"))?)?;
    let mut counts = (0, 0);
    for case in cases["cases"].as_array().unwrap() {
        let input = root.join(case["file"].as_str().unwrap());
        assert!(input.is_file());
        if case["valid"] == false {
            run(cli().arg("validate").arg(input), 1)?;
            counts.1 += 1;
            continue;
        }
        let verdict = run(cli().arg("validate").arg(&input), 0)?;
        assert_eq!(verdict["bytes"], "unchecked");
        let mut plan = cli();
        plan.arg("plan").arg(input);
        if let Some(name) = case["select"].as_str() {
            plan.args(["--select", name]);
        }
        let receipt = run(
            &mut plan,
            if case["plan"]["declaredCoverageComplete"] == true {
                0
            } else {
                2
            },
        )?;
        for (key, expected) in case["plan"].as_object().unwrap() {
            assert_eq!(&receipt[key], expected, "{}: {key}", case["id"]);
        }
        counts.0 += 1;
    }
    assert_eq!(counts, (16, 69));
    Ok(())
}

#[test]
fn offline_child_rebuild_and_direct_recovery_have_distinct_scope() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let input = kit().join("examples/complete/Project.ml");
    let raw = fs::read(&input)?;
    let parent = List::decode(&raw)?;
    let offline = tmp.path().join("offline");
    let result = run(cli().args(["pack", "detach"]).arg(&input).arg(&offline), 0)?;
    assert_eq!(result["storedChecks"].as_array().unwrap().len(), 9);
    assert_eq!(result["retired"].as_array().unwrap().len(), 18);
    assert_eq!(fs::read_dir(&offline)?.count(), 1);
    let detached = offline.join("Project.ml");
    let binding = format!("media={}", input.parent().unwrap().join("data").display());
    let missing = run(cli().arg("verify").arg(&detached), 2)?;
    assert_eq!(missing["notChecked"].as_array().unwrap().len(), 9);
    let out = tmp.path().join("out");
    let report = run(
        cli()
            .arg("recover")
            .arg(&detached)
            .arg("--out")
            .arg(&out)
            .args([
                "--select",
                "data/cut.otio",
                "--audit",
                "--paired-xml",
                "--store",
                &binding,
            ]),
        0,
    )?;
    assert_eq!(report["audit"]["ok"], true);
    assert_eq!(
        report["selected"],
        json!([
            "data/B/C0001.MP4",
            "data/B/C0001.XML",
            "data/cut.otio",
            "data/sound/tone.wav"
        ])
    );
    assert!(!out.join("data/A").exists());
    let full = tmp.path().join("full");
    let receipt = run(
        cli()
            .args(["pack", "embed"])
            .arg(&detached)
            .arg(&full)
            .args(["--store", &binding]),
        0,
    )?;
    assert_eq!(receipt["sourceRevision"], result["revision"]);
    assert_eq!(receipt["retired"], json!([]));
    let file = full.join("Project.ml");
    run(
        cli()
            .arg("validate")
            .arg(&file)
            .arg("--parent")
            .arg(&detached),
        0,
    )?;
    let rebuilt = fs::read(file)?;
    let child = List::decode(&rebuilt)?;
    for (&key, record) in parent.records() {
        if record.kind == "file" {
            assert_eq!(record, &child.records()[key]);
            let path = record.get("path");
            assert_eq!(
                fs::read(input.parent().unwrap().join(path))?,
                fs::read(full.join(path))?
            );
        }
        if record.get("store") == "package" {
            assert!(!child.records().contains_key(key));
        }
    }
    assert_eq!(raw, fs::read(input)?);
    Ok(())
}

#[test]
fn unsafe_inventory_names_and_existing_destinations_are_never_published() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("input");
    fs::create_dir(&root)?;
    let output = temp.path().join("out");
    let mut cmd = cli();
    cmd.args(["pack", "inventory"]).arg(&root).arg(&output);
    run(&mut cmd, 1)?;
    let regular = root.join("正常.mov");
    fs::write(&regular, b"data")?;
    let linked = root.join("hard");
    fs::hard_link(&regular, &linked)?;
    run(&mut cmd, 1)?;
    fs::remove_file(&linked)?;
    symlink(temp.path(), &linked)?;
    run(&mut cmd, 1)?;
    fs::remove_file(&linked)?;
    let bad = root.join("bad\nname.wav");
    fs::write(&bad, b"bad")?;
    run(&mut cmd, 1)?;
    fs::remove_file(&bad)?;
    assert!(!output.exists());
    run(
        cli()
            .args(["pack", "inventory"])
            .arg(&root)
            .arg(root.join("inside")),
        1,
    )?;
    let receipt = run(&mut cmd, 0)?;
    assert_eq!(receipt["mappedNames"], 1);
    let manifest = output.join("Project.ml");
    let encoded = fs::read(&manifest)?;
    run(&mut cmd, 1)?;
    assert_eq!(fs::read(&manifest)?, encoded);
    let actual = List::decode(&encoded)?;
    let file = actual
        .records()
        .values()
        .find(|r| r.kind == "file")
        .unwrap();
    assert_eq!(file.get("sourcePath"), "正常.mov");
    assert_eq!(fs::read(output.join(file.get("path")))?, b"data");
    Ok(())
}

#[test]
fn partial_inputs_and_store_collisions_fail_before_publication() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let output = temp.path().join("out");
    let root = kit().join("examples");
    let partial = root.join("partial-offline/Project.ml");
    let report = run(cli().args(["pack", "embed"]).arg(&partial).arg(&output), 1)?;
    assert_ne!(report["unresolved"], json!([]));
    run(cli().args(["pack", "detach"]).arg(&partial).arg(&output), 1)?;
    for binding in ["invalid", "package=here", "INVALID=here", "a="] {
        run(
            cli()
                .args(["pack", "embed"])
                .arg(root.join("Single.ml"))
                .arg(&output)
                .args(["--store", binding]),
            1,
        )?;
    }
    let list = root.join("Single.ml");
    run(
        cli().args(["pack", "embed"]).arg(list).arg(&output).args([
            "--store",
            "shelf=here",
            "--store",
            "shelf=there",
        ]),
        1,
    )?;
    assert_eq!(fs::read_dir(temp.path())?.count(), 0);
    Ok(())
}
