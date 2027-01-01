//! A plan lives beside the first attempt. Retries write fresh reports and
//! never run the renamer, duplicate search or suffix allocator again.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Exclusions {
    pub paired: Vec<PathBuf>,
    pub companions: Vec<PathBuf>,
    pub unselected: Vec<PathBuf>,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Choose a regular file"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Import list too large");
    Ok(bytes)
}

pub(super) fn filter(cmd: &Import, src: &Path, files: &mut Vec<PathBuf>) -> Result<Exclusions> {
    let mut excluded = Exclusions::default();
    let mut selected = vec![cmd.select.is_none(); files.len()];
    if let Some(path) = &cmd.select {
        let list = String::from_utf8(read(path, 8 << 20)?)?;
        for line in list.lines().filter(|s| !s.is_empty()) {
            let rel = Path::new(line);
            ensure!(
                rel.is_relative()
                    && !line.contains(':')
                    && !line
                        .split(['/', '\\'])
                        .any(|s| s.is_empty() || s.starts_with('.')),
                "Choose card-relative photo paths"
            );
            let file = within(src, &src.join(rel))?;
            let n = files
                .binary_search(&file)
                .map_err(|_| anyhow::anyhow!("Missing or unsupported selection: {line}"))?;
            ensure!(!selected[n], "Duplicate selection: {line}");
            selected[n] = true;
        }
        ensure!(selected.iter().any(|&b| b), "Select at least one photo");
        for (p, keep) in files.iter().zip(&selected) {
            if !keep {
                excluded.unselected.push(p.strip_prefix(src)?.to_owned());
            }
        }
    }
    if cmd.skip_paired_jpegs {
        for (raw, jpeg) in raw_jpeg_pairs(files, false)? {
            if selected[raw] && selected[jpeg] {
                selected[jpeg] = false;
                excluded
                    .paired
                    .push(files[jpeg].strip_prefix(src)?.to_owned());
                for role in Role::all(cmd.greycard).skip(1) {
                    if let Some(p) = role.existing(&files[jpeg])? {
                        excluded.companions.push(p.strip_prefix(src)?.to_owned());
                    }
                }
            }
        }
    }
    let mut keep = selected.into_iter();
    files.retain(|_| keep.next().unwrap_or(false));
    Ok(excluded)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    schema: u32,
    destination: PathBuf,
    backup: Option<PathBuf>,
    excluded: Exclusions,
    files: Vec<Record>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    source: PathBuf,
    primary: Option<PathBuf>,
    backup: Option<PathBuf>,
    hash: String,
    size: u64,
    when: String,
    exif: bool,
    matching: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    paired_next: bool,
}
const LIMIT: u64 = 64 << 20;
fn filename(bytes: &[u8]) -> String {
    format!("selection-{:x}.json", Sha256::digest(bytes))
}

// Bind Check to Copy without writing a manifest on a dry run. A new unrelated
// file on the card is harmless. A changed transfer, pairing or duplicate is not.
pub(super) fn review_id(
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
    items: &[Item],
    excluded: &Exclusions,
) -> Result<String> {
    let mut hash = Sha256::new();
    serde_json::to_writer(
        &mut hash,
        &(
            "kehpt-import-v1",
            src,
            dest,
            backup,
            &excluded.paired,
            &excluded.companions,
        ),
    )?;
    for item in items {
        if item.paired_next {
            hash.update(b"raw-jpeg-pair");
        }
        serde_json::to_writer(
            &mut hash,
            &(
                &item.source,
                &item.primary,
                &item.backup,
                &item.hash,
                item.size,
                item.status,
                item.kind,
            ),
        )?;
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn save(
    log: &Path,
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
    items: &[Item],
    excluded: Exclusions,
    greycard: bool,
) -> Result<PathBuf> {
    let mut files = Vec::new();
    for i in items {
        files.push(Record {
            source: i.source.strip_prefix(src)?.to_owned(),
            primary: i.primary.clone(),
            backup: i.backup.clone(),
            hash: i.hash.clone(),
            size: i.size,
            when: i.when.to_rfc3339(),
            exif: i.exif,
            matching: i.status == "matching-sidecar",
            paired_next: i.paired_next,
        });
    }
    let bytes = serde_json::to_vec(&Plan {
        schema: if greycard {
            3
        } else if items.iter().any(|i| i.paired_next) {
            2
        } else {
            1
        },
        destination: dest.to_owned(),
        backup: backup.map(Path::to_owned),
        excluded,
        files,
    })?;
    ensure!(bytes.len() as u64 <= LIMIT, "Selection manifest too large");
    let path = log.join(filename(&bytes));
    atomic(&path, &bytes, false)?;
    Ok(path)
}

pub(super) struct Batch {
    pub items: Vec<Item>,
    pub folders: std::collections::BTreeSet<PathBuf>,
    pub excluded: Exclusions,
    pub greycard: bool,
}
fn checked(root: &Path, path: &Path, image: bool, greycard: bool) -> Result<PathBuf> {
    let path = within(root, path)?;
    let rel = path.strip_prefix(root)?;
    let visible = |p: &Path| {
        p.components()
            .all(|s| !s.as_os_str().to_string_lossy().starts_with('.'))
    };
    let valid = if image {
        photo(rel) && visible(rel)
    } else if ext(rel) == "xmp" {
        visible(rel)
    } else {
        greycard && greycard_owner(rel).is_some_and(|(_, owner)| visible(&owner))
    };
    ensure!(valid, "Invalid file in import plan");
    Ok(path)
}

// A retry must not attach an unrelated edit to an original that has yet
// to be copied. Also reject a saved path redirected to another photo.
fn validate_greycard(items: &[Item]) -> Result<()> {
    for group in items.split_inclusive(|i| i.kind == "image") {
        let (image, edits) = group.split_last().context("Missing original")?;
        let mut roles = Vec::new();
        for edit in edits {
            let Some((role, owner)) = greycard_owner(&edit.source) else {
                ensure!(
                    edit.primary
                        .iter()
                        .chain(&edit.backup)
                        .all(|p| ext(p) == "xmp"),
                    "Invalid XMP destination"
                );
                continue;
            };
            ensure!(
                owner == image.source && !roles.contains(&role),
                "Invalid Greycard companion"
            );
            roles.push(role);
            for (target, original) in [
                (&edit.primary, &image.primary),
                (&edit.backup, &image.backup),
            ] {
                if let Some(path) = target {
                    let photo = original.as_ref().context("Missing Greycard original")?;
                    ensure!(
                        role.name(photo, None)? == *path,
                        "Greycard edit belongs to another photo"
                    );
                }
            }
        }
        for target in image.primary.iter().chain(&image.backup) {
            if target.try_exists()? {
                continue;
            }
            for role in Role::greycard() {
                let path = role.name(target, None)?;
                let saved = edits
                    .iter()
                    .any(|e| e.primary.as_ref() == Some(&path) || e.backup.as_ref() == Some(&path));
                ensure!(saved == roles.contains(&role) && (saved || !path.try_exists()?),
                    "Greycard edits changed for {}. Check the card and destination before resuming.", target.display());
            }
        }
    }
    Ok(())
}

pub(super) fn load(
    path: &Path,
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
    stop: &impl Fn() -> bool,
) -> Result<Batch> {
    let bytes = read(path, LIMIT)?;
    ensure!(
        path.file_name().and_then(|n| n.to_str()) == Some(&filename(&bytes)),
        "Selection manifest changed or renamed"
    );
    let plan: Plan = serde_json::from_slice(&bytes)?;
    ensure!(
        plan.destination == dest
            && plan.backup.as_deref() == backup
            && (plan.schema == 3
                || plan.schema
                    == if plan.files.iter().any(|r| r.paired_next) {
                        2
                    } else {
                        1
                    }),
        "Supply the original library and backup for this selection"
    );
    let mut items = vec![];
    let mut folders = std::collections::BTreeSet::new();
    let greycard = plan.schema == 3;
    let n = plan.files.len();
    for (index, r) in plan.files.into_iter().enumerate() {
        preflight(stop)?;
        ensure!(r.source.is_relative(), "Invalid source");
        let image = photo(&r.source);
        let source = checked(src, &src.join(&r.source), image, greycard)?;
        ensure!(
            source.is_file() && source.metadata()?.len() == r.size && digest(&source)? == r.hash,
            "Source changed or missing: {}",
            r.source.display()
        );
        let mut primary = r
            .primary
            .map(|p| checked(dest, &p, image, greycard))
            .transpose()?;
        ensure!(!image || primary.is_some(), "Missing primary destination");
        let mut status = "image-skipped";
        if let Some(p) = &primary {
            if p.try_exists()? {
                ensure!(p.is_file(), "Invalid destination");
                if digest(p)? == r.hash {
                    status = if image {
                        "duplicate"
                    } else {
                        "matching-sidecar"
                    };
                } else {
                    ensure!(!image, "Library photo changed: {}", p.display());
                    primary = None;
                }
            } else if r.matching && !image {
                primary = None;
            } else {
                status = "new";
                if image {
                    folders.insert(p.parent().context("Invalid destination")?.to_owned());
                }
            }
        }
        ensure!(
            r.backup.is_some() == backup.is_some(),
            "Missing backup destination"
        );
        let second = r
            .backup
            .zip(backup)
            .map(|(p, b)| checked(b, &p, image, greycard))
            .transpose()?;
        if let Some(p) = &second {
            ensure!(
                !p.try_exists()? || (p.is_file() && digest(p)? == r.hash),
                "Backup conflict: {}",
                p.display()
            );
        }
        items.push(Item {
            source,
            primary,
            backup: second,
            status,
            hash: r.hash,
            size: r.size,
            when: DateTime::parse_from_rfc3339(&r.when)?.with_timezone(&Local),
            exif: r.exif,
            paired_next: r.paired_next,
            kind: if image { "image" } else { "sidecar" },
        });
        progress("Checking saved selection", index + 1, n, 0);
    }
    ensure!(
        items.last().is_some_and(|i| i.kind == "image"),
        "Incomplete selection"
    );
    pairs::validate(&items)?;
    if greycard {
        validate_greycard(&items)?;
    }
    Ok(Batch {
        items,
        folders,
        greycard,
        excluded: plan.excluded,
    })
}
