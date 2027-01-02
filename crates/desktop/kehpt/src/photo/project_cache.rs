//! Disposable project previews. A full or damaged cache must never prevent
//! viewing an available original. Cull and indexed-library files stay separate.
use super::{decode, jpeg, preview, preview_name};
use crate::preview_time::Stages;
use crate::storage::{atomic, home, stamp, within};
use anyhow::{ensure, Result};
use image::{codecs::jpeg::JpegDecoder, DynamicImage, ImageDecoder};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

const MAGIC: &[u8; 4] = b"KHT1";

fn slot(home: &Path, name: &str) -> Option<PathBuf> {
    let dir = home.join("darkroom");
    if home.is_symlink() || dir.is_symlink() {
        return None;
    }
    within(&dir, &dir.join(format!("{name}.khp"))).ok()
}

fn checksum(name: &str, jpeg: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(MAGIC)
        .chain_update(name)
        .chain_update(jpeg)
        .finalize()
        .into()
}

fn read(path: &Path, name: &str, edge: u32) -> Option<Vec<u8>> {
    // A previous release wrote plain JPEGs. Reuse intact ones in place,
    // without making a second copy or relabelling them as checksummed.
    let legacy = !path.try_exists().ok()?;
    let path = if legacy {
        path.with_extension("jpg")
    } else {
        path.to_owned()
    };
    let meta = path.symlink_metadata().ok()?;
    let limit = 65536 + 4 * u64::from(edge).pow(2);
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut file = fs::File::open(path).ok()?.take(limit + 1);
    let mut header = [0; 36];
    if !legacy {
        file.read_exact(&mut header).ok()?;
        if &header[..4] != MAGIC {
            return None;
        }
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    if file.limit() == 0 || !bytes.starts_with(&[0xff, 0xd8]) || !bytes.ends_with(&[0xff, 0xd9]) {
        return None;
    }
    if legacy {
        let decoder = JpegDecoder::new(Cursor::new(&bytes)).ok()?;
        let (w, h) = decoder.dimensions();
        if w.min(h) == 0 || w.max(h) > edge {
            return None;
        }
        DynamicImage::from_decoder(decoder).ok()?;
    } else if header[4..] != checksum(name, &bytes) {
        return None;
    }
    Some(bytes)
}

pub(crate) fn project_preview(path: &Path, edge: u32) -> Result<Vec<u8>> {
    render(path, edge, home().ok().as_deref())
}

pub(super) fn render(path: &Path, edge: u32, cache_home: Option<&Path>) -> Result<Vec<u8>> {
    timed(path, edge, cache_home, &mut Stages::default(), || Ok(()))
}

pub(crate) fn timed_preview(
    path: &Path,
    edge: u32,
    stages: &mut Stages,
    on_miss: impl FnOnce() -> Result<()>,
) -> Result<Vec<u8>> {
    timed(path, edge, home().ok().as_deref(), stages, on_miss)
}

/// Prepare pixels before the optional, lossy disk-cache encoding.
pub(crate) fn preview_rgb(
    path: &Path,
    edge: u32,
    stages: &mut Stages,
    on_miss: impl FnOnce() -> Result<()>,
) -> Result<image::RgbImage> {
    ensure!((64..=4096).contains(&edge), "Invalid preview size");
    on_miss()?;
    let source = decode(path)?;
    stages.decoded = true;
    stages.decode_us = stages.lap();
    let reduced = preview::resize(source, edge);
    stages.resize_us = stages.lap();
    Ok(reduced)
}

fn timed(
    path: &Path,
    edge: u32,
    cache_home: Option<&Path>,
    stages: &mut Stages,
    on_miss: impl FnOnce() -> Result<()>,
) -> Result<Vec<u8>> {
    ensure!((64..=4096).contains(&edge), "Invalid preview size");
    let before = stamp(path)?;
    let name = preview_name(path, edge, before, None)?;
    let cache = cache_home.and_then(|dir| slot(dir, &name));
    if let Some(bytes) = cache.as_ref().and_then(|p| read(p, &name, edge)) {
        ensure!(stamp(path)? == before, "Original changed during preview");
        stages.lookup_us += stages.lap();
        stages.disk_hit = true;
        return Ok(bytes);
    }

    stages.lookup_us += stages.lap();
    let reduced = preview_rgb(path, edge, stages, on_miss)?;
    let bytes = jpeg(&reduced, 85)?;
    ensure!(stamp(path)? == before, "Original changed during preview");
    if let Some(dest) = cache {
        let mut entry = Vec::with_capacity(36 + bytes.len());
        entry.extend_from_slice(MAGIC);
        entry.extend_from_slice(&checksum(&name, &bytes));
        entry.extend_from_slice(&bytes);
        // Publish only a complete entry. The caller already owns the JPEG
        // even if the cache is read-only or a concurrent writer wins.
        if let Some(dir) = dest.parent() {
            if fs::create_dir_all(dir).is_ok() && !dir.is_symlink() {
                let _ = atomic(&dest, &entry, true);
            }
        }
    }
    stages.store_us = stages.lap();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    #[test]
    fn repairs_changed_bytes_and_entries_from_another_original() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let first = dir.join("a.jpg");
        let second = dir.join("b.jpg");
        for path in [&first, &second] {
            RgbImage::from_pixel(80, 40, Rgb([27, 58, 160])).save(path)?;
        }
        let name = preview_name(&first, 64, stamp(&first)?, None)?;
        let a = slot(dir, &name).unwrap();
        let b = slot(dir, &preview_name(&second, 64, stamp(&second)?, None)?).unwrap();
        let expected = render(&first, 64, None)?;
        assert!(!a.exists());
        assert_eq!(render(&first, 64, Some(dir))?, expected);
        assert_eq!(render(&second, 64, Some(dir))?, expected);
        let intact = fs::read(&a)?;
        let mut damaged = intact.clone();
        let position = damaged.len() - 5;
        damaged[position] ^= 1;
        // A valid JPEG under the wrong key is a miss even with identical pixels.
        for bytes in [damaged, fs::read(b)?, vec![0; 4], vec![0; 100_000]] {
            fs::write(&a, &bytes)?;
            assert!(read(&a, &name, 64).is_none());
            assert_eq!(render(&first, 64, Some(dir))?, expected);
            assert_eq!(fs::read(&a)?, intact);
        }
        Ok(())
    }

    #[test]
    fn torn_and_oversized_legacy_images_are_skipped_without_rewriting_them() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let source = dir.join("large.jpg");
        RgbImage::new(240, 160).save(&source)?;
        let expected = render(&source, 64, None)?;
        let name = preview_name(&source, 64, stamp(&source)?, None)?;
        let entry = slot(dir, &name).unwrap();
        let legacy = entry.with_extension("jpg");
        fs::create_dir(dir.join("darkroom"))?;
        for bytes in [expected[..expected.len() - 2].to_vec(), fs::read(&source)?] {
            fs::write(&legacy, &bytes)?;
            assert_eq!(render(&source, 64, Some(dir))?, expected);
            assert_eq!(fs::read(&legacy)?, bytes);
            assert_eq!(read(&entry, &name, 64), Some(expected.clone()));
            fs::remove_file(&entry)?;
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn preview_never_follows_links_in_the_cache() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let source = dir.join("frame.jpg");
        RgbImage::new(64, 32).save(&source)?;
        let expected = render(&source, 64, None)?;
        let name = preview_name(&source, 64, stamp(&source)?, None)?;
        let cache = dir.join("darkroom");
        let dest = slot(dir, &name).unwrap();
        let other = dir.join("other");
        fs::create_dir(&other)?;
        symlink(&other, &cache)?;
        assert_eq!(render(&source, 64, Some(dir))?, expected);
        assert_eq!(fs::read_dir(&other)?.count(), 0);
        fs::remove_file(&cache)?;
        fs::create_dir(&cache)?;
        let target = other.join("private");
        fs::write(&target, b"private")?;
        symlink(&target, &dest)?;
        assert_eq!(render(&source, 64, Some(dir))?, expected);
        assert!(dest.is_symlink());
        assert_eq!(fs::read(&target)?, b"private");
        Ok(())
    }
}
