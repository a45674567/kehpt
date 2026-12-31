//! Resolve every input component relative to an open directory. All writes
//! happen in a private sibling until the entire output passes readback.
use anyhow::{Context, Result, ensure};
use oml_rust::wire::Record;
use rustix::fs::{self as at, Mode, OFlags, RenameFlags};
use sha2::{Digest, Sha256, Sha512};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

#[derive(Debug)]
pub struct OutputStep(pub &'static str);
impl std::fmt::Display for OutputStep {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Output {}", self.0)
    }
}

pub const LIMIT: u64 = 16 * 1024 * 1024;

fn beneath(root: &Path, path: &Path, directory: bool) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW;
    let mut fd = at::open(root, flags | OFlags::DIRECTORY, Mode::empty())?;
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            anyhow::bail!("Invalid relative input")
        };
        let mode = if directory || parts.peek().is_some() {
            flags | OFlags::DIRECTORY
        } else {
            flags
        };
        fd = at::openat(&fd, name, mode, Mode::empty())?;
    }
    Ok(File::from(fd))
}

pub fn directory(root: &Path, path: &Path) -> Result<File> {
    beneath(root, path, true)
}

pub fn open(root: &Path, path: &Path) -> Result<File> {
    let file = beneath(root, path, false)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Expected a regular file with one link"
    );
    Ok(file)
}

pub fn read(root: &Path, path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    open(root, path)?.take(LIMIT + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "Metadata exceeds 16 MiB");
    Ok(data)
}

pub fn write(root: &Path, name: &str, data: &[u8]) -> Result<()> {
    ensure!(data.len() as u64 <= LIMIT, "Metadata exceeds 16 MiB");
    let mut output = File::create_new(root.join(name))?;
    output.write_all(data)?;
    output.sync_all()?;
    ensure!(
        read(root, Path::new(name))? == data,
        "Metadata readback changed"
    );
    Ok(())
}

#[derive(PartialEq)]
pub struct Hashes {
    pub sha256: String,
    pub sha512: Option<[u8; 64]>,
}
impl Hashes {
    pub fn check(&self, record: &Record) -> Result<()> {
        ensure!(
            record.get("sha256") == self.sha256,
            "Payload SHA-256 mismatch"
        );
        if let Some(expected) = record.values("sha512").next() {
            ensure!(self.extra_hex()? == expected, "Payload SHA-512 mismatch");
        }
        Ok(())
    }

    pub fn extra_hex(&self) -> Result<String> {
        use std::fmt::Write as _;
        let mut buf = String::with_capacity(128);
        for byte in self.sha512.as_ref().context("Missing SHA-512")? {
            write!(buf, "{byte:02x}")?;
        }
        Ok(buf)
    }
}

pub fn digest(mut source: File, size: u64, sha512: bool, mut sink: impl Write) -> Result<Hashes> {
    ensure!(source.metadata()?.len() == size, "Size mismatch");
    let mut left = size;
    let mut primary = Sha256::new();
    let mut extra = sha512.then(Sha512::new);
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        left = left
            .checked_sub(n as u64)
            .context("File grew during transfer")?;
        primary.update(&buf[..n]);
        if let Some(hash) = &mut extra {
            hash.update(&buf[..n]);
        }
        sink.write_all(&buf[..n]).context(OutputStep("write"))?;
    }
    ensure!(left == 0, "Short read");
    Ok(Hashes {
        sha256: format!("{:x}", primary.finalize()),
        sha512: extra.map(|h| h.finalize().into()),
    })
}

// Copy a validated portable key to the same relative location. MHL always
// needs SHA-512 for C4, even if the source declared only SHA-256.
pub fn copy(root: &Path, stage: &Path, key: &str, size: u64, extra: bool) -> Result<Hashes> {
    let path = Path::new(key);
    let source = open(root, path)?;
    copy_open(source, stage, path, size, extra)
}

pub fn copy_open(
    source: File,
    stage: &Path,
    path: &Path,
    size: u64,
    extra: bool,
) -> Result<Hashes> {
    let hashes = stage_open(stage, path, |sink| digest(source, size, extra, sink))?;
    let saved = open(stage, path)
        .and_then(|file| digest(file, size, extra, std::io::sink()))
        .context(OutputStep("readback"))?;
    if hashes != saved {
        return Err(anyhow::anyhow!("Staged payload changed").context(OutputStep("readback")));
    }
    Ok(hashes)
}

// Keep the observed source digest separate from destination readback.
// The stream callback can inject synchronous writer errors in tests.
pub fn stage_open(
    stage: &Path,
    path: &Path,
    stream: impl FnOnce(&mut File) -> Result<Hashes>,
) -> Result<Hashes> {
    let output = stage.join(path);
    fs::create_dir_all(output.parent().context("No data parent")?).context(OutputStep("create"))?;
    let mut sink = File::create_new(output).context(OutputStep("create"))?;
    let hashes = stream(&mut sink)?;
    sink.sync_all().context(OutputStep("sync"))?;
    Ok(hashes)
}

pub fn transfer(root: &Path, stage: Option<&Path>, list: &oml_rust::List) -> Result<()> {
    for (path, (_, record)) in super::files_in(list) {
        let size = record.get("size").parse()?;
        let extra = !record.get("sha512").is_empty();
        let hashes = if let Some(dest) = stage {
            copy(root, dest, path, size, extra)?
        } else {
            digest(open(root, Path::new(path))?, size, extra, std::io::sink())?
        };
        hashes.check(record)?;
    }
    Ok(())
}

pub fn external(root: &Path, dir: &Path) -> Result<PathBuf> {
    ensure!(
        root.symlink_metadata()?.is_dir(),
        "Expected a real input directory"
    );
    let parent = dir.canonicalize()?;
    ensure!(
        parent.is_dir() && !parent.starts_with(root.canonicalize()?),
        "OUTPUT must be outside the source"
    );
    Ok(parent)
}

pub fn publish<T>(root: &Path, dest: &Path, op: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let target = std::path::absolute(dest)?;
    let parent = external(root, target.parent().context("Missing output parent")?)?;
    publish_under(&parent, &target, op)
}

// The caller has checked the canonical output parent against every input root.
pub fn publish_under<T>(
    parent: &Path,
    target: &Path,
    op: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let path = parent.join(target.file_name().context("Missing output name")?);
    ensure!(
        matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "OUTPUT requires an unused destination"
    );
    let temp = tempfile::tempdir_in(parent)?;
    let result = op(temp.path())?;
    at::renameat_with(at::CWD, temp.path(), at::CWD, &path, RenameFlags::NOREPLACE)
        .context("OUTPUT could not be published without replacement")?;
    // Relinquish cleanup of the old name after the atomic move.
    let _ = temp.keep();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn destination_appearing_during_transfer_is_untouched() -> Result<()> {
        let root = tempfile::tempdir()?;
        let target = root.path().join("target");
        let source = root.path().join("source");
        fs::create_dir(&source)?;
        let mut inode = None;
        let outcome = publish(&source, &target, |stage| {
            write(stage, "file", b"staged")?;
            fs::create_dir(&target)?;
            inode = Some(target.metadata()?.ino());
            Ok(())
        });
        assert!(outcome.is_err());
        assert_eq!(Some(target.metadata()?.ino()), inode);
        assert_eq!(fs::read_dir(target)?.count(), 0);
        assert_eq!(fs::read_dir(root.path())?.count(), 2);
        Ok(())
    }
}
