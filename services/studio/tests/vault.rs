#![cfg(target_os = "linux")]
#[path = "workflows/drive.rs"]
mod drive;
#[path = "workflows/media.rs"]
mod media;
#[path = "workflows/review.rs"]
mod review;
#[path = "workflows/sync.rs"]
mod sync;
#[path = "workflows/web.rs"]
mod web;
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

const REV: &str = "urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3";
const KEY: &str = "data/Captions.srt";

fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/oml-review")
}

fn call(root: &Path, args: &[&str], exit: i32) -> Result<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_kehpt-studio"))
        .env_clear()
        .env("PATH", "")
        .arg("--vault")
        .arg(root)
        .args(args)
        .output()?;
    ensure!(
        out.status.code() == Some(exit),
        "Command {args:?}, status {}, stderr {}, stdout {}",
        out.status,
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    if exit == 1 {
        ensure!(out.stdout.is_empty(), "Failure wrote a success response");
        return Ok(json!(String::from_utf8(out.stderr)?));
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

fn path(p: &Path) -> &str {
    p.to_str().expect("UTF-8 test directory")
}
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().expect("expected string")
}

fn setup() -> Result<(TempDir, PathBuf)> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("vault");
    let file = sample().join("Project.ml");
    let publish = ["publish", path(&file)];
    assert_eq!(call(&root, &publish, 0)?["state"], "current");
    assert_eq!(call(&root, &publish, 0)?["state"], "already stored");
    call(&root, &["access", "person", "alice", "enable"], 0)?;
    Ok((tmp, root))
}
fn begin(root: &Path) -> Result<String> {
    let r = call(root, &["edit", "begin", REV, KEY, "--editor", "alice"], 0)?;
    assert_eq!(r["holdsLock"], true);
    Ok(string(&r, "id").into())
}

#[test]
fn offline_roundtrip_and_replay() -> Result<()> {
    let (work, v) = setup()?;
    let id = begin(&v)?;
    let draft = work.path().join("draft");
    fs::write(&draft, b"new caption")?;
    let saved = call(&v, &["edit", "save", &id, path(&draft)], 0)?;
    let rev = string(&saved, "revision");
    assert_eq!(saved["state"], "current");
    assert_eq!(call(&v, &["edit", "recover", &id], 0)?, saved);
    assert_eq!(call(&v, &["edit", "status", &id], 0)?, saved);
    assert_eq!(call(&v, &["verify", rev], 0)?["verified"], 2);
    assert_eq!(call(&v, &["pin-status", rev], 0)?["pinned"], true);
    assert_eq!(call(&v, &["pin-status", "missing"], 2)?["state"], "absent");
    let diff = call(&v, &["compare", REV, rev], 0)?;
    let changes = diff["changes"].as_array().context("Missing differences")?;
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["change"], "replacement");
    assert_eq!(
        changes[0]["after"]["id"],
        changes[1]["after"]["requires"][0]
    );
    assert_eq!(changes[0]["before"]["asset"], changes[0]["after"]["asset"]);
    let out = work.path().join("out");
    call(&v, &["checkout", rev, path(&out)], 0)?;
    assert_eq!(fs::read(out.join(KEY))?, b"new caption");
    let raw = fs::read(out.join("Project.ml"))?;
    let list = oml_rust::List::decode(&raw)?;
    assert!(
        list.records()
            .values()
            .any(|r| r.kind == "project" && r.get("parent") == REV)
    );
    call(&v, &["checkout", rev, path(&out)], 1)?;
    call(&v, &["checkout", rev, path(&v.join("bad"))], 1)?;
    fs::write(&draft, b"another value")?;
    call(&v, &["edit", "save", &id, path(&draft)], 1)?;
    assert_eq!(call(&v, &["history"], 0)?.as_array().map(Vec::len), Some(2));
    Ok(())
}

#[test]
fn full_disk_boundary_and_old_revision() -> Result<()> {
    let (work, v) = setup()?;
    let id = begin(&v)?;
    let draft = work.path().join("draft");
    fs::write(&draft, b"recovered")?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    db.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'interrupt after rename'); END;")?;
    call(&v, &["edit", "save", &id, path(&draft)], 1)?;
    assert_eq!(call(&v, &["edit", "status", &id], 0)?["state"], "ready");
    assert_eq!(call(&v, &["history"], 0)?.as_array().map(Vec::len), Some(1));
    db.execute_batch("DROP TRIGGER interrupt")?;
    fs::remove_file(draft)?;
    let done = call(&v, &["edit", "recover", &id], 0)?;
    assert_eq!(done["state"], "current");
    let out = work.path().join("original");
    call(&v, &["checkout", REV, path(&out)], 0)?;
    assert_eq!(fs::read(out.join(KEY))?, fs::read(sample().join(KEY))?);
    Ok(())
}

#[test]
fn expired_lease_conflicts_and_safe_promotion() -> Result<()> {
    let (work, v) = setup()?;
    let id = begin(&v)?;
    call(&v, &["edit", "renew", &id, "--ttl", "60"], 0)?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    db.execute("UPDATE edits SET expires=1 WHERE id=?", [&id])?;
    call(&v, &["edit", "renew", &id], 1)?;
    let next = begin(&v)?;
    let draft = work.path().join("draft");
    fs::write(&draft, b"late")?;
    let saved = call(&v, &["edit", "save", &id, path(&draft)], 3)?;
    assert_eq!(saved["fence"], "expired");
    assert_eq!(saved["head"], REV);
    let rev = string(&saved, "revision");
    call(&v, &["choose", rev, rev], 1)?;
    call(&v, &["choose", rev, REV], 0)?;
    assert_eq!(
        call(&v, &["edit", "status", &next], 0)?["fence"],
        "head changed"
    );
    call(&v, &["edit", "release", &next], 0)?;
    call(&v, &["edit", "save", &next, path(&draft)], 1)?;
    Ok(())
}

#[test]
fn no_links_corruption_or_unbudgeted_imports() -> Result<()> {
    let (work, v) = setup()?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    let seal: String = db.query_row("SELECT seal FROM revisions", [], |r| r.get(0))?;
    let stored = v.join("packages").join(seal).join(KEY);
    let link = work.path().join("link");
    fs::hard_link(&stored, &link)?;
    call(&v, &["verify", REV], 1)?;
    fs::remove_file(link)?;
    fs::write(&stored, b"damaged")?;
    assert_eq!(call(&v, &["pin-status", REV], 2)?["state"], "damaged");
    let untrusted = work.path().join("in");
    fs::create_dir(&untrusted)?;
    symlink(sample().join("data"), untrusted.join("data"))?;
    let list = untrusted.join("Project.ml");
    fs::copy(sample().join("Project.ml"), &list)?;
    let empty = work.path().join("empty");
    let estimate = call(&empty, &["publish", path(&list), "--dry-run"], 0)?;
    assert_eq!(estimate["bytes"], 224_136);
    call(&empty, &["publish", path(&list), "--budget", "1"], 1)?;
    call(&empty, &["publish", path(&list)], 1)?;
    assert_eq!(call(&empty, &["history"], 0)?, json!([]));
    Ok(())
}

#[test]
fn two_writers_compete_and_revocation_sticks() -> Result<()> {
    let (_work, v) = setup()?;
    let mut children = (0..6)
        .map(|_| {
            let v = v.clone();
            std::thread::spawn(move || {
                Command::new(env!("CARGO_BIN_EXE_kehpt-studio"))
                    .env_clear()
                    .arg("--vault")
                    .arg(v)
                    .args(["edit", "begin", REV, KEY, "--editor", "alice"])
                    .output()
            })
        })
        .collect::<Vec<_>>();
    let mut winners = 0;
    for child in children.drain(..) {
        let result = child.join().expect("writer")?;
        if result.status.success() {
            winners += 1;
        } else {
            assert!(String::from_utf8(result.stderr)?.contains("already locked"));
        }
    }
    assert_eq!(winners, 1);
    for state in ["disable", "enable"] {
        call(&v, &["access", "person", "alice", state], 0)?;
    }
    let jobs = call(&v, &["edit", "status"], 0)?;
    assert_eq!(jobs[0]["state"], "revoked");
    begin(&v)?;
    Ok(())
}

#[test]
fn backup_omits_credentials_and_pending_work() -> Result<()> {
    let (work, v) = setup()?;
    let id = begin(&v)?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    db.execute_batch(
        "INSERT INTO sessions VALUES('session','invitation',1);
        INSERT INTO sync_queue VALUES('private','base','path','digest',x'00',NULL);
        UPDATE assets SET info='{\"render\":\"private\",\"note\":\"keep\"}';",
    )?;
    let out = work.path().join("backup");
    let result = call(&v, &["backup", path(&out)], 0)?;
    assert_eq!(result["verifiedRevisions"], 1);
    let restored = Connection::open(out.join("workspace.sqlite3"))?;
    for table in ["sessions", "people", "sync_queue", "edits"] {
        assert_eq!(
            restored.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))?,
            0
        );
    }
    let metadata: String =
        restored.query_row("SELECT info FROM assets LIMIT 1", [], |r| r.get(0))?;
    assert_eq!(
        serde_json::from_str::<Value>(&metadata)?,
        json!({"note":"keep"})
    );
    call(&out, &["edit", "recover", &id], 1)?;
    call(&out, &["verify", REV], 0)?;
    assert!(out.join("backup.complete").is_file());
    Ok(())
}

// The reference CLI remains an independent oracle while Studio migrates.
// Invoked separately so the native suite needs no interpreter or Python deps.
fn reference(root: &Path, args: &[&str], success: bool) -> Result<Value> {
    let out = Command::new("python3")
        .arg("-B")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("studio.py"))
        .arg("--vault")
        .arg(root)
        .args(args)
        .output()?;
    ensure!(
        out.status.success() == success,
        "Reference {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    if !success {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

#[test]
#[ignore = "requires Studio reference environment"]
fn recover_across_implementations() -> Result<()> {
    for native_writer in [true, false] {
        let tmp = tempfile::tempdir()?;
        let v = tmp.path().join("vault");
        let package = sample().join("Project.ml");
        let draft = tmp.path().join("draft");
        fs::write(&draft, b"recovered across implementations")?;
        let writer = |args: &[&str], ok: bool| {
            if native_writer {
                call(&v, args, i32::from(!ok))
            } else {
                reference(&v, args, ok)
            }
        };
        let reader = |args: &[&str]| {
            if native_writer {
                reference(&v, args, true)
            } else {
                call(&v, args, 0)
            }
        };
        writer(&["publish", path(&package)], true)?;
        writer(&["access", "person", "alice", "enable"], true)?;
        let lease = reader(&["edit", "begin", REV, KEY, "--editor", "alice"])?;
        let id = string(&lease, "id");
        assert_eq!(
            writer(&["edit", "status", id], true)?,
            reader(&["edit", "status", id])?
        );
        let db = Connection::open(v.join("workspace.sqlite3"))?;
        db.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'interrupt after rename'); END;")?;
        writer(&["edit", "save", id, path(&draft)], false)?;
        db.execute_batch("DROP TRIGGER interrupt")?;
        fs::remove_file(draft)?;
        let receipt = reader(&["edit", "recover", id])?;
        assert_eq!(receipt["state"], "current");
        let rev = string(&receipt, "revision");
        for args in [
            &["edit", "recover", id][..],
            &["history"],
            &["verify", rev],
            &["pin-status", rev],
            &["compare", REV, rev],
        ] {
            assert_eq!(reader(args)?, writer(args, true)?, "command {args:?}");
        }
        let out = tmp.path().join("recovered");
        reader(&["checkout", rev, path(&out)])?;
        assert_eq!(
            fs::read(out.join(KEY))?,
            b"recovered across implementations"
        );
    }
    Ok(())
}

const PROJECT: &str = "urn:uuid:f5fe4471-03f5-4c4d-9125-7e7e765530ca";
const CAPTION: &str = "urn:uuid:4432a948-5cab-4b4a-bcc4-93802ddef171";

#[test]
fn inherited_denials_are_scoped_and_audited() -> Result<()> {
    let (_tmp, v) = setup()?;
    let policy = |args: &[&str], exit| call(&v, &[&["policy"], args].concat(), exit);
    policy(&["assign", "Drive_A", PROJECT], 0)?;
    policy(&["assign", "B", PROJECT], 1)?;
    assert_eq!(policy(&["drives"], 0)?[0]["drive"], "Drive_A");
    let rule = ["deny", "original", "--drive", "Drive_A", "--guests"];
    let first = policy(&rule, 0)?;
    policy(&rule, 1)?;
    policy(
        &["deny", "view", "--project", PROJECT, "--folder", "dat%"],
        1,
    )?;
    policy(
        &["deny", "proxy", "--project", PROJECT, "--folder", "data"],
        0,
    )?;
    policy(
        &[
            "deny",
            "view",
            "--project",
            PROJECT,
            "--file",
            CAPTION,
            "--account",
            "alice",
        ],
        0,
    )?;
    let guest = ["explain", REV, CAPTION];
    assert_eq!(policy(&guest, 0)?["denied"], json!(["original", "proxy"]));
    assert_eq!(
        policy(&["explain", REV, CAPTION, "--account", "alice"], 0)?["denied"],
        json!(["attachments", "metadata", "original", "proxy", "view"])
    );
    policy(&["unassign", "Drive_A", PROJECT], 0)?;
    assert_eq!(policy(&guest, 0)?["denied"], json!(["proxy"]));
    policy(&["remove", string(&first, "id")], 0)?;
    assert_eq!(policy(&["list"], 0)?.as_array().map(Vec::len), Some(2));
    assert_eq!(
        call(&v, &["audit"], 0)?
            .as_array()
            .context("events")?
            .iter()
            .filter(|e| e["action"] == "policy-deny")
            .count(),
        3
    );
    Ok(())
}

fn rates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("example-rates.json")
}

#[test]
fn offline_costs_round_per_range_and_reject_invalid_cards() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let v = tmp.path().join("vault");
    let file = sample().join("Project.ml");
    let card = rates();
    let args = ["costs", "forecast", path(&file), "--rates", path(&card)];
    let forecast = call(&v, &[&args[..], &["--part-bytes", "65536"]].concat(), 0)?;
    assert_eq!(forecast["readOperations"], 11);
    assert_eq!(forecast["downloadBytes"], 226_944);
    assert_eq!(forecast["onePullUsd"], "0.000024829");
    assert_eq!(forecast["totalUsd"], "0.000030017");
    let storage = call(
        &v,
        &[
            &args[..],
            &["--months", "12", "--copies", "2", "--downloads", "0"],
        ]
        .concat(),
        0,
    )?;
    assert_eq!(storage["totalUsd"], "0.000124499");
    call(
        &v,
        &[&args[..], &["--copies", "18446744073709551615"]].concat(),
        1,
    )?;
    let status = call(&v, &["costs", "set", path(&card)], 0)?;
    let bad = tmp.path().join("bad.json");
    let text = fs::read_to_string(card)?;
    for price in [
        "1e6",
        "00.1",
        "0.0000001",
        "-1",
        "1.",
        "NaN",
        "25\",\"monthlyPullLimitUsd\":\"1",
    ] {
        fs::write(&bad, text.replace("25", price))?;
        call(&v, &["costs", "set", path(&bad)], 1)?;
    }
    assert_eq!(call(&v, &["costs", "status"], 0)?, status);
    assert_eq!(status["usage"], json!([]));
    fs::write(&bad, text.replace("25", "0"))?;
    call(&v, &["costs", "set", path(&bad)], 0)?;
    let err = call(
        &v,
        &["pull", "remote", "job", "--budget", "1", "--dry-run"],
        1,
    )?;
    assert!(
        err.as_str()
            .is_some_and(|s| s.contains("Monthly pull limit"))
    );
    Ok(())
}

#[test]
#[ignore = "requires Studio reference environment"]
fn shared_rates_and_review_policy() -> Result<()> {
    let (_tmp, v) = setup()?;
    let card = rates();
    let file = sample().join("Project.ml");
    call(&v, &["costs", "set", path(&card)], 0)?;
    call(&v, &["policy", "assign", "Drive_A", PROJECT], 0)?;
    reference(
        &v,
        &["policy", "deny", "view", "--drive", "Drive_A", "--guests"],
        true,
    )?;
    call(
        &v,
        &[
            "policy",
            "deny",
            "proxy",
            "--project",
            PROJECT,
            "--folder",
            "data",
        ],
        0,
    )?;
    for args in [
        &["costs", "status"][..],
        &[
            "costs",
            "forecast",
            path(&file),
            "--rates",
            path(&card),
            "--part-bytes",
            "65536",
        ],
        &["policy", "explain", REV, CAPTION],
        &["policy", "explain", REV, CAPTION, "--account", "alice"],
        &["policy", "drives"],
        &["policy", "list"],
    ] {
        assert_eq!(reference(&v, args, true)?, call(&v, args, 0)?);
    }
    Ok(())
}

#[test]
#[ignore = "requires the rclone binary, local files only"]
fn resume_verify_and_repin_with_local_rclone() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let v = tmp.path().join("vault");
    let config = tmp.path().join("rclone.conf");
    fs::write(
        &config,
        format!(
            "[localtest]\ntype = alias\nremote = {}\n",
            sample()
                .canonicalize()?
                .parent()
                .context("examples")?
                .display()
        ),
    )?;
    let pull = |args: &[&str], success: bool| -> Result<Value> {
        let out = Command::new(env!("CARGO_BIN_EXE_kehpt-studio"))
            .env("RCLONE_CONFIG", &config)
            .arg("--vault")
            .arg(&v)
            .args(["pull", "localtest", "oml-review", "--part-bytes", "65536"])
            .args(args)
            .output()?;
        ensure!(
            out.status.success() == success,
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        if !success {
            return Ok(json!(String::from_utf8(out.stderr)?));
        }
        Ok(serde_json::from_slice(&out.stdout)?)
    };
    call(&v, &["costs", "set", path(&rates())], 0)?;
    let plan = pull(&["--budget", "0", "--dry-run"], true)?;
    assert_eq!(plan["coldPull"]["estimatedUsd"], "0.000024829");
    assert_eq!(plan["byteBudgetOk"], false);
    assert_eq!(plan["objects"][0]["path"], KEY);
    let seal = string(&plan, "manifestSha256");
    let cache = v.join("staging").join(format!("pull-{seal}"));
    assert!(!cache.exists());
    pull(&["--budget", "224135"], false)?;
    pull(&["--budget", "224136", "--expect", &"0".repeat(64)], false)?;
    let args = ["--budget", "224136", "--expect", seal];
    fs::create_dir(&cache)?;
    let part = cache.join(string(&plan["objects"][0], "sha256"));
    fs::write(&part, [0; 143])?;
    let failed = pull(&args, false)?;
    assert!(failed.as_str().is_some_and(|e| e.contains("MISMATCH")));
    assert!(!part.exists());
    assert_eq!(call(&v, &["pin-status", REV], 2)?["state"], "absent");
    let movie = cache.join(string(&plan["objects"][1], "sha256"));
    fs::write(
        movie,
        &fs::read(sample().join("data/Sequence.mp4"))?[..65536],
    )?;
    let done = pull(&args, true)?;
    assert_eq!(done["reusedBytes"], 65536);
    assert_eq!(done["downloadedBytes"], 158_600);
    assert_eq!(done["partsRead"], 4);
    assert_eq!(pull(&args, true)?["downloadedBytes"], 0);
    assert_eq!(call(&v, &["verify", REV], 0)?["verified"], 2);
    let usage = call(&v, &["costs", "status"], 0)?;
    assert_eq!(usage["usage"][1]["category"], "media");
    assert_eq!(usage["usage"][1]["requestedBytes"], 158_600);
    Ok(())
}

#[test]
fn mount_plans_are_read_only_and_isolate_the_cache() -> Result<()> {
    let (work, v) = setup()?;
    let dest = work.path().join("empty");
    fs::create_dir(&dest)?;
    let local = call(
        &v,
        &["mount", REV, path(&dest), "--cache-bytes", "65536"],
        0,
    )?;
    let remote = call(
        &v,
        &[
            "remote-mount",
            "work",
            "job",
            path(&dest),
            "--cache-bytes",
            "65536",
        ],
        0,
    )?;
    assert_eq!(remote[2], "work:job");
    for args in [&local, &remote] {
        assert_eq!(args[4], "--read-only");
        assert_eq!(args[8], "65536");
        assert!(Path::new(args[12].as_str().context("cache")?).starts_with(v.join("renders")));
    }
    assert_ne!(local[12], remote[12]);
    call(
        &v,
        &[
            "remote-mount",
            "work",
            "../escape",
            path(&dest),
            "--cache-bytes",
            "65536",
        ],
        1,
    )?;
    fs::write(dest.join("present"), b"kept")?;
    call(
        &v,
        &["mount", REV, path(&dest), "--cache-bytes", "65536"],
        1,
    )?;
    Ok(())
}
