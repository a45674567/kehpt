//! One writer owns a cache directory for each workspace and remote prefix.
//! Persist the LRU order in mtimes and verify every hit before using it.
use super::map;
use crate::{files, transfer};
use anyhow::{Context, Result, ensure};
use hashlink::LinkedHashMap;
use rustix::fs::{FlockOperation, flock};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Default)]
pub struct Metrics {
    pub hits: u64,
    pub pin_reads: u64,
    pub remote_reads: u64,
    pub remote_bytes: u64,
    pub evictions: u64,
    pub corrupt: u64,
    pub prefetched: u64,
    pub failures: u64,
}

pub struct Cache {
    _lease: File,
    folder: PathBuf,
    entries: LinkedHashMap<String, u64>,
    used: u64,
    pub quota: u64,
    pub metrics: Metrics,
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

impl Cache {
    pub fn open(root: &Path, origin: &str, quota: u64) -> Result<Self> {
        let folder = root
            .join("renders")
            .join(format!("drive-{}", files::sha(origin.as_bytes())));
        files::mkdir(&folder)?;
        let lease = transfer::append(&folder.join("drive.lock"))?;
        flock(&lease, FlockOperation::NonBlockingLockExclusive)
            .context("This workspace already has this drive open")?;
        let mut items = vec![];
        for entry in folder.read_dir()? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Invalid cache entry"))?;
            if name == "drive.lock" {
                continue;
            }
            let meta = entry.path().symlink_metadata()?;
            ensure!(meta.is_file() && meta.nlink() == 1, "Unsafe cache entry");
            if name.starts_with(".incoming-") {
                remove(&entry.path())?;
                continue;
            }
            ensure!(map::digest(&name), "Unexpected cache entry");
            items.push((meta.modified()?, name, meta.len()));
        }
        items.sort_unstable();
        let mut cache = Self {
            _lease: lease,
            folder,
            entries: LinkedHashMap::new(),
            used: 0,
            quota,
            metrics: Metrics::default(),
        };
        for (_, name, size) in items {
            cache.used = cache
                .used
                .checked_add(size)
                .context("Cache size overflow")?;
            cache.entries.insert(name, size);
        }
        cache.trim(0)?;
        Ok(cache)
    }

    fn trim(&mut self, space: u64) -> Result<()> {
        ensure!(space <= self.quota, "Block exceeds cache limit");
        while self.used > self.quota - space {
            let (name, size) = self.entries.front().context("Invalid cache accounting")?;
            remove(&self.folder.join(name))?;
            self.used -= size;
            self.entries.pop_front();
            self.metrics.evictions += 1;
        }
        Ok(())
    }

    pub fn spare(&self, name: &str, size: u64) -> bool {
        size <= self.quota - self.used && !self.entries.contains_key(name)
    }
    pub fn store(&mut self, name: String, data: &[u8]) -> Result<()> {
        let size = data.len() as u64;
        self.trim(size)?;
        let mut stage = tempfile::Builder::new()
            .prefix(".incoming-")
            .tempfile_in(&self.folder)?;
        stage.write_all(data)?;
        stage.persist(self.folder.join(&name))?;
        self.entries.insert(name, size);
        self.used += size;
        Ok(())
    }
    pub fn get(&mut self, name: &str, size: u64, digest: &str) -> Result<Option<Vec<u8>>> {
        let Some(&stored) = self.entries.get(name) else {
            return Ok(None);
        };
        let path = self.folder.join(name);
        if stored == size && path.try_exists()? {
            let mut data = Vec::new();
            let file = files::regular(&self.folder, Path::new(name))?;
            (&file).take(size + 1).read_to_end(&mut data)?;
            if data.len() as u64 == size && files::sha(&data) == digest {
                file.set_modified(SystemTime::now())?;
                self.entries.to_back(name);
                self.metrics.hits += 1;
                return Ok(Some(data));
            }
        }
        remove(&path)?;
        self.used -= stored;
        self.entries.remove(name);
        self.metrics.corrupt += 1;
        Ok(None)
    }
    pub fn status(&self, revision: &str) -> Value {
        let m = &self.metrics;
        json!({"hits":m.hits,"pinReads":m.pin_reads,"remoteReads":m.remote_reads,"remoteBytes":m.remote_bytes,
            "evictions":m.evictions,"corrupt":m.corrupt,"prefetched":m.prefetched,"failures":m.failures,
            "revision":revision,"cacheBytes":self.used,"cacheLimit":self.quota,"cachedBlocks":self.entries.len()})
    }
}
