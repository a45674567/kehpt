//! Closed, namespace-aware subset of the ASC MHL history and directory XML.
//! Reject external content, unknown elements and additional generations.
use super::{Claim, Claims, INDEX, Inventory, c4};
use crate::files;
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, SecondsFormat, Utc};
use roxmltree::{Document, Node, ParsingOptions};
use sha2::{Digest, Sha512};
use std::{collections::BTreeSet, fmt::Write, fs, path::Path};

const MHL: &str = "urn:ASC:MHL:v2.0";
const CHAIN: &str = "urn:ASC:MHL:DIRECTORY:v2.0";
const DECL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;

fn manifest_id(data: &[u8]) -> String {
    c4(&Sha512::digest(data).into())
}

fn modified(root: &Path, key: &str) -> Result<String> {
    Ok(
        DateTime::<Utc>::from(root.join(key).metadata()?.modified()?)
            .to_rfc3339_opts(SecondsFormat::Micros, false),
    )
}

// The only interpolated text is from validated portable ASCII keys, C4
// identifiers, byte counts, fixed literals and locally formatted timestamps.
pub(super) fn write(
    root: &Path,
    history: &Path,
    claims: &Claims,
    dirs: &BTreeSet<String>,
) -> Result<()> {
    let now = Utc::now();
    let name = now.format("0001_data_%Y-%m-%d_%H%M%SZ.mhl").to_string();
    let stamp = now.to_rfc3339_opts(SecondsFormat::Secs, false);
    let mut xml = format!(
        r#"{DECL}
<hashlist version="2.0" xmlns="{MHL}">
  <creatorinfo>
    <creationdate>{stamp}</creationdate>
    <hostname>redacted</hostname>
    <tool version="0.5">Open Media List</tool>
  </creatorinfo>
  <processinfo><process>in-place</process></processinfo>
  <hashes>
"#
    );
    for (key, Claim { size, digest }) in claims {
        let modified = modified(root, key)?;
        let at = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, false);
        writeln!(
            xml,
            r#"    <hash>
      <path size="{size}" lastmodificationdate="{modified}">{key}</path>
      <c4 action="original" hashdate="{at}">{digest}</c4>
    </hash>"#
        )?;
        ensure!(xml.len() as u64 <= files::LIMIT, "Manifest exceeds 16 MiB");
    }
    for key in dirs {
        let modified = modified(root, key)?;
        writeln!(
            xml,
            r#"    <directoryhash>
      <path lastmodificationdate="{modified}">{key}</path>
      <content/>
      <structure/>
    </directoryhash>"#
        )?;
        ensure!(xml.len() as u64 <= files::LIMIT, "Manifest exceeds 16 MiB");
    }
    xml.push_str("  </hashes>\n</hashlist>\n");
    files::write(history, &name, xml.as_bytes())?;
    let digest = manifest_id(xml.as_bytes());
    let chain = format!(
        r#"{DECL}
<ascmhldirectory xmlns="{CHAIN}">
  <hashlist sequencenr="1">
    <path>{name}</path>
    <c4>{digest}</c4>
  </hashlist>
</ascmhldirectory>
"#
    );
    files::write(history, INDEX, chain.as_bytes())
}

fn parse<'a>(raw: &'a [u8], namespace: &str) -> Result<Document<'a>> {
    let text = std::str::from_utf8(raw)?;
    let body = text.strip_prefix(DECL).unwrap_or(text);
    ensure!(
        !body.contains(['\0', '&']) && !body.contains("<!") && !body.contains("<?"),
        "Blocked XML"
    );
    let doc = Document::parse_with_options(
        body,
        ParsingOptions {
            nodes_limit: 1_000_000,
            ..ParsingOptions::default()
        },
    )?;
    for node in doc.descendants().filter(Node::is_element) {
        let tag = node.tag_name();
        ensure!(tag.namespace() == Some(namespace), "Unexpected namespace");
        let allowed: &[&str] = match (namespace, tag.name()) {
            (MHL, "hashlist" | "tool") => &["version"],
            (CHAIN, "hashlist") => &["sequencenr"],
            (MHL, "path") => &["size", "lastmodificationdate"],
            (MHL, "c4") => &["action", "hashdate"],
            _ => &[],
        };
        ensure!(
            node.attributes()
                .all(|a| a.namespace().is_none() && allowed.contains(&a.name())),
            "Unsupported attribute"
        );
        let container = matches!(
            tag.name(),
            "ascmhldirectory"
                | "hashlist"
                | "creatorinfo"
                | "processinfo"
                | "ignore"
                | "hashes"
                | "hash"
                | "directoryhash"
        );
        if container {
            ensure!(
                node.children().filter(Node::is_text).all(|t| t
                    .text()
                    .unwrap_or_default()
                    .trim()
                    .is_empty()),
                "Unexpected mixed content"
            );
        } else {
            ensure!(!node.children().any(|n| n.is_element()), "Expected a leaf");
        }
    }
    Ok(doc)
}

fn children<'a, 'd, const N: usize>(
    node: Node<'a, 'd>,
    tags: [&str; N],
) -> Result<[Node<'a, 'd>; N]> {
    let mut entries = node.children().filter(Node::is_element);
    let mut result = [node; N];
    for (slot, name) in result.iter_mut().zip(tags) {
        let child = entries.next().context("Missing MHL element")?;
        ensure!(child.tag_name().name() == name, "Unexpected MHL element");
        *slot = child;
    }
    ensure!(entries.next().is_none(), "Extra MHL element");
    Ok(result)
}

fn manifest_name(name: &str) -> bool {
    let Some(base) = name
        .strip_prefix("0001_")
        .and_then(|s| s.strip_suffix("Z.mhl"))
    else {
        return false;
    };
    let Some((stem, time)) = base.rsplit_once('_') else {
        return false;
    };
    let Some((prefix, date)) = stem.rsplit_once('_') else {
        return false;
    };
    !prefix.is_empty()
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.~-".contains(&b))
        && time.len() == 6
        && time.bytes().all(|b| b.is_ascii_digit())
        && date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn read_chain(history: &Path) -> Result<Vec<u8>> {
    let raw = files::read(history, Path::new(INDEX))?;
    let chain = parse(&raw, CHAIN)?;
    let root = chain.root_element();
    ensure!(root.has_tag_name("ascmhldirectory"), "Invalid history");
    let [item] = children(root, ["hashlist"])?;
    ensure!(
        item.attribute("sequencenr") == Some("1"),
        "Expected one first generation"
    );
    let [path, hash] = children(item, ["path", "c4"])?;
    let name = path.text().context("Missing manifest name")?;
    ensure!(manifest_name(name), "Unsupported manifest name");
    let mut count = 0;
    for entry in fs::read_dir(history)? {
        let key = entry?.file_name();
        ensure!(key == name || key == INDEX, "Unexpected history files");
        count += 1;
    }
    ensure!(count == 2, "Missing history files");
    let data = files::read(history, Path::new(name))?;
    ensure!(
        hash.text() == Some(manifest_id(&data).as_str()),
        "Manifest C4 mismatch"
    );
    Ok(data)
}

fn process_info(process: Node) -> Result<()> {
    let mode = if process.children().filter(Node::is_element).count() == 2 {
        let [mode, ignore] = children(process, ["process", "ignore"])?;
        let patterns = children(ignore, ["pattern"; 3])?;
        ensure!(
            patterns.map(|p| p.text()) == [Some(".DS_Store"), Some("ascmhl"), Some("ascmhl/")],
            "Custom ignores unsupported"
        );
        mode
    } else {
        children(process, ["process"])?[0]
    };
    ensure!(mode.text() == Some("in-place"), "Unsupported MHL process");
    Ok(())
}

pub(super) fn read(history: &Path, inventory: &Inventory) -> Result<Claims> {
    let raw = read_chain(history)?;
    let doc = parse(&raw, MHL)?;
    let root = doc.root_element();
    ensure!(
        root.has_tag_name("hashlist") && root.attribute("version") == Some("2.0"),
        "Expected ASC MHL 2.0"
    );
    let [creator, process, hashes] = children(root, ["creatorinfo", "processinfo", "hashes"])?;
    children(creator, ["creationdate", "hostname", "tool"])?;
    process_info(process)?;
    let mut expected = Claims::new();
    let mut folders = BTreeSet::new();
    for entry in hashes.children().filter(Node::is_element) {
        if entry.has_tag_name("directoryhash") {
            let [path, content, structure] = children(entry, ["path", "content", "structure"])?;
            let key = path.text().context("Missing directory name")?;
            ensure!(
                content.text().is_none() && structure.text().is_none(),
                "Directory digests unsupported"
            );
            ensure!(folders.insert(key.to_owned()), "Repeated folder");
        } else {
            ensure!(entry.has_tag_name("hash"), "Unsupported hash entry");
            let [path, hash] = children(entry, ["path", "c4"])?;
            let key = path.text().context("Missing file name")?;
            let size = path.attribute("size").context("Missing size")?;
            let n = size.parse::<u64>()?;
            ensure!(
                n.to_string() == size && hash.attribute("action") == Some("original"),
                "Unsupported hash action or size"
            );
            let digest = hash.text().context("Missing C4")?.to_owned();
            ensure!(
                expected
                    .insert(key.to_owned(), Claim { size: n, digest })
                    .is_none(),
                "Duplicate file path"
            );
        }
    }
    ensure!(
        expected.keys().eq(&inventory.files) && folders == inventory.folders,
        "Unexpected or missing path"
    );
    Ok(expected)
}
