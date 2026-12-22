//! Read-only storage transport. Remote reads require a named rclone remote.
//! The cache holds untrusted bytes until both file and manifest checks pass.
use crate::{
    backup, costs, files,
    manifest::Package,
    vault::{Vault, summary},
};
use anyhow::{Context, Result, ensure};
use clap::Args;
use oml_rust::wire::Record;
use rustix::fs::{FlockOperation, Mode, OFlags, fcntl_setfl, flock, open};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Args)]
pub struct Pull {
    remote: String,
    prefix: String,
    #[arg(long)]
    budget: u64,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    expect: Option<String>,
    #[arg(long,default_value_t=costs::BLOCK,value_parser=clap::value_parser!(u64).range(65536..=costs::BLOCK))]
    part_bytes: u64,
}

// Bound output independently of the remote's declared size. Always reap the
// process, including on timeout or when a malformed backend returns too much.
fn command(args: &[&str], key: Option<&str>, limit: u64, timeout: Duration) -> Result<Vec<u8>> {
    let mut child = Command::new("rclone")
        .args(args)
        .args(["--retries", "1", "--low-level-retries", "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Start rclone")?;
    let result = (|| {
        let mut input = child.stdin.take().context("Remote input")?;
        if let Some(name) = key {
            writeln!(input, "{name}")?;
        }
        drop(input);
        let mut out = child.stdout.take().context("Remote output")?;
        fcntl_setfl(&out, OFlags::NONBLOCK)?;
        let start = Instant::now();
        let mut data = Vec::new();
        let mut buf = vec![0; 65536];
        loop {
            ensure!(start.elapsed() < timeout, "Remote read timed out");
            match out.read(&mut buf) {
                Ok(0) => {
                    if let Some(status) = child.try_wait()? {
                        ensure!(
                            status.success(),
                            "Remote read failed. Check access and retry."
                        );
                        return Ok(data);
                    }
                }
                Ok(n) => {
                    ensure!(
                        data.len() as u64 + n as u64 <= limit,
                        "Oversized remote response"
                    );
                    data.extend_from_slice(&buf[..n]);
                    continue;
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(e.into()),
            }
            thread::sleep(Duration::from_millis(2));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

pub(super) struct Source<'a> {
    pub(super) vault: &'a Vault,
    pub(super) root: String,
}
impl Source<'_> {
    fn size(&self, key: &str) -> Result<u64> {
        costs::reserve(self.vault, "stat", 0)?;
        let raw = command(
            &["lsjson", "--stat", &format!("{}/{key}", self.root)],
            None,
            1024 * 1024,
            Duration::from_secs(600),
        )?;
        let obj: Value = serde_json::from_slice(&raw)?;
        ensure!(obj["IsDir"] == false, "Expected a regular remote object");
        obj["Size"].as_u64().context("Unknown remote object size")
    }
    fn read(&self, key: &str, offset: u64, size: u64) -> Result<Vec<u8>> {
        self.read_with_timeout(key, offset, size, Duration::from_secs(600))
    }
    pub(super) fn read_with_timeout(
        &self,
        key: &str,
        offset: u64,
        size: u64,
        timeout: Duration,
    ) -> Result<Vec<u8>> {
        costs::reserve(
            self.vault,
            if key == "Project.ml" {
                "manifest"
            } else {
                "media"
            },
            size,
        )?;
        let data = command(
            &[
                "cat",
                &self.root,
                "--files-from-raw",
                "-",
                "--no-traverse",
                "--offset",
                &offset.to_string(),
                "--count",
                &size.to_string(),
            ],
            Some(key),
            size,
            timeout,
        )?;
        ensure!(
            data.len() as u64 == size,
            "Incomplete remote range. Retry the pull."
        );
        Ok(data)
    }
    fn manifest(&self) -> Result<Vec<u8>> {
        let size = self.size("Project.ml")?;
        ensure!(
            (1..=16 * 1024 * 1024).contains(&size),
            "Invalid remote list size"
        );
        self.read("Project.ml", 0, size)
    }
}

pub(super) fn append(path: &Path) -> Result<File> {
    let file = File::from(open(
        path,
        OFlags::CREATE
            | OFlags::APPEND
            | OFlags::WRONLY
            | OFlags::CLOEXEC
            | OFlags::NOFOLLOW
            | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    )?);
    let meta = file.metadata()?;
    ensure!(meta.is_file() && meta.nlink() == 1, "Unsafe cache file");
    Ok(file)
}

#[derive(Default)]
struct Progress {
    downloaded: u64,
    reused: u64,
    parts: u64,
}

fn stage(
    source: &Source<'_>,
    cache: &Path,
    dir: &Path,
    record: &Record<'_>,
    block: u64,
    m: &mut Progress,
) -> Result<()> {
    let key = record.get("path");
    let digest = record.get("sha256");
    let size = record.get("size").parse::<u64>()?;
    ensure!(source.size(key)? == size, "Remote object size changed");
    let part = cache.join(digest);
    let mut out = append(&part)?;
    let mut offset = out.metadata()?.len();
    ensure!(offset <= size, "Oversized staged file");
    m.reused += offset;
    while offset < size {
        let bytes = (size - offset).min(block);
        out.write_all(&source.read(key, offset, bytes)?)?;
        out.sync_all()?;
        offset += bytes;
        m.downloaded += bytes;
        m.parts += 1;
    }
    drop(out);
    let target = dir.join(key);
    let parent = target.parent().context("Invalid media path")?;
    fs::create_dir_all(parent)?;
    let mut dest = File::create_new(target)?;
    if let Err(err) = files::verify_named(cache, digest, record, &mut dest) {
        if err.downcast_ref::<std::io::Error>().is_none() {
            fs::remove_file(part)?;
        }
        return Err(err);
    }
    Ok(())
}

pub fn pull(v: &Vault, options: &Pull) -> Result<Value> {
    let source = Source {
        vault: v,
        root: backup::remote_root(&options.remote, &options.prefix)?,
    };
    if let Some(seal) = &options.expect {
        ensure!(
            seal.len() == 64
                && seal
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "Expected a lowercase SHA-256"
        );
    }
    let raw = source.manifest()?;
    let p = Package::decode(&raw)?;
    ensure!(
        options.expect.as_ref().is_none_or(|s| s == &p.seal),
        "Unexpected remote manifest"
    );
    let mut records: Vec<_> = p.files().map(|(_, r)| r).collect();
    records.sort_unstable_by_key(|r| r.get("path"));
    let mut sizes = records
        .iter()
        .map(|r| r.get("size").parse::<u64>())
        .collect::<Result<Vec<_>, _>>()?;
    let block = options.part_bytes;
    let len = raw.len() as u64;
    if options.dry_run {
        let mut result = summary(&p, "estimate");
        result["manifestSha256"] = json!(p.seal);
        result["byteBudgetOk"] = json!(p.bytes <= options.budget);
        result["objects"] = Value::Array(
            records
                .iter()
                .map(
                    |f| json!({"path":f.get("path"),"size":f.get("size"),"sha256":f.get("sha256")}),
                )
                .collect(),
        );
        result["coldPull"] = costs::quote(v, len, 2, &sizes, block)?;
        return Ok(result);
    }
    ensure!(p.bytes <= options.budget, "Transfer exceeds byte budget");
    let staging = v.root.join("staging");
    let cache = staging.join(format!("pull-{}", p.seal));
    files::mkdir(&cache)?;
    let lock = append(&cache.join("job.lock"))?;
    flock(&lock, FlockOperation::LockExclusive)?;
    let temp = tempfile::tempdir_in(&staging)?;
    let mut m = Progress::default();
    if v.has(p.revision)? {
        m.reused = p.bytes;
    } else {
        for (r, size) in records.iter().zip(&mut sizes) {
            let part = cache.join(r.get("sha256"));
            if part.try_exists()? {
                let bytes = files::regular(&cache, Path::new(r.get("sha256")))?
                    .metadata()?
                    .len();
                *size = size.checked_sub(bytes).context("Oversized staged file")?;
            }
        }
        let quote = costs::quote(v, len, 1, &sizes, block)?;
        ensure!(
            quote.is_null() || quote["withinLimit"] == true,
            "Monthly pull limit exceeded"
        );
        for r in &records {
            stage(&source, &cache, temp.path(), r, block, &mut m)?;
        }
        ensure!(
            source.manifest()? == raw,
            "Remote manifest changed during transfer"
        );
    }
    let mut result = {
        let _lock = v.exclusive()?;
        v.publish_locked(&p, temp.path(), None)?
    };
    for r in &records {
        let path = cache.join(r.get("sha256"));
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    files::sync_dir(&cache)?;
    result["manifestSha256"] = json!(p.seal);
    result["pinned"] = json!(true);
    result["downloadedBytes"] = json!(m.downloaded);
    result["reusedBytes"] = json!(m.reused);
    result["partsRead"] = json!(m.parts);
    Ok(result)
}
