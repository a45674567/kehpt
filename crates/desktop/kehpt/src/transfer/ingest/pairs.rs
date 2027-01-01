//! Match on the card before renaming. Selection never adds an unselected
//! member, and a pair cannot take a name already occupied by another capture.
use super::*;

pub(super) struct Frame<'a> {
    pub when: DateTime<Local>,
    pub data: Value,
    pub photo: PhotoCopy<'a>,
}

pub(super) fn scan<'a>(
    files: &'a [PathBuf],
    eligible: &HashSet<PathBuf>,
    cmd: &Import,
    stop: &impl Fn() -> bool,
) -> Result<Vec<Vec<Frame<'a>>>> {
    let mut partners = HashMap::new();
    let mut seconds = HashSet::new();
    if cmd.options.pair_raw_jpeg {
        for (raw, jpeg) in raw_jpeg_pairs(files, true)? {
            ensure!(
                eligible.contains(&files[raw]),
                "Ambiguous RAW+JPEG group near {}. Choose separate files instead.",
                files[raw].display()
            );
            partners.insert(raw, jpeg);
            seconds.insert(jpeg);
        }
    }
    let mut captures = Vec::new();
    let mut done = 0;
    progress("Reading photos and checksums", done, files.len(), 0);
    for index in 0..files.len() {
        if seconds.contains(&index) {
            continue;
        }
        let mut frames = Vec::new();
        for i in std::iter::once(index).chain(partners.remove(&index)) {
            preflight(stop)?;
            let path = &files[i];
            let data = exif(path);
            frames.push(Frame {
                when: date(path, &data)?,
                data,
                photo: PhotoCopy::read(path, !cmd.no_xmp, cmd.greycard)?,
            });
            done += 1;
            progress("Reading photos and checksums", done, files.len(), 0);
        }
        if let [raw, jpeg] = frames.as_slice() {
            let shared = |frame: &Frame| {
                frame
                    .photo
                    .companions
                    .iter()
                    .find(|c| c.role == Role::StemXmp)
                    .map(|c| c.hash.clone())
            };
            ensure!(
                raw.photo.hash != jpeg.photo.hash && shared(raw) == shared(jpeg),
                "Invalid pair or shared edits changed near {}. Check the card again.",
                files[index].display()
            );
        }
        captures.push(frames);
    }
    // RAW metadata controls the folder and sequence. Retain the actual
    // timestamp of each file for the scan log.
    captures.sort_by_key(|frames| frames[0].when);
    Ok(captures)
}

fn key(path: &Path) -> Result<PathBuf> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Invalid photo name")?;
    Ok(path.with_file_name(stem.to_lowercase()))
}

#[derive(Default)]
pub(super) struct Names {
    scanned: HashSet<PathBuf>,
    occupied: HashMap<PathBuf, HashSet<PathBuf>>,
}

impl Names {
    pub fn reserve(&mut self, path: &Path) -> Result<()> {
        self.occupied
            .entry(key(path)?)
            .or_default()
            .insert(path.to_owned());
        Ok(())
    }

    pub fn available(&mut self, first: &Path, second: Option<&Path>) -> Result<bool> {
        let folder = first.parent().context("Missing photo folder")?;
        if self.scanned.insert(folder.to_owned()) && folder.try_exists()? {
            for entry in fs::read_dir(folder)? {
                let path = entry?.path();
                if photo(&path) {
                    self.reserve(&path)?;
                }
            }
        }
        Ok(self.occupied.get(&key(first)?).is_none_or(|used| {
            used.iter()
                .all(|p| p == first || Some(p.as_path()) == second)
        }))
    }
}

// A second run may find both files or just one after a drive failure. Never
// silently split the pair, move existing images or attach new shared edits
// to an existing photo. A conflict leaves the entire plan unwritten.
pub(super) fn existing(
    frames: &[Frame],
    indexed: &HashMap<String, PathBuf>,
    ambiguous: &HashSet<String>,
    names: &mut Names,
    reserved: &HashMap<String, String>,
) -> Result<Option<Vec<Target>>> {
    let known = |frame: &Frame| indexed.get(&frame.photo.hash);
    let Some(anchor) = frames.iter().find_map(known) else {
        return Ok(None);
    };
    if frames.len() == 1 {
        return Ok(Some(vec![Target {
            image: anchor.clone(),
            edits: vec![],
        }]));
    }
    let mut targets = Vec::new();
    for frame in frames {
        let photo = &frame.photo;
        let desired = anchor.with_extension(photo.source.extension().unwrap());
        let image = known(frame).unwrap_or(&desired);
        ensure!(!ambiguous.contains(&photo.hash)
            && image.parent()==anchor.parent() && image.file_stem()==anchor.file_stem()
            && ext(image)==ext(photo.source),
            "A RAW+JPEG pair already has separate or ambiguous library copies. Check {} or import separately.", anchor.display());
        let mut edits = Vec::new();
        if known(frame).is_none() {
            ensure!(
                !image.try_exists()?
                    && !image.is_symlink()
                    && photo.accepts(image, reserved, &mut edits)?,
                "Cannot complete the pair beside {}. Check existing files and edits.",
                anchor.display()
            );
            for (c, output) in photo.companions.iter().zip(&edits) {
                ensure!(c.role != Role::StemXmp || output.is_file(),
                    "Shared XMP is missing beside {}. Review existing edits before adding its partner.",anchor.display());
            }
        }
        targets.push(Target {
            image: image.clone(),
            edits,
        });
    }
    ensure!(
        names.available(&targets[0].image, Some(&targets[1].image))?,
        "Another photo shares this pair's name. Check {} before importing.",
        anchor.display()
    );
    Ok(Some(targets))
}

pub(super) fn validate(items: &[Item]) -> Result<()> {
    let mut names = Names::default();
    let mut pending: Option<&Item> = None;
    for item in items {
        if item.kind != "image" {
            ensure!(!item.paired_next, "Invalid paired sidecar");
            continue;
        }
        if let Some(raw) = pending.take() {
            let matches = |a: &Path, b: &Path| {
                raw_photo(a)
                    && matches!(ext(b).as_str(), "jpg" | "jpeg")
                    && a.parent() == b.parent()
                    && a.file_stem() == b.file_stem()
            };
            ensure!(
                !item.paired_next && matches(&raw.source, &item.source),
                "Invalid saved RAW+JPEG pair"
            );
            for (first, second) in [(&raw.primary, &item.primary), (&raw.backup, &item.backup)] {
                if let (Some(a), Some(b)) = (first, second) {
                    ensure!(
                        matches(a, b) && names.available(a, Some(b))?,
                        "A saved pair now has a conflicting name. Check {} before resuming.",
                        a.display()
                    );
                }
            }
        } else if item.paired_next {
            pending = Some(item);
        }
    }
    ensure!(pending.is_none(), "Missing paired JPEG in import plan");
    Ok(())
}
