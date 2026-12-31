//! One ASC MHL in-place generation. Inventory the actual tree independently
//! of XML. Only validated local entries can become filesystem paths.
mod xml;

use crate::{
    files, files_in,
    model::{self, Row, id},
};
use anyhow::{Context, Result, ensure};
use oml_rust::{List, validate::portable};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
};

pub const LOSSES: [&str; 3] = [
    "File inventory only. Retain the original list, MHL history and agreements.",
    "Project and file identifiers, creative relationships, rights and copy history are omitted.",
    "Import assigns fresh identities and one document asset per file.",
];
const HISTORY: &str = "ascmhl";
const INDEX: &str = "ascmhl_chain.xml";

/// The ASC C4 representation is a SHA-512 digest expressed as exactly 88
/// Base58 digits, left-padded with the zero digit, following the literal c4.
fn c4(bytes: &[u8; 64]) -> String {
    const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut digits = [0u16; 88];
    for &b in bytes {
        let mut carry = u16::from(b);
        for digit in digits.iter_mut().rev() {
            let value = (*digit << 8) + carry;
            *digit = value % 58;
            carry = value / 58;
        }
        debug_assert_eq!(carry, 0);
    }
    let mut value = String::with_capacity(90);
    value.push_str("c4");
    value.extend(digits.map(|n| char::from(ALPHABET[usize::from(n)])));
    value
}

#[derive(Debug, PartialEq)]
struct Claim {
    size: u64,
    digest: String,
}
type Claims = BTreeMap<String, Claim>;
struct Inventory {
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
}

fn inventory(root: &Path, importing: bool) -> Result<Inventory> {
    let mut stack = vec![String::new()];
    let mut files = BTreeSet::new();
    let mut folders = BTreeSet::new();
    while let Some(dir) = stack.pop() {
        let path = if dir.is_empty() {
            root.to_owned()
        } else {
            root.join(&dir)
        };
        ensure!(
            path.symlink_metadata()?.is_dir(),
            "Expected a real directory"
        );
        let mut empty = true;
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Non-UTF-8 name"))?;
            let meta = entry.metadata()?;
            ensure!(
                meta.is_dir() || (meta.is_file() && meta.nlink() == 1),
                "Unexpected link or special file"
            );
            if importing && dir.is_empty() && name == HISTORY && meta.is_dir() {
                continue;
            }
            empty = false;
            ensure!(
                !name.eq_ignore_ascii_case(HISTORY),
                "Nested or reserved ASC MHL history"
            );
            let key = if dir.is_empty() {
                name
            } else {
                format!("{dir}/{name}")
            };
            ensure!(portable(&format!("data/{key}")), "Unsupported media path");
            // Each entry needs at least one path element in the bounded XML.
            ensure!(
                files.len() + folders.len() < 200_000,
                "Too many payload entries"
            );
            if meta.is_dir() {
                folders.insert(key.clone());
                stack.push(key);
            } else {
                files.insert(key);
            }
        }
        ensure!(!empty, "Empty media directory");
    }
    Ok(Inventory { files, folders })
}

fn receipt(count: usize) -> Value {
    json!({"format":"mhl","verifiedFiles":count,"lossy":true,"losses":LOSSES,
           "editor":"untested","senderAuthenticated":false,"generation":1,"hash":"c4"})
}

pub fn export(root: &Path, list: &List, stage: &Path) -> Result<Value> {
    let source = root.join("data");
    let inventory = inventory(&source, false)?;
    let declared = files_in(list);
    ensure!(
        inventory
            .files
            .iter()
            .map(String::as_str)
            .eq(declared.keys().map(|p| &p[5..])),
        "Need an exact, fully embedded data tree"
    );
    let dest = stage.join("data");
    let mut claims = Claims::new();
    for (path, (_, record)) in declared {
        let key = &path[5..];
        let size = record.get("size").parse()?;
        let hashes = files::copy(&source, &dest, key, size, true)?;
        hashes.check(record)?;
        let digest = c4(&hashes.sha512.context("Missing C4 digest")?);
        claims.insert(key.to_owned(), Claim { size, digest });
    }
    let history = dest.join(HISTORY);
    fs::create_dir(&history)?;
    xml::write(&dest, &history, &claims, &inventory.folders)?;
    ensure!(
        xml::read(&history, &inventory)? == claims,
        "Staged MHL changed"
    );
    Ok(receipt(claims.len()))
}

pub fn import(root: &Path, stage: &Path) -> Result<Value> {
    let inventory = inventory(root, true)?;
    let expected = xml::read(&root.join(HISTORY), &inventory)?;
    let mut rows = vec![Row::new(
        "project",
        &id(),
        &[
            ("revision", &id()),
            ("published", &model::now()),
            ("name", "ASC MHL inventory"),
            ("description", "Verified file bytes only. Roles unknown."),
            (
                "license",
                "Rights unspecified. Obtain permission before use.",
            ),
            (
                "recovery",
                "Verify every local file. Rebuild creative dependencies separately.",
            ),
        ],
    )];
    let dest = stage.join("data");
    for key in &inventory.files {
        let claim = &expected[key];
        let hashes = files::copy(root, &dest, key, claim.size, true)?;
        ensure!(
            c4(&hashes.sha512.context("Missing C4 digest")?) == claim.digest,
            "Media C4 mismatch"
        );
        let path = format!("data/{key}");
        let asset = id();
        let file = id();
        rows.push(Row::new("asset", &asset, &[("name", key)]));
        rows.push(Row::new(
            "file",
            &file,
            &[
                ("asset", &asset),
                ("name", key),
                ("path", &path),
                ("role", "document"),
                ("mime", "application/octet-stream"),
                ("size", &claim.size.to_string()),
                ("sha256", &hashes.sha256),
                ("sha512", &hashes.extra_hex()?),
            ],
        ));
        model::copy(&mut rows, &file, &path, None);
    }
    files::write(stage, "Project.ml", &model::encode_rows(&rows)?)?;
    Ok(receipt(expected.len()))
}

#[cfg(test)]
mod tests {
    use super::c4;
    use sha2::{Digest, Sha512};

    #[test]
    fn fixed_width_and_external_c4_vector() {
        assert_eq!(c4(&[0; 64]), format!("c4{}", "1".repeat(88)));
        let mut low = [0; 64];
        low[63] = 58;
        assert_eq!(c4(&low), format!("c4{}21", "1".repeat(86)));
        // ASC reference tool 1.2, create -h c4 -n on examples/complete/data.
        let media = include_bytes!(
            "../../../../../standards/open-media-list/examples/complete/data/A/C0001.MP4"
        );
        assert_eq!(
            c4(&Sha512::digest(media).into()),
            "c45pTmSMNL8Wk7thKqMxbfyDUPDWi3CfUAtMPvxq1w2KJgGpErPrX4LUw6z3ZUp5yJWrbabonUNGfXPbwWYqBg9v6H"
        );
    }
}
