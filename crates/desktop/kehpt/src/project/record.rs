//! Folder projects keep a small checkpoint. The full offline list lives in
//! the migration report and is not needed to open, restore or edit a shoot.
use super::*;
use serde::{de::SeqAccess, Deserialize};
use std::io::BufReader;

pub(super) const LIMIT: u64 = 16 << 20;
const LEGACY_LIMIT: u64 = 256 << 20;

pub(super) fn prepare(mut project: Value, missing: &[PathBuf]) -> Result<Value> {
    project["missingCount"] = json!(missing.len());
    // Preserve the original field for small catalogs and earlier clients.
    if missing.len() <= 256 {
        project["missing"] = json!(missing);
    }
    // Leave space for the report checksum added at completion.
    let limit = if missing.is_empty() {
        LIMIT
    } else {
        LIMIT - 96
    };
    ensure!(
        serde_json::to_vec_pretty(&project)?.len() as u64 <= limit,
        "Project details exceed 16 MiB. Check drive mappings before copying."
    );
    Ok(project)
}

pub(super) fn read(path: &Path) -> Result<Value> {
    ensure!(!path.is_symlink() && path.is_file(), "Invalid project file");
    let file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len <= LIMIT {
        return Ok(serde_json::from_reader(BufReader::new(
            file.take(LIMIT + 1),
        ))?);
    }
    // Earlier versions could write a longer list than they could read.
    // This exception is exclusive to the known version 1 project schema.
    ensure!(len <= LEGACY_LIMIT, "Legacy project exceeds 256 MiB");
    let old: Legacy = serde_json::from_reader(BufReader::new(file.take(LEGACY_LIMIT + 1)))?;
    ensure!(old.format == "kehpt.project/1", "Unknown project format");
    let (count, fingerprint) = old.missing;
    let project = json!({
        "format": old.format, "catalog": old.catalog, "signature": old.signature,
        "redirects": old.redirects, "complete": old.complete,
        "inventory": old.inventory, "noInstalled": old.no_installed,
        "missingCount": count, "missingFingerprint": fingerprint
    });
    ensure!(
        serde_json::to_vec_pretty(&project)?.len() as u64 <= LIMIT,
        "Invalid project details"
    );
    Ok(project)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Legacy {
    format: String,
    catalog: String,
    signature: String,
    redirects: Vec<String>,
    complete: bool,
    #[serde(default)]
    no_installed: bool,
    inventory: Option<std::collections::BTreeMap<String, String>>,
    #[serde(deserialize_with = "summarize")]
    missing: (usize, String),
}

// Discard each path after counting it. Include its contents in the reviewed
// plan so an edit between preview and write cannot hide behind the same count.
fn summarize<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<(usize, String), D::Error> {
    struct Paths;
    impl<'de> serde::de::Visitor<'de> for Paths {
        type Value = (usize, String);

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a list of offline paths")
        }

        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut paths: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut count = 0;
            let mut hash = Sha256::new();
            while let Some(path) = paths.next_element::<String>()? {
                hash.update((path.len() as u64).to_le_bytes());
                hash.update(path.as_bytes());
                count += 1;
            }
            Ok((count, format!("{:x}", hash.finalize())))
        }
    }
    de.deserialize_seq(Paths)
}
