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
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../standards/open-media-list")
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

#[test]
fn photo_preflight_and_selective_recovery_preserve_competing_edits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let shoot = root.join("shoot");
    fs::create_dir_all(shoot.join("A/.greycard"))?;
    fs::create_dir_all(shoot.join("B"))?;
    let wanted = [
        "A/f.CR3",
        "A/f.CR3.gcd",
        "A/.greycard/f.CR3.gcd",
        "A/.greycard/f.CR3.gcd.other",
        "A/f.XMP",
        "A/f.CR3.xmp",
    ];
    let others = [
        "A/f.jpg",
        "A/f.jpg.gcd",
        "B/f.CR3",
        "B/f.CR3.gcd",
        "A/alone.gcd",
    ];
    for name in wanted.into_iter().chain(others) {
        fs::write(shoot.join(name), name)?;
    }
    let package = root.join("package");
    let mut cmd = cli();
    cmd.args(["pack", "inventory"])
        .arg(&shoot)
        .arg(&package)
        .arg("--photo-sidecars");
    let preview = run(cmd.arg("--dry-run"), 0)?;
    assert!(!package.exists());
    assert_eq!(preview["photos"]["unmatched"], json!(["data/A/alone.gcd"]));
    assert_eq!(preview["photos"]["shared"], json!(["data/A/f.XMP"]));
    let notes = json!(["two-greycard-locations", "greycard-other", "multiple-xmp"]);
    assert_eq!(preview["photos"]["groups"][0]["review"], notes);
    let receipt = run(
        cli()
            .args(["pack", "inventory"])
            .arg(&shoot)
            .arg(&package)
            .arg("--photo-sidecars"),
        0,
    )?;
    assert_eq!(preview["inventory"], receipt["inventory"]);
    assert_eq!(preview["photos"], receipt["photos"]);
    let detached = root.join("detached");
    run(
        cli()
            .args(["pack", "detach"])
            .arg(package.join("Project.ml"))
            .arg(&detached),
        0,
    )?;
    let out = root.join("one");
    let result = run(
        cli()
            .arg("recover")
            .arg(detached.join("Project.ml"))
            .args(["--select", "data/A/f.CR3", "--photo-layout", "--store"])
            .arg(format!("media={}", package.join("data").display()))
            .arg("--out")
            .arg(&out),
        0,
    )?;
    assert_eq!(result["photoLayout"]["review"], notes);
    assert_eq!(result["verified"].as_array().unwrap().len(), wanted.len());
    for name in wanted {
        assert_eq!(fs::read_to_string(out.join("data").join(name))?, name);
    }
    for name in others {
        assert!(!out.join("data").join(name).exists());
    }
    let flat = root.join("flat");
    run(cli().args(["pack", "inventory"]).arg(&shoot).arg(&flat), 0)?;
    let plan = run(
        cli()
            .arg("plan")
            .arg(flat.join("Project.ml"))
            .args(["--select", "data/A/f.CR3"]),
        0,
    )?;
    assert_eq!(plan["files"].as_array().unwrap().len(), 1);
    assert_eq!(plan["files"][0]["role"], "document");
    Ok(())
}

#[test]
fn photo_layout_never_uses_a_source_label_as_an_output_location() -> Result<()> {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir_all(root.join("shoot/.greycard"))?;
    fs::write(root.join("shoot/my cat.NEF"), b"cat")?;
    fs::write(root.join("shoot/.greycard/my cat.NEF.gcd"), b"\0\xffedits")?;
    let summary = run(
        cli()
            .current_dir(root)
            .args(["pack", "inventory", "shoot", "pkg", "--photo-sidecars"]),
        0,
    )?;
    let path = summary["photos"]["groups"][0]["photo"].as_str().unwrap();
    let side = summary["photos"]["groups"][0]["companions"][0]
        .as_str()
        .unwrap();
    let mut recover = cli();
    recover.current_dir(root).args([
        "recover",
        "pkg/Project.ml",
        "--select",
        path,
        "--photo-layout",
        "--out",
    ]);
    run(recover.arg("back"), 0)?;
    let name = path.strip_prefix("data/_mapped/").unwrap();
    assert_eq!(
        fs::read(root.join(format!("back/data/_mapped/.greycard/{name}.gcd")))?,
        b"\0\xffedits"
    );
    let list = root.join("pkg/Project.ml");
    let raw = fs::read_to_string(&list)?;
    let body = raw.rsplit_once("seal\t").unwrap().0.replace(
        "sourcePath\t.greycard/my cat.NEF.gcd",
        "sourcePath\t../../elsewhere.gcd",
    );
    fs::write(
        &list,
        format!("{body}seal\t{:x}\n", Sha256::digest(body.as_bytes())),
    )?;
    let mut attempt = cli();
    attempt.current_dir(root).args([
        "recover",
        "pkg/Project.ml",
        "--select",
        path,
        "--photo-layout",
        "--out",
        "failed",
    ]);
    let error = run(&mut attempt, 1)?;
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("unrelated sidecar")
    );
    assert!(!root.join("failed").exists());
    fs::write(&list, raw)?;
    fs::write(root.join("pkg").join(side), b"broken!")?;
    let error = run(&mut attempt, 1)?;
    assert!(error["error"].as_str().unwrap().contains("MISMATCH"));
    assert!(!root.join("failed").exists());
    Ok(())
}

#[test]
fn photo_layout_refuses_colliding_xmp_names() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir(root.join("src"))?;
    for name in ["A.jpg", "A.xmp", "A.XMP"] {
        fs::write(root.join("src").join(name), name)?;
    }
    if fs::read_dir(root.join("src"))?.count() != 3 {
        return Ok(());
    }
    run(
        cli()
            .current_dir(root)
            .args(["pack", "inventory", "src", "pkg", "--photo-sidecars"]),
        0,
    )?;
    let error = run(
        cli().current_dir(root).args([
            "recover",
            "pkg/Project.ml",
            "--select",
            "data/A.jpg",
            "--photo-layout",
            "--out",
            "fail",
        ]),
        1,
    )?;
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("conflicting sidecar")
    );
    assert!(!root.join("fail").exists());
    Ok(())
}
