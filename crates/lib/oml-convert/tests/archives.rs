#![cfg(any(target_os = "linux", target_os = "macos"))]

use anyhow::Result;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

const BINARY: &str = env!("CARGO_BIN_EXE_oml-convert");
const KIT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../standards/open-media-list"
);
fn source() -> PathBuf {
    Path::new(KIT).join("examples/complete/Project.ml")
}

fn run(args: &[&str], paths: &[&Path], flags: &[&str], ok: bool) -> Result<Value> {
    let result = Command::new(BINARY)
        .env_clear()
        .env("PATH", "")
        .args(args)
        .args(paths)
        .args(flags)
        .output()?;
    assert_eq!(
        result.status.code(),
        Some(i32::from(!ok)),
        "{:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    if ok {
        Ok(serde_json::from_slice(&result.stdout)?)
    } else {
        let message: Value = serde_json::from_slice(&result.stderr)?;
        assert!(message["error"].is_string());
        Ok(message)
    }
}

#[test]
fn offline_reports_match_independently_recorded_results() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    for kind in ["bagit", "rocrate"] {
        let expected: Value = serde_json::from_slice(&fs::read(
            Path::new(KIT).join(format!("report/sdk-{kind}.json")),
        )?)?;
        let mut flags = vec![
            "--budget",
            "337560",
            "--work",
            scratch.path().to_str().unwrap(),
        ];
        if kind == "rocrate" {
            flags.push("--allow-loss");
        }
        let result = run(&[kind, "round-trip"], &[&source()], &flags, true)?;
        assert_eq!(result, expected);
        assert_eq!(fs::read_dir(scratch.path())?.count(), 0);
    }
    Ok(())
}

#[test]
fn declaration_only_and_explicit_budget_before_transfer() -> Result<()> {
    let sandbox = tempfile::tempdir()?;
    let list = sandbox.path().join("Project.ml");
    fs::copy(source(), &list)?;
    for kind in ["bagit", "rocrate"] {
        let plan = run(&[kind, "plan"], &[&list], &[], true)?;
        assert_eq!(plan["temporaryPayloadBytes"], "337560");
        assert_eq!(plan["mediaChecked"], false);
        let err = run(
            &[kind, "round-trip"],
            &[&list],
            &["--budget", "337559", "--allow-loss"],
            false,
        )?;
        assert!(err["error"].as_str().unwrap().contains("BUDGET"));
    }
    let err = run(
        &["rocrate", "round-trip"],
        &[&list],
        &["--budget", "337560"],
        false,
    )?;
    assert!(err["error"].as_str().unwrap().contains("--allow-loss"));
    let target = sandbox.path().join("nested");
    run(&["bagit", "export"], &[&list, &target], &[], false)?;
    assert!(!target.exists());
    assert_eq!(fs::read_dir(sandbox.path())?.count(), 1);
    Ok(())
}

#[test]
fn malformed_crate_never_publishes_or_follows_directory_links() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("crate");
    let output = tmp.path().join("out");
    let flags = ["--allow-loss"];
    run(&["rocrate", "export"], &[&source(), &dir], &flags, true)?;
    let meta = dir.join("ro-crate-metadata.json");
    let raw = fs::read_to_string(&meta)?;
    let doc: Value = serde_json::from_str(&raw)?;
    let reject = || -> Result<()> {
        run(&["rocrate", "import"], &[&dir, &output], &flags, false)?;
        assert!(!output.exists());
        Ok(())
    };
    for (k, v) in [
        ("identifier", Value::Null),
        ("contentSize", json!(true)),
        ("name", json!("one\nx-org.example.note\tanother")),
        ("encodingFormat", Value::Null),
    ] {
        let mut mutated = doc.clone();
        mutated["@graph"][2][k] = v;
        fs::write(&meta, serde_json::to_vec(&mutated)?)?;
        reject()?;
    }
    let mut mutated = doc.clone();
    mutated["@graph"][1]["hasPart"][0] = json!([doc["@graph"][2]["@id"]]);
    fs::write(&meta, serde_json::to_vec(&mutated)?)?;
    reject()?;
    fs::write(
        &meta,
        raw.replacen("\"sha256\":", "\"sha256\":\"duplicate\",\"sha256\":", 1),
    )?;
    reject()?;
    fs::write(&meta, raw)?;
    fs::rename(dir.join("data"), tmp.path().join("bytes"))?;
    symlink(tmp.path().join("bytes"), dir.join("data"))?;
    reject()?;
    Ok(())
}

fn replace_tag(bag: &Path, tag: &str, bytes: &[u8]) -> Result<()> {
    let path = bag.join(tag);
    let tags = bag.join("tagmanifest-sha256.txt");
    let old = format!("{:x}", Sha256::digest(fs::read(&path)?));
    let new = format!("{:x}", Sha256::digest(bytes));
    fs::write(&path, bytes)?;
    fs::write(&tags, fs::read_to_string(&tags)?.replace(&old, &new))?;
    Ok(())
}

#[test]
fn matching_tag_hash_does_not_override_oxum_or_native_sha512() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let bag = tmp.path().join("bag");
    let out = tmp.path().join("out");
    run(&["bagit", "export"], &[&source(), &bag], &[], true)?;
    let info = fs::read(bag.join("bag-info.txt"))?;
    replace_tag(&bag, "bag-info.txt", b"Payload-Oxum: 0.9\n")?;
    let err = run(&["bagit", "import"], &[&bag, &out], &[], false)?;
    assert!(err["error"].as_str().unwrap().contains("Oxum"));
    replace_tag(&bag, "bag-info.txt", &info)?;
    let mut bytes = fs::read(source())?;
    bytes.truncate(bytes.len() - 70);
    let i = bytes.windows(7).position(|w| w == b"sha512\t").unwrap() + 7;
    bytes[i] = if bytes[i] == b'a' { b'b' } else { b'a' };
    bytes.extend(format!("seal\t{:x}\n", Sha256::digest(&bytes)).as_bytes());
    replace_tag(&bag, "Source.ml", &bytes)?;
    let err = run(&["bagit", "import"], &[&bag, &out], &[], false)?;
    assert!(err["error"].as_str().unwrap().contains("SHA-512"));
    assert!(!out.exists());
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    Ok(())
}

#[test]
fn older_frames_keep_exact_tags_and_return_an_oml_05_child() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let input = tmp.path().join("input");
    fs::create_dir(&input)?;
    let bag = tmp.path().join("bag");
    let project = tmp.path().join("recovered");
    let digest = format!("{:x}", Sha256::digest(b"sample"));
    fs::write(
        input.join("bagit.txt"),
        "BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n",
    )?;
    fs::create_dir(input.join("data"))?;
    fs::write(input.join("data/file"), b"sample")?;
    fs::write(
        input.join("manifest-sha256.txt"),
        format!("{digest}  data/file\n"),
    )?;
    run(&["bagit", "import"], &[&input, &project], &[], true)?;
    let path = project.join("Project.ml");
    for version in ["0.3", "0.4"] {
        let body = fs::read_to_string(&path)?;
        let (_, data) = body.split_once('\n').unwrap();
        let body = format!("Open Media List {version}\n{}", &data[..data.len() - 70]);
        let framed = format!("{body}seal\t{:x}\n", Sha256::digest(body.as_bytes()));
        fs::write(&path, &framed)?;
        let archive = bag.with_extension(version);
        run(&["bagit", "export"], &[&path, &archive], &[], true)?;
        assert_eq!(fs::read_to_string(archive.join("Source.ml"))?, framed);
        let restored = tmp.path().join(version);
        run(&["bagit", "import"], &[&archive, &restored], &[], true)?;
        assert!(
            fs::read_to_string(restored.join("Project.ml"))?.starts_with("Open Media List 0.5\n")
        );
    }
    Ok(())
}

#[test]
fn mhl_requires_consent_and_preserves_only_payloads() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let target = tmp.path().join("exchange");
    let flags = ["--allow-loss"];
    let plan = run(&["mhl", "plan"], &[&source()], &[], true)?;
    assert_eq!(plan["requiresLossAcceptance"], true);
    for action in ["export", "import"] {
        let error = run(&["mhl", action], &[&source(), &target], &[], false)?;
        assert!(error["error"].as_str().unwrap().contains("--allow-loss"));
        assert!(!target.exists());
    }
    let receipt = run(
        &["mhl", "round-trip"],
        &[&source()],
        &["--allow-loss", "--budget", "337560"],
        true,
    )?;
    assert_eq!(receipt["samePayload"], true);
    assert_eq!(receipt["retained"], json!({}));
    assert!(
        receipt["projectFieldsChanged"]
            .as_array()
            .unwrap()
            .contains(&json!("id"))
    );
    assert_eq!(receipt["removed"]["fileIds"], 9);
    assert_eq!(receipt["added"]["sha512"], 9);
    let exported = run(&["mhl", "export"], &[&source(), &target], &flags, true)?;
    assert_eq!(exported["verifiedFiles"], 9);
    let data = target.join("data");
    let restored = tmp.path().join("restored");
    run(&["mhl", "import"], &[&data, &restored], &flags, true)?;
    let bytes = fs::read(restored.join("Project.ml"))?;
    let list = oml_rust::List::decode(&bytes)?;
    for r in list.records().values().filter(|r| r.kind == "file") {
        assert_eq!(r.get("role"), "document");
        assert_eq!(r.get("mime"), "application/octet-stream");
        assert_eq!(r.get("sha512").len(), 128);
        assert_eq!(
            fs::read(restored.join(r.get("path")))?,
            fs::read(source().parent().unwrap().join(r.get("path")))?
        );
    }
    Ok(())
}

#[test]
fn mhl_enforces_chain_and_exact_inventory_before_publication() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let target = tmp.path().join("exchange");
    let out = tmp.path().join("result");
    let data = target.join("data");
    let flags = ["--allow-loss"];
    run(&["mhl", "export"], &[&source(), &target], &flags, true)?;
    let reject = || -> Result<()> {
        run(&["mhl", "import"], &[&data, &out], &flags, false)?;
        assert!(!out.exists());
        Ok(())
    };
    let chain = data.join("ascmhl/ascmhl_chain.xml");
    let raw = fs::read_to_string(&chain)?;
    for changed in [
        raw.replace("sequencenr=\"1\"", "sequencenr=\"2\""),
        raw.replace("0001_data_", "0001_../other_"),
        raw.replace("<c4>c4", "<c4>c3"),
        raw.replace("urn:ASC:", "urn:Other:"),
        raw.replace("<path>", "<path extra=\"attribute\">"),
        raw.replace("<path>", "<path>&amp;"),
        raw.replace("<path>", "<!-- comment --><path>"),
        raw.replace("<path>", "<?unexpected?><path>"),
    ] {
        assert_ne!(raw, changed);
        fs::write(&chain, changed)?;
        reject()?;
    }
    fs::write(&chain, raw)?;
    for bad in ["A/empty", "A/ASCMHL", "ascmhl/more"] {
        fs::create_dir(data.join(bad))?;
        reject()?;
        fs::remove_dir(data.join(bad))?;
    }
    let alias = tmp.path().join("alias");
    symlink(&data, &alias)?;
    run(&["mhl", "import"], &[&alias.join(""), &out], &flags, false)?;
    fs::hard_link(data.join("cut.otio"), tmp.path().join("other"))?;
    reject()?;
    assert!(!out.exists());
    Ok(())
}

#[test]
fn native_version_changes_are_lossless_and_keep_the_package_binding() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let list = tmp.path().join("input.ml");
    let sub = tmp.path().join("other");
    fs::create_dir(&sub)?;
    fs::copy(source(), &list)?;
    let wrong = sub.join("moved.ml");
    let err = run(&["reframe"], &[&list, &wrong], &[], false)?;
    assert!(err["error"].as_str().unwrap().contains("PACKAGE"));
    assert!(!wrong.exists());
    let original = fs::read(&list)?;
    let mut input = list.clone();
    for version in ["0.3", "0.4", "0.5"] {
        let path = tmp.path().join(format!("{version}.ml"));
        let report = run(
            &["reframe"],
            &[&input, &path],
            &["--version", version],
            true,
        )?;
        assert_eq!(report["packageCopies"], 9);
        assert_eq!(report["recordBytesUnchanged"], true);
        assert_eq!(report["media"], "unchecked");
        let saved = fs::read(&path)?;
        assert!(saved.starts_with(format!("Open Media List {version}\n").as_bytes()));
        assert_eq!(
            &saved[20..saved.len() - 70],
            &original[20..original.len() - 70]
        );
        input = path;
    }
    assert_eq!(fs::read(input)?, original);
    assert!(!tmp.path().join("data").exists());
    Ok(())
}

#[test]
fn reframe_rejects_corruption_links_and_existing_files() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let list = dir.join("input.ml");
    fs::copy(Path::new(KIT).join("examples/Single.ml"), &list)?;
    let alias = dir.join("alias");
    let out = dir.join("out.ml");
    symlink(&list, &alias)?;
    run(&["reframe"], &[&alias, &out], &[], false)?;
    assert!(!out.exists());
    fs::write(&out, b"keep")?;
    run(&["reframe"], &[&list, &out], &[], false)?;
    assert_eq!(fs::read(&out)?, b"keep");
    let dangling = dir.join("dangling");
    symlink(dir.join("missing"), &dangling)?;
    run(&["reframe"], &[&list, &dangling], &[], false)?;
    assert!(dangling.is_symlink());
    let mut bad = fs::read(&list)?;
    bad[19] = b'!';
    fs::write(&list, bad)?;
    run(&["reframe"], &[&list, &dir.join("rejected")], &[], false)?;
    assert!(!dir.join("rejected").exists());
    Ok(())
}
