//! Vault writes stay inside operator-owned directories. Resolve every untrusted
//! media component relative to an open directory and never follow a link.
use anyhow::{Context, Result, ensure};
use rustix::fs::{Mode, OFlags, openat};
use sha2::{Digest, Sha256, Sha512};
use std::fs::{self, DirBuilder, File};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Component, Path, PathBuf};

pub fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

pub fn mkdir(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        match DirBuilder::new().mode(0o700).create(path) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
    }
    ensure!(
        path.symlink_metadata()?.is_dir(),
        "Unsafe directory {}",
        path.display()
    );
    Ok(())
}

pub fn external(root: &Path, path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let parent = absolute
        .parent()
        .context("Missing destination parent")?
        .canonicalize()?;
    let output = parent.join(absolute.file_name().context("Missing destination name")?);
    ensure!(!output.starts_with(root), "Choose an external directory");
    DirBuilder::new().mode(0o700).create(&output)?;
    sync_dir(&parent)?;
    Ok(output)
}

pub fn regular(root: &Path, relative: &Path) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut dir = rustix::fs::open(root, flags | OFlags::DIRECTORY, Mode::empty())?;
    let mut parts = relative.components().peekable();
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            anyhow::bail!("Expected a relative path")
        };
        let mode = if parts.peek().is_some() {
            flags | OFlags::DIRECTORY
        } else {
            flags
        };
        dir = openat(&dir, name, mode, Mode::empty())
            .with_context(|| format!("Open {}", relative.display()))?;
    }
    let file = File::from(dir);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Expected a single regular file {}",
        relative.display()
    );
    Ok(file)
}

pub fn read_list(path: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let file = std::path::absolute(path)?;
    let mut raw = Vec::new();
    regular(
        file.parent().context("Missing directory")?,
        Path::new(file.file_name().context("Missing list name")?),
    )?
    .take(LIMIT + 1)
    .read_to_end(&mut raw)?;
    ensure!(raw.len() as u64 <= LIMIT, "Oversized list");
    Ok(raw)
}

pub fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().context("Missing parent")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(data)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path)?;
    sync_dir(parent)
}

pub struct Hashes {
    pub size: u64,
    pub digest: String,
    pub extra: Option<String>,
}

pub fn stream(mut input: File, mut output: impl Write, size: u64, extra: bool) -> Result<Hashes> {
    let mut hash = Sha256::new();
    let mut second = extra.then(Sha512::new);
    let mut buf = vec![0; 1024 * 1024];
    let mut count = 0_u64;
    ensure!(input.metadata()?.len() == size, "File size differs");
    loop {
        let len = input.read(&mut buf)?;
        if len == 0 {
            break;
        }
        count += len as u64;
        ensure!(count <= size, "File grew while reading");
        hash.update(&buf[..len]);
        if let Some(h) = &mut second {
            h.update(&buf[..len]);
        }
        output.write_all(&buf[..len])?;
    }
    ensure!(count == size, "Short file read");
    Ok(Hashes {
        size: count,
        digest: format!("{:x}", hash.finalize()),
        extra: second.map(|s| format!("{:x}", s.finalize())),
    })
}

pub fn transfer(source: &Path, dest: &Path, record: &oml_rust::wire::Record<'_>) -> Result<()> {
    let relative = Path::new(record.get("path"));
    let target = dest.join(relative);
    let parent = target.parent().context("Missing file parent")?;
    let mut dir = dest.to_path_buf();
    for part in relative.parent().context("Invalid recovery path")? {
        dir.push(part);
        mkdir(&dir)?;
    }
    if !target.try_exists()? {
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        verify(source, record, &mut tmp)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&target)?;
    }
    verify(dest, record, std::io::sink())?;
    for folder in parent.ancestors().take_while(|p| p.starts_with(dest)) {
        sync_dir(folder)?;
    }
    Ok(())
}

pub fn verify(root: &Path, record: &oml_rust::wire::Record<'_>, output: impl Write) -> Result<()> {
    verify_named(root, record.get("path"), record, output)
}

pub fn verify_named(
    root: &Path,
    name: &str,
    record: &oml_rust::wire::Record<'_>,
    output: impl Write,
) -> Result<()> {
    let extra = record.get("sha512");
    let actual = stream(
        regular(root, Path::new(name))?,
        output,
        record.get("size").parse()?,
        !extra.is_empty(),
    )
    .with_context(|| format!("Verify {name}"))?;
    ensure!(
        actual.digest == record.get("sha256")
            && actual.extra.as_deref().unwrap_or_default() == extra,
        "MISMATCH {name}"
    );
    Ok(())
}

pub fn private(meta: &fs::Metadata) -> bool {
    meta.uid() == rustix::process::getuid().as_raw()
        && !Mode::from_raw_mode(meta.mode()).intersects(Mode::RWXG | Mode::RWXO)
}

pub fn private_root(path: &Path) -> Result<PathBuf> {
    if !path.try_exists()? {
        DirBuilder::new().mode(0o700).recursive(true).create(path)?;
    }
    let meta = fs::symlink_metadata(path)?;
    ensure!(
        meta.is_dir() && private(&meta),
        "Use a private workspace directory (0700)"
    );
    Ok(path.canonicalize()?)
}
