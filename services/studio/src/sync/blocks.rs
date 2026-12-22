//! The cache holds disposable downloads, durable drafts and isolated incoming
//! uploads. Each block is checked again before use, including cache hits.
use crate::{
    files::{self, Hashes},
    vault::Vault,
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

pub const BLOCK: u64 = 4 * 1024 * 1024;
pub const MAX: u64 = 64 * 1024 * 1024 * 1024;
pub const MAP_LIMIT: u64 = 2 * 1024 * 1024;
pub const LOCAL: &str = "client";

pub fn valid(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub size: u64,
    pub digest: String,
    pub blocks: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    pub source: Plan,
    pub limit: u64,
}
impl Media {
    pub fn validate(&self) -> Result<()> {
        ensure!((1..=MAX).contains(&self.limit), "Invalid media limit");
        self.source.validate(MAX)
    }
}
impl Plan {
    pub fn validate(&self, limit: u64) -> Result<()> {
        ensure!(
            self.size > 0 && self.size <= limit && limit <= MAX,
            "Invalid media size"
        );
        ensure!(
            self.blocks.len() as u64 == self.size.div_ceil(BLOCK)
                && valid(&self.digest, 64)
                && self.blocks.iter().all(|k| valid(k, 64)),
            "Invalid block map"
        );
        if !self.size.is_multiple_of(BLOCK) {
            let (tail, rest) = self.blocks.split_last().context("Empty block map")?;
            ensure!(!rest.contains(tail), "Conflicting block lengths");
        }
        Ok(())
    }

    pub fn scan(
        mut file: File,
        limit: u64,
        mut remember: impl FnMut(&str, &[u8]) -> Result<()>,
    ) -> Result<Self> {
        let size = file.metadata()?.len();
        ensure!(
            size > 0 && size <= limit && limit <= MAX,
            "File exceeds media limit or is empty"
        );
        let mut hash = Sha256::new();
        let mut blocks = vec![];
        let mut buf = vec![0; usize::try_from(BLOCK.min(size))?];
        let mut left = size;
        while left != 0 {
            let len = left.min(BLOCK);
            let data = &mut buf[..usize::try_from(len)?];
            file.read_exact(data)?;
            hash.update(&*data);
            let key = files::sha(data);
            remember(&key, data)?;
            blocks.push(key);
            left -= len;
        }
        ensure!(file.read(&mut [0])? == 0, "File grew during capture");
        Ok(Self {
            size,
            digest: format!("{hash:x}", hash = hash.finalize()),
            blocks,
        })
    }

    pub fn part(&self, n: usize) -> Result<(&str, u64)> {
        let key = self.blocks.get(n).context("Block outside file")?;
        let offset = u64::try_from(n)? * BLOCK;
        Ok((key, (self.size - offset).min(BLOCK)))
    }
    pub fn read_part(&self, file: &mut File, n: usize) -> Result<Vec<u8>> {
        let (key, len) = self.part(n)?;
        file.seek(SeekFrom::Start(u64::try_from(n)? * BLOCK))?;
        let mut data = vec![0; usize::try_from(len)?];
        file.read_exact(&mut data)?;
        ensure!(files::sha(&data) == key, "Changed source block");
        Ok(data)
    }
    fn assemble(
        &self,
        mut output: impl Write,
        mut read: impl FnMut(&str) -> Result<Vec<u8>>,
    ) -> Result<Hashes> {
        let mut hash = Sha256::new();
        let mut extra = Sha512::new();
        for (n, key) in self.blocks.iter().enumerate() {
            let data = read(key)?;
            ensure!(
                data.len() as u64 == self.part(n)?.1 && files::sha(&data) == *key,
                "Invalid cached block"
            );
            hash.update(&data);
            extra.update(&data);
            output.write_all(&data)?;
        }
        ensure!(
            format!("{:x}", hash.finalize()) == self.digest,
            "Assembled media digest mismatch"
        );
        Ok(Hashes {
            size: self.size,
            digest: self.digest.clone(),
            extra: Some(format!("{:x}", extra.finalize())),
        })
    }
    pub fn export(&self, db: &Connection, path: &Path) -> Result<()> {
        super::private_file(path, |out| {
            self.assemble(out, |key| {
                get(db, LOCAL, key)?.context("Missing or damaged queued block")
            })?;
            Ok(())
        })
    }
    pub fn missing(&self, db: &Connection, id: &str, media: &Media) -> Result<Vec<usize>> {
        let mut seen: HashSet<_> = media.source.blocks.iter().collect();
        let mut result = vec![];
        for (i, key) in self.blocks.iter().enumerate() {
            if seen.insert(key) && get(db, id, key)?.is_none() {
                result.push(i);
            }
        }
        Ok(result)
    }
}

pub fn get(db: &Connection, owner: &str, key: &str) -> Result<Option<Vec<u8>>> {
    let data:Option<Vec<u8>>=db.prepare_cached("SELECT content FROM sync_blocks WHERE owner=? AND digest=? AND length(content) BETWEEN 1 AND ?")?
        .query_row(params![owner,key,BLOCK],|r|r.get(0)).optional()?;
    Ok(data.filter(|b| files::sha(b) == key))
}
pub fn put(db: &Connection, owner: &str, key: &str, data: &[u8]) -> Result<()> {
    ensure!(
        !data.is_empty() && data.len() as u64 <= BLOCK && files::sha(data) == key,
        "Invalid block"
    );
    db.prepare_cached("INSERT OR REPLACE INTO sync_blocks VALUES(?,?,?)")?
        .execute(params![owner, key, data])?;
    Ok(())
}
pub fn maps(db: &Connection, id: &str) -> Result<(Media, Option<Plan>)> {
    let (raw, stored): (String, Option<String>) =
        db.query_row("SELECT spec,plan FROM sync_media WHERE id=?", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let media: Media = serde_json::from_str(&raw)?;
    media.validate()?;
    let plan = stored
        .as_deref()
        .map(serde_json::from_str::<Plan>)
        .transpose()?;
    if let Some(plan) = &plan {
        plan.validate(media.limit)?;
    }
    Ok((media, plan))
}

// Stream into the edit journal without materializing a second full upload.
pub(crate) fn capture(
    v: &Vault,
    id: &str,
    expected: &str,
    root: &Path,
    key: &str,
    out: &File,
) -> Result<Hashes> {
    let (media, plan) = maps(&v.db, id)?;
    let plan = plan.context("Missing block plan")?;
    ensure!(plan.digest == expected, "Wrong upload plan");
    let offsets: HashMap<_, _> = media
        .source
        .blocks
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let mut source = files::regular(root, Path::new(key))?;
    plan.assemble(out, |digest| {
        if let Some(&n) = offsets.get(digest) {
            media.source.read_part(&mut source, n)
        } else {
            get(&v.db, id, digest)?.context("Missing or damaged incoming block")
        }
    })
}
