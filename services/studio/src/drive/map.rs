//! Hash block slices as the OML verifier streams the original file. The drive
//! map is a separate delivery artifact and never changes the .ml package.
use crate::{files, manifest::Package};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::Path,
};

const FORMAT: &str = "kehpt-drive-1";
const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Map {
    // Lexical key order also matches the original compact JSON representation.
    pub block_bytes: u64,
    format: String,
    pub hashes: BTreeMap<String, Vec<String>>,
    pub manifest: String,
}

struct Blocks {
    block: usize,
    filled: usize,
    hash: Sha256,
    digests: Vec<String>,
}
impl Blocks {
    fn flush_block(&mut self) {
        if self.filled != 0 {
            self.digests
                .push(format!("{:x}", self.hash.finalize_reset()));
            self.filled = 0;
        }
    }
}
impl Write for Blocks {
    fn write(&mut self, mut data: &[u8]) -> std::io::Result<usize> {
        let length = data.len();
        while !data.is_empty() {
            let n = (self.block - self.filled).min(data.len());
            self.hash.update(&data[..n]);
            self.filled += n;
            data = &data[n..];
            if self.filled == self.block {
                self.flush_block();
            }
        }
        Ok(length)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn build(input: &Path, output: &Path, block: u64) -> Result<Value> {
    let input = std::path::absolute(input)?;
    let root = input.parent().context("Missing package root")?;
    let raw = files::read_list(&input)?;
    let package = Package::decode(&raw)?;
    let mut hashes = BTreeMap::new();
    let mut count = 0_u64;
    for (_, record) in package.files() {
        count += record.get("size").parse::<u64>()?.div_ceil(block);
        ensure!(
            count <= LIMIT / 67,
            "Drive map too large. Increase block size."
        );
        let mut sink = Blocks {
            block: usize::try_from(block)?,
            filled: 0,
            hash: Sha256::new(),
            digests: vec![],
        };
        files::verify(root, record, &mut sink)?;
        sink.flush_block();
        hashes.insert(record.get("path").to_owned(), sink.digests);
    }
    let map = Map {
        block_bytes: block,
        format: FORMAT.into(),
        hashes,
        manifest: std::str::from_utf8(&raw)?.to_owned(),
    };
    let data = serde_json::to_vec(&map)?;
    ensure!(
        data.len() as u64 <= LIMIT,
        "Drive map too large. Increase block size."
    );
    files::write_new(&std::path::absolute(output)?, &data)?;
    Ok(
        json!({"revision":package.revision,"mapSha256":files::sha(&data),"files":map.hashes.len(),"blocks":count,"blockBytes":block}),
    )
}

pub fn digest(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Map {
    pub fn load(path: &Path, expected: &str) -> Result<Self> {
        let input = std::path::absolute(path)?;
        let mut raw = Vec::new();
        files::regular(
            input.parent().context("Missing map directory")?,
            Path::new(input.file_name().context("Missing map name")?),
        )?
        .take(LIMIT + 1)
        .read_to_end(&mut raw)?;
        ensure!(
            raw.len() as u64 <= LIMIT && files::sha(&raw) == expected,
            "Unexpected drive map digest"
        );
        let map: Self = serde_json::from_slice(&raw)?;
        ensure!(
            map.format == FORMAT
                && map.manifest.len() <= 16 * 1024 * 1024
                && (65536..=crate::costs::BLOCK).contains(&map.block_bytes),
            "Invalid drive map"
        );
        Ok(map)
    }
    pub fn validate(&self) -> Result<(String, BTreeMap<String, u64>)> {
        let p = Package::decode(self.manifest.as_bytes())?;
        let mut sizes = BTreeMap::new();
        for (_, r) in p.files() {
            let key = r.get("path");
            let size = r.get("size").parse::<u64>()?;
            let hashes = self.hashes.get(key).context("Missing file in drive map")?;
            ensure!(
                hashes.len() as u64 == size.div_ceil(self.block_bytes)
                    && hashes.iter().all(|s| digest(s)),
                "Invalid block map"
            );
            sizes.insert(key.to_owned(), size);
        }
        ensure!(sizes.len() == self.hashes.len(), "Wrong drive file set");
        Ok((p.revision.to_owned(), sizes))
    }
}
