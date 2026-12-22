//! Only a completed delivery contains Receipt.json. Attachment paths are
//! determined by event ID and a validated suffix, never an uploaded path.
use crate::{
    files,
    manifest::Package,
    media::search,
    vault::{Vault, rows},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

pub(super) const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_FEEDBACK: u64 = 64 * 1024 * 1024;

pub(super) fn name(id: &str, title: &str) -> Result<String> {
    ensure!(
        id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "Invalid event ID"
    );
    let (stem, suffix) = title
        .rsplit_once('.')
        .context("Missing attachment extension")?;
    let ext = suffix.to_ascii_lowercase();
    ensure!(
        matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "txt")
            && stem.len() <= 90
            && stem
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'-')),
        "Invalid attachment name"
    );
    Ok(format!("{id}.{ext}"))
}
fn extract(db: &Connection, folder: &Path, id: &str) -> Result<Value> {
    let mut query = db.prepare("SELECT name,digest,data FROM attachments WHERE note=?")?;
    let mut result = query.query([id])?;
    let row = result.next()?.context("Attachment missing")?;
    let title = row.get_ref(0)?.as_str()?;
    let digest = row.get_ref(1)?.as_str()?;
    let data = row.get_ref(2)?.as_blob()?;
    let file = name(id, title)?;
    ensure!(
        !data.is_empty() && data.len() as u64 <= MAX_FILE && files::sha(data) == digest,
        "Attachment verification failed"
    );
    files::mkdir(folder)?;
    files::write_new(&folder.join(&file), data)?;
    Ok(
        json!({"path":format!("Attachments/{file}"),"name":title,"sha256":digest,"bytes":data.len()}),
    )
}

fn seconds(n: &Value) -> Result<f64> {
    let ms = n.as_u64().context("Invalid event time")?;
    ensure!(ms <= 10_000_000_000, "Invalid event time");
    Ok(format!("{}.{:03}", ms / 1000, ms % 1000).parse()?)
}

fn markers(output: &Path, events: &[Value]) -> Result<()> {
    let fields = [
        "Name",
        "Description",
        "In (seconds)",
        "Out (seconds)",
        "File ID",
        "Revision",
    ]
    .map(str::to_owned);
    let data = events
        .iter()
        .map(|r| {
            Ok(json!({"Name":r["kind"],"Description":r["body"],
        "In (seconds)":seconds(&r["start_ms"])?,"Out (seconds)":seconds(&r["end_ms"])?,
        "File ID":r["fid"],"Revision":r["rev"]}))
        })
        .collect::<Result<Vec<_>>>()?;
    search::export(output, &fields, &data)
}

pub fn export(
    v: &Vault,
    rev: &str,
    output: &Path,
    internal: bool,
    as_markers: bool,
    attachments: Option<&Path>,
) -> Result<Value> {
    let db = v.db.unchecked_transaction()?;
    let mut result = rows(
        &db,
        "SELECT n.*,a.note AS attached FROM notes n LEFT JOIN attachments a ON n.id=a.note
        WHERE n.rev=? AND n.internal BETWEEN 0 AND ? ORDER BY n.start_ms,n.created,n.rowid",
        params![rev, internal],
    )?;
    let events = result.as_array_mut().context("Invalid note list")?;
    let mut count = 0;
    let mut omitted = 0;
    for event in &mut *events {
        let attached = event
            .as_object_mut()
            .context("Invalid note")?
            .remove("attached")
            .context("Missing attachment field")?;
        if let Some(id) = attached.as_str() {
            if let Some(dir) = attachments {
                ensure!(
                    event["kind"] == "comment",
                    "Unexpected attachment on decision"
                );
                event["attachment"] = extract(&db, dir, id)?;
                count += 1;
            } else {
                omitted += 1;
            }
        }
    }
    db.commit()?;
    if as_markers {
        markers(output, events)?;
    } else {
        let data = serde_json::to_vec_pretty(
            &json!({"revision":rev,"timebase":"1/1000","events":events}),
        )?;
        ensure!(
            data.len() as u64 <= MAX_FEEDBACK,
            "Feedback exceeds delivery reader limit"
        );
        files::write_new(&std::path::absolute(output)?, &data)?;
    }
    Ok(json!({"events":events.len(),"attachments":count,"attachmentsOmitted":omitted}))
}

pub fn handover(v: &Vault, rev: &str, output: &Path, include: bool) -> Result<Value> {
    let dest = files::external(&v.root, output)?;
    let dir = tempfile::tempdir_in(&dest)?;
    let stage = dir.path();
    let attachments = stage.join("Attachments");
    let feedback = stage.join("Feedback.json");
    let mut receipt = v.checkout(rev, &stage.join("Package"))?;
    let counts = export(
        v,
        rev,
        &feedback,
        false,
        false,
        include.then_some(attachments.as_path()),
    )?;
    receipt
        .as_object_mut()
        .context("Invalid receipt")?
        .extend(counts.as_object().context("Invalid counts")?.clone());
    receipt["listSha256"] = json!(files::sha(&fs::read(stage.join("Package/Project.ml"))?));
    receipt["feedbackSha256"] = json!(files::sha(&fs::read(feedback)?));
    receipt["scope"] = json!("Entire approved package and non-internal review history");
    files::write_new(
        &stage.join("Receipt.json"),
        &serde_json::to_vec_pretty(&receipt)?,
    )?;
    verify_delivery(stage, None)?;
    if attachments.try_exists()? {
        fs::rename(attachments, dest.join("Attachments"))?;
    }
    for item in ["Package", "Feedback.json", "Receipt.json"] {
        fs::rename(stage.join(item), dest.join(item))?;
    }
    dir.close()?;
    files::sync_dir(&dest)?;
    Ok(receipt)
}

fn read(root: &Path, key: &str, limit: u64, expected: Option<&str>) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    files::regular(root, Path::new(key))?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= limit,
        "Reader limit exceeded for {key}"
    );
    if let Some(digest) = expected {
        ensure!(files::sha(&data) == digest, "Digest mismatch for {key}");
    }
    Ok(data)
}

fn text<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    obj[key].as_str().with_context(|| format!("Invalid {key}"))
}

fn check_events(root: &Path, package: &Package<'_>, events: &[Value]) -> Result<usize> {
    let mut ids = BTreeMap::new();
    let mut expected = BTreeSet::new();
    for event in events {
        let id = text(event, "id")?;
        let fid = text(event, "fid")?;
        ensure!(
            id.len() == 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                && ids.insert(id, fid).is_none(),
            "Invalid or duplicate event"
        );
        let record = package.graph().get(fid).context("Unknown feedback file")?;
        ensure!(
            record.kind == "file"
                && event["digest"] == record.get("sha256")
                && event["rev"] == package.revision
                && event["internal"] == 0,
            "Unrelated or internal feedback"
        );
        if let Some(item) = event.get("attachment") {
            let filename = name(id, text(item, "name")?)?;
            let path = format!("Attachments/{filename}");
            ensure!(
                item["path"] == path && event["kind"] == "comment",
                "Wrong attachment link"
            );
            let bytes = read(root, &path, MAX_FILE, Some(text(item, "sha256")?))?;
            ensure!(
                !bytes.is_empty() && item["bytes"] == bytes.len(),
                "Wrong attachment size"
            );
            expected.insert(filename);
        }
    }
    for event in events {
        if !event["parent"].is_null() {
            ensure!(
                ids.get(text(event, "parent")?).copied() == Some(text(event, "fid")?),
                "Unlinked reply"
            );
        }
    }
    let folder = root.join("Attachments");
    let mut names = BTreeSet::new();
    ensure!(!folder.is_symlink(), "Linked attachment directory");
    if folder.try_exists()? {
        for entry in folder.read_dir()? {
            names.insert(
                entry?
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("Invalid attachment filename"))?,
            );
        }
    }
    ensure!(names == expected, "Unexpected or missing attachment");
    Ok(names.len())
}

/// Verify a local Studio delivery, optionally against a trusted receipt digest.
///
/// # Errors
/// Returns an error for invalid paths, unrelated records or altered content.
pub fn verify_delivery(root: &Path, expected: Option<&str>) -> Result<Value> {
    let raw = read(root, "Receipt.json", 65536, expected)?;
    let receipt: Value = serde_json::from_slice(&raw)?;
    let data = read(
        root,
        "Package/Project.ml",
        16 * 1024 * 1024,
        Some(text(&receipt, "listSha256")?),
    )?;
    let package = Package::decode(&data)?;
    ensure!(
        package.revision == receipt["revision"] && receipt["files"] == package.files().count(),
        "Incomplete or different package"
    );
    package.verify(&root.join("Package"))?;
    let feedback: Value = serde_json::from_slice(&read(
        root,
        "Feedback.json",
        MAX_FEEDBACK,
        Some(text(&receipt, "feedbackSha256")?),
    )?)?;
    ensure!(
        feedback["revision"] == package.revision && feedback["timebase"] == "1/1000",
        "Wrong feedback revision or timebase"
    );
    let events = feedback["events"].as_array().context("Missing events")?;
    ensure!(receipt["events"] == events.len(), "Event count mismatch");
    let count = check_events(root, &package, events)?;
    ensure!(
        receipt
            .get("attachments")
            .map_or(count == 0, |n| *n == count),
        "Attachment count mismatch"
    );
    Ok(
        json!({"revision":package.revision,"verifiedFiles":package.files().count(),"verifiedEvents":events.len(),
        "verifiedAttachments":count,"attachmentsOmitted":receipt.get("attachmentsOmitted").cloned().unwrap_or_else(||json!(0)),
        "receiptSha256":files::sha(&raw),"checkedAgainstSuppliedDigest":expected.is_some()}),
    )
}
