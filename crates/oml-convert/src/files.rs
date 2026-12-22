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

pub const LIMIT: u64 = 16 * 1024 * 1024;

fn open(root: &Path, path: &Path) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW;
    let mut fd = at::open(root, flags | OFlags::DIRECTORY, Mode::empty())?;
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            anyhow::bail!("Invalid relative input")
        };
        let mode = if parts.peek().is_some() {
            flags | OFlags::DIRECTORY
        } else {
            flags
        };
        fd = at::openat(&fd, name, mode, Mode::empty())?;
    }
    let file = File::from(fd);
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

fn verify(root: &Path, file: &Record, mut sink: impl Write) -> Result<()> {
    let mut source = open(root, Path::new(file.get("path")))?;
    let size = file.get("size").parse::<u64>()?;
    ensure!(source.metadata()?.len() == size, "Size mismatch");
    let mut left = size;
    let mut primary = Sha256::new();
    let mut extra = (!file.get("sha512").is_empty()).then(Sha512::new);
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
        sink.write_all(&buf[..n])?;
    }
    ensure!(
        left == 0 && format!("{:x}", primary.finalize()) == file.get("sha256"),
        "Payload SHA-256 mismatch"
    );
    if let Some(hash) = extra {
        ensure!(
            format!("{:x}", hash.finalize()) == file.get("sha512"),
            "Payload SHA-512 mismatch"
        );
    }
    Ok(())
}

pub fn transfer(root: &Path, stage: Option<&Path>, list: &oml_rust::List) -> Result<()> {
    for (_, record) in super::files_in(list).values() {
        if let Some(dest) = stage {
            let output = dest.join(record.get("path"));
            fs::create_dir_all(output.parent().context("No data parent")?)?;
            let mut sink = File::create_new(output)?;
            verify(root, record, &mut sink)?;
            sink.sync_all()?;
            verify(dest, record, std::io::sink())?;
        } else {
            verify(root, record, std::io::sink())?;
        }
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
    let path = parent.join(target.file_name().context("Missing output name")?);
    ensure!(
        matches!(path.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "OUTPUT requires an unused destination"
    );
    let temp = tempfile::tempdir_in(&parent)?;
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
