//! Read-only mapped media. Block cache data is disposable and never promotes
//! a partial download to a complete offline pin.
mod cache;
mod http;
mod map;

use crate::{backup, files, transfer, vault::Vault};
use anyhow::{Context, Result, ensure};
use cache::Cache;
use clap::{Args, Subcommand};
use map::Map;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::Semaphore;

#[derive(Subcommand)]
pub enum Action {
    /// Create a verified read-only block map without changing the package.
    DriveMap {
        manifest: PathBuf,
        output: PathBuf,
        #[arg(long,default_value_t=4*1024*1024,value_parser=clap::value_parser!(u64).range(65536..=crate::costs::BLOCK))]
        block_bytes: u64,
    },
    /// Preload or verify a working set, expanding to whole mapped blocks.
    DriveWarm {
        #[command(flatten)]
        source: Origin,
        path: String,
        #[arg(long, default_value_t = 0)]
        offset: u64,
        #[arg(long)]
        length: Option<u64>,
    },
    /// Serve verified ranges over private loopback or a read-only mount.
    Drive {
        #[command(flatten)]
        source: Origin,
        #[arg(long, conflicts_with = "offline")]
        read_ahead: bool,
        #[arg(long)]
        mountpoint: Option<PathBuf>,
        #[arg(long, requires = "mountpoint")]
        execute: bool,
    },
}

#[derive(Args)]
pub struct Origin {
    remote: String,
    prefix: String,
    index: PathBuf,
    /// Trusted SHA-256 of the complete drive map.
    #[arg(long)]
    expect: String,
    #[arg(long)]
    cache_bytes: u64,
    /// Never read from the origin, even after a cache miss.
    #[arg(long)]
    offline: bool,
}

struct Drive {
    map: Map,
    identity: String,
    sizes: BTreeMap<String, u64>,
    revision: String,
    origin: String,
    pin: Option<PathBuf>,
    offline: bool,
    cache: Mutex<Cache>,
    // Only misses wait for the remote reader. Requests served by the cache
    // remain independent of a disconnected or slow storage provider.
    fetch: Mutex<Vault>,
    prefetch: Option<Arc<Semaphore>>,
}

impl Drive {
    fn open(v: &Vault, o: &Origin, ahead: bool) -> Result<Self> {
        ensure!(!ahead || !o.offline, "Offline drives cannot prefetch");
        let origin = backup::remote_root(&o.remote, &o.prefix)?;
        let map = Map::load(&o.index, &o.expect)?;
        ensure!(
            o.cache_bytes >= map.block_bytes,
            "Cache must hold at least one block"
        );
        let (revision, sizes) = map.validate()?;
        let seal = files::sha(map.manifest.as_bytes());
        let pinned =
            v.db.prepare("SELECT 1 FROM revisions WHERE rev=? AND seal=?")?
                .exists([&revision, &seal])?;
        let pin = pinned.then(|| v.root.join("packages").join(seal));
        let cache = Cache::open(&v.root, &origin, o.cache_bytes)?;
        let prefetch = (ahead && !pinned).then(|| Arc::new(Semaphore::new(1)));
        Ok(Self {
            map,
            identity: o.expect.clone(),
            sizes,
            revision,
            origin,
            pin,
            offline: o.offline,
            cache: Mutex::new(cache),
            fetch: Mutex::new(Vault::open(&v.root)?),
            prefetch,
        })
    }
    fn cache(&self) -> Result<MutexGuard<'_, Cache>> {
        self.cache
            .lock()
            .map_err(|_| anyhow::anyhow!("Drive cache unavailable"))
    }
    fn status(&self) -> Result<Value> {
        Ok(self.cache()?.status(&self.revision))
    }

    fn block(&self, key: &str, number: u64, speculative: bool) -> Result<Option<Vec<u8>>> {
        let block = self.map.block_bytes;
        let offset = number.checked_mul(block).context("Invalid offset")?;
        let total = *self.sizes.get(key).context("Unknown file")?;
        ensure!(offset < total, "Outside file");
        let size = block.min(total - offset);
        let digest = &self.map.hashes[key][usize::try_from(number)?];
        if let Some(pin) = &self.pin {
            let mut src = files::regular(pin, Path::new(key))?;
            ensure!(src.metadata()?.len() == total, "Damaged offline pin");
            src.seek(SeekFrom::Start(offset))?;
            let mut data = vec![0; usize::try_from(size)?];
            src.read_exact(&mut data)?;
            ensure!(files::sha(&data) == *digest, "Damaged offline pin");
            self.cache()?.metrics.pin_reads += 1;
            return Ok(Some(data));
        }
        let name = files::sha(format!("{}:{key}:{number}", self.identity).as_bytes());
        if !speculative && let Some(data) = self.cache()?.get(&name, size, digest)? {
            return Ok(Some(data));
        }
        let vault = self
            .fetch
            .lock()
            .map_err(|_| anyhow::anyhow!("Drive reader unavailable"))?;
        {
            let mut cache = self.cache()?;
            if speculative && !cache.spare(&name, size) {
                return Ok(None);
            }
            if let Some(data) = cache.get(&name, size, digest)? {
                return Ok(Some(data));
            }
        }
        let result = (|| {
            ensure!(!self.offline, "Block unavailable offline");
            let reader = transfer::Source {
                vault: &vault,
                root: self.origin.clone(),
            };
            let data = reader.read_with_timeout(key, offset, size, Duration::from_secs(20))?;
            ensure!(files::sha(&data) == *digest, "Changed remote block");
            let mut cache = self.cache()?;
            cache.store(name, &data)?;
            cache.metrics.remote_reads += 1;
            cache.metrics.remote_bytes += size;
            cache.metrics.prefetched += u64::from(speculative);
            Ok(Some(data))
        })();
        if result.is_err() {
            self.cache()?.metrics.failures += 1;
        }
        result
    }

    fn warm(&self, key: &str, offset: u64, length: Option<u64>) -> Result<Value> {
        let size = *self
            .sizes
            .get(key)
            .context("File is outside this project")?;
        let stop = if let Some(n) = length {
            offset.checked_add(n).context("Invalid preload range")?
        } else {
            size
        };
        ensure!(offset < stop && stop <= size, "Invalid preload range");
        let block = self.map.block_bytes;
        let first = offset / block;
        let after = stop.div_ceil(block);
        let start = first * block;
        let end = after.saturating_mul(block).min(size);
        ensure!(
            self.pin.is_some() || end - start <= self.cache()?.quota,
            "Selected blocks exceed the drive cache"
        );
        for i in first..after {
            self.block(key, i, false)?;
        }
        let mut result = self.status()?;
        result["path"] = json!(key);
        result["firstByte"] = json!(start);
        result["lastByte"] = json!(end - 1);
        result["readyBytes"] = json!(end - start);
        Ok(result)
    }
}

fn mount_args(v: &Vault, point: &Path) -> Result<Vec<String>> {
    let dest = point.canonicalize()?;
    ensure!(
        !dest.starts_with(&v.root) && dest.read_dir()?.next().is_none(),
        "Use an empty external mountpoint"
    );
    Ok([
        "rclone",
        "mount",
        ":http:",
        dest.to_str().context("Invalid mountpoint")?,
        "--read-only",
        "--vfs-cache-mode",
        "off",
        "--buffer-size",
        "0",
        "--vfs-read-chunk-size",
        "4M",
        "--vfs-read-chunk-size-limit",
        "4M",
    ]
    .map(str::to_owned)
    .into())
}

pub fn run(v: &Vault, action: &Action) -> Result<Value> {
    match action {
        Action::DriveMap {
            manifest,
            output,
            block_bytes,
        } => map::build(manifest, output, *block_bytes),
        Action::DriveWarm {
            source,
            path,
            offset,
            length,
        } => Drive::open(v, source, false)?.warm(path, *offset, *length),
        Action::Drive {
            source,
            read_ahead,
            mountpoint,
            execute,
        } => {
            let args = mountpoint.as_ref().map(|p| mount_args(v, p)).transpose()?;
            if args.is_some() && !execute {
                return Ok(
                    json!({"command":args,"source":"Private loopback URL set at execution"}),
                );
            }
            let drive = Arc::new(Drive::open(v, source, *read_ahead)?);
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?;
            runtime.block_on(http::serve(Arc::clone(&drive), args))?;
            drop(runtime);
            drive.status()
        }
    }
}
