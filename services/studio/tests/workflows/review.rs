use super::{REV, call, path, reference, setup, string};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const FILE: &str = "urn:uuid:16c27a45-bb89-48f0-8e4c-3efb8b2bb55b";
const PUBLIC: &str = "00112233445566778899aabbccddeeff";
const PRIVATE: &str = "11002233445566778899aabbccddeeff";
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn insert_events(v: &Path) -> Result<()> {
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    for (id, body, private) in [(PUBLIC, "  =1+1", false), (PRIVATE, "internal note", true)] {
        db.execute("INSERT INTO notes SELECT ?1,rev,fid,digest,'operator','comment',?2,400,1234,'null',NULL,?3,1
            FROM assets WHERE fid=?4",params![id,body,private,FILE])?;
        db.execute(
            "INSERT INTO attachments VALUES(?,'client.txt',?,?)",
            params![id, sha(body.as_bytes()), body.as_bytes()],
        )?;
    }
    Ok(())
}

fn verify(root: &Path, digest: &str, ok: bool) -> Result<Value> {
    let check = Command::new(env!("CARGO_BIN_EXE_kehpt-verify-delivery"))
        .env_clear()
        .env("PATH", "")
        .arg(root)
        .arg("--receipt-sha256")
        .arg(digest)
        .output()?;
    ensure!(
        check.status.success() == ok,
        "Verifier: {}",
        String::from_utf8_lossy(&check.stderr)
    );
    if ok {
        Ok(serde_json::from_slice(&check.stdout)?)
    } else {
        Ok(Value::Null)
    }
}

#[test]
fn handover_omits_private_events_and_validates_bytes() -> Result<()> {
    let (tmp, v) = setup()?;
    insert_events(&v)?;
    let plain = tmp.path().join("plain");
    let receipt = call(&v, &["handover", REV, path(&plain)], 0)?;
    assert_eq!(receipt["attachmentsOmitted"], 1);
    assert!(!plain.join("Attachments").exists());
    assert!(!fs::read_to_string(plain.join("Feedback.json"))?.contains("client.txt"));
    let full = tmp.path().join("full");
    let args = ["handover", REV, path(&full), "--attachments"];
    let receipt = call(&v, &args, 0)?;
    call(&v, &args, 1)?;
    assert_eq!(receipt["events"], 1);
    assert_eq!(receipt["attachments"], 1);
    let raw = fs::read(full.join("Feedback.json"))?;
    assert_eq!(sha(&raw), receipt["feedbackSha256"]);
    assert!(!std::str::from_utf8(&raw)?.contains(PRIVATE));
    let digest = sha(&fs::read(full.join("Receipt.json"))?);
    assert_eq!(verify(&full, &digest, true)?["verifiedAttachments"], 1);
    verify(&full, &"0".repeat(64), false)?;
    let extra = full.join("Attachments/extra.txt");
    fs::write(&extra, b"unexpected")?;
    verify(&full, &digest, false)?;
    fs::remove_file(extra)?;
    let upload = full.join("Attachments").join(format!("{PUBLIC}.txt"));
    fs::write(&upload, b"changed")?;
    verify(&full, &digest, false)?;
    fs::remove_file(&upload)?;
    let external = tmp.path().join("external");
    fs::write(&external, b"  =1+1")?;
    std::os::unix::fs::symlink(external, upload)?;
    verify(&full, &digest, false)?;
    Ok(())
}

#[test]
fn failed_handover_has_no_receipt_or_visible_payload() -> Result<()> {
    let (tmp, v) = setup()?;
    insert_events(&v)?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    db.execute(
        "UPDATE attachments SET data=? WHERE note=?",
        params![b"bad", PUBLIC],
    )?;
    let dest = tmp.path().join("incomplete");
    call(&v, &["handover", REV, path(&dest), "--attachments"], 1)?;
    assert_eq!(dest.read_dir()?.count(), 0);
    let other = tmp.path().join("private");
    call(&v, &["feedback", REV, path(&other), "--internal"], 0)?;
    let notes: Value = serde_json::from_slice(&fs::read(&other)?)?;
    assert_eq!(notes["events"].as_array().context("events")?.len(), 2);
    call(&v, &["feedback", REV, path(&other)], 1)?;
    let csv = tmp.path().join("markers.csv");
    call(&v, &["feedback", REV, path(&csv), "--markers"], 0)?;
    let markers = fs::read_to_string(csv)?;
    assert!(markers.contains("'  =1+1,0.4,1.234"));
    assert!(!markers.contains("internal note"));
    Ok(())
}

#[test]
fn invitation_requires_selected_files_and_current_approvals() -> Result<()> {
    let (tmp, v) = setup()?;
    let db = Connection::open(v.join("workspace.sqlite3"))?;
    let invite = [
        "invite",
        REV,
        "--files",
        FILE,
        "--role",
        "staff",
        "--account",
        "alice",
        "--handle",
        "@Editor",
    ];
    call(&v, &invite, 1)?;
    db.execute(
        "UPDATE assets SET info=? WHERE fid=?",
        [r#"{"mode":"video","render":"cache","artifacts":{}}"#, FILE],
    )?;
    let args = [&invite[..], &["--metadata", "meta.title"]].concat();
    call(&v, &args, 1)?;
    let input = tmp.path().join("notes.json");
    fs::write(&input, r#"{"metadata":{"title":"A title"}}"#)?;
    call(&v, &["annotate", REV, FILE, path(&input)], 0)?;
    let approval = ["share-fields", REV, FILE, "--fields", "meta.title"];
    let preview = call(&v, &approval, 0)?;
    call(
        &v,
        &[&approval[..], &["--expect", string(&preview, "planToken")]].concat(),
        0,
    )?;
    let issued = call(&v, &args, 0)?;
    call(&v, &args, 1)?;
    let (digest, scope): (String, String) =
        db.query_row("SELECT token,scope FROM grants", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let token = string(&issued, "fragment")
        .strip_prefix('#')
        .context("token")?;
    assert_eq!(sha(token.as_bytes()), digest);
    assert!(!scope.contains("A title"));
    assert!(!call(&v, &["audit"], 0)?.to_string().contains(token));
    let scope: Value = serde_json::from_str(&scope)?;
    assert!(scope["approvals"][FILE].is_string());
    assert_eq!(
        db.query_row("SELECT count(*) FROM grants", [], |r| r.get::<_, u32>(0))?,
        1
    );
    call(&v, &["access", "person", "alice", "disable"], 0)?;
    assert_eq!(
        db.query_row("SELECT enabled FROM grants", [], |r| r.get::<_, u32>(0))?,
        0
    );
    Ok(())
}

#[test]
#[ignore = "requires Studio reference environment and FFmpeg"]
fn reference_login_and_cross_delivery_verification() -> Result<()> {
    let (tmp, v) = setup()?;
    reference(&v, &["index", REV], true)?;
    let grant = call(
        &v,
        &[
            "invite",
            REV,
            "--files",
            FILE,
            "--role",
            "staff",
            "--attachments",
            "--handle",
            "staff",
        ],
        0,
    )?;
    // Exercise the reference application in-process without opening a network port.
    let script = r#"
import json,sys,review,store
from fastapi.testclient import TestClient
v=store.Vault(sys.argv[1])
token=json.load(sys.stdin)["fragment"][1:]
with TestClient(review.app(v),headers={"x-kehpt":"1"}) as c:
    assert c.post("/session",json={"token":token}).status_code==200
    for i in (0,1):
        note={"id":str(i)*32,"internal":bool(i),"kind":"comment","body":"test","start_ms":400,"end_ms":450,
              "attachment":{"name":"grade.txt","data":"bm90ZQ=="}}
        res=c.post("/notes/"+sys.argv[2],json=note)
        assert res.status_code==200, res.text
"#;
    let mut child = Command::new("python3")
        .args(["-B", "-c", script])
        .arg(&v)
        .arg(FILE)
        .env_remove("KEHPT_SCIM_SECRET")
        .env_remove("KEHPT_OIDC_ISSUER")
        .env_remove("KEHPT_OIDC_AUDIENCE")
        .env_remove("KEHPT_OIDC_PUBLIC_KEY")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .context("stdin")?
        .write_all(&serde_json::to_vec(&grant)?)?;
    let result = child.wait_with_output()?;
    ensure!(
        result.status.success(),
        "Reference session: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    for rust in [true, false] {
        let root = tmp.path().join(if rust { "rust" } else { "reference" });
        let args = ["handover", REV, path(&root), "--attachments"];
        let receipt = if rust {
            call(&v, &args, 0)?
        } else {
            reference(&v, &args, true)?
        };
        assert_eq!(receipt["events"], 1);
        let digest = sha(&fs::read(root.join("Receipt.json"))?);
        let checked = verify(&root, &digest, true)?;
        let python = Command::new("python3")
            .args(["-B", "-S"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("verify_delivery.py"))
            .arg(&root)
            .arg("--receipt-sha256")
            .arg(digest)
            .output()?;
        ensure!(python.status.success(), "Reference check failed");
        assert_eq!(checked, serde_json::from_slice::<Value>(&python.stdout)?);
    }
    Ok(())
}
