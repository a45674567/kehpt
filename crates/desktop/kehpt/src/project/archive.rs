//! Append-only project snapshots. Files are addressed by content and a
//! snapshot is published only after the transfer has been verified.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(clap::Args)]
pub(super) struct Options {
    /// Project folder, or a trusted snapshot JSON file with --restore.
    source: PathBuf,
    /// Existing archive parent, or a separate restore folder with --restore.
    destination: PathBuf,
    #[arg(long)]
    restore: bool,
    /// Transfer the files in the reviewed plan.
    #[arg(long, requires = "expect")]
    write: bool,
    #[arg(long, requires = "write")]
    expect: Option<String>,
}

const FORMAT: &str = "kehpt.archive/1";
const LIMIT: u64 = 128 << 20;

#[derive(Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Record {
    bytes: u64,
    sha256: String,
}
type Files = BTreeMap<String, Record>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: String,
    created: String,
    files: Files,
}

fn id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn number(path: &Path) -> Result<(u32, &str)> {
    let (n, digest) = file_name(path)?
        .strip_suffix(".json")
        .and_then(|s| s.split_once('-'))
        .context("Invalid snapshot filename")?;
    ensure!(
        n.len() == 8 && n.bytes().all(|b| b.is_ascii_digit()) && id(digest),
        "Invalid snapshot name"
    );
    Ok((n.parse()?, digest))
}

// Validate names independently of the host platform before joining any
// untrusted manifest key to the destination.
fn safe_path(name: &str) -> bool {
    name.split('/').all(|part| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.contains(['\\', ':', '\0'])
            && (!part.starts_with('.') || matches!(part, ".kehpt" | ".greycard"))
    }) && name != ".kehpt/write.lock"
}

fn read_snapshot(path: &Path) -> Result<Snapshot> {
    let (_, expected) = number(path)?;
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Missing snapshot file"
    );
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= LIMIT && hash(&data) == expected,
        "Snapshot is damaged or renamed"
    );
    let snapshot: Snapshot = serde_json::from_slice(&data)?;
    ensure!(
        snapshot.format == FORMAT && !snapshot.files.is_empty(),
        "Unsupported or empty snapshot"
    );
    for (name, record) in &snapshot.files {
        ensure!(
            safe_path(name) && id(&record.sha256),
            "Invalid archive entry: {name}"
        );
    }
    Ok(snapshot)
}

fn latest(store: &Path) -> Result<Option<PathBuf>> {
    if !store.try_exists()? {
        return Ok(None);
    }
    ensure!(
        store.is_dir() && !store.is_symlink(),
        "Invalid archive folder"
    );
    for child in fs::read_dir(store)? {
        let path = child?.path();
        ensure!(
            matches!(
                file_name(&path)?,
                "objects" | "snapshots" | "archive.lock" | ".DS_Store"
            ) && !path.is_symlink(),
            "Choose a dedicated archive location"
        );
    }
    let dir = within(store, &store.join("snapshots"))?;
    let mut last = None;
    if dir.try_exists()? {
        for child in fs::read_dir(dir)? {
            let path = child?.path();
            if file_name(&path)?.starts_with('.') {
                continue;
            }
            number(&path)?;
            ensure!(!path.is_symlink() && path.is_file(), "Invalid snapshot");
            if last.as_ref().is_none_or(|p| p < &path) {
                last = Some(path);
            }
        }
    }
    Ok(last)
}

fn object(store: &Path, record: &Record) -> Result<PathBuf> {
    let key = &record.sha256;
    within(store, &store.join("objects").join(&key[..2]).join(key))
}

fn verify(path: &Path, record: &Record) -> Result<()> {
    ensure!(
        !path.is_symlink()
            && path.is_file()
            && path.metadata()?.len() == record.bytes
            && digest(path)? == record.sha256,
        "Missing or different file: {}",
        path.display()
    );
    Ok(())
}

fn inventory(
    dir: &Path,
    restoring: bool,
    check: &impl Fn() -> Result<()>,
) -> Result<(Files, usize)> {
    let mut paths = Vec::new();
    let mut excluded = 0;
    let mut walk = walkdir::WalkDir::new(dir)
        .min_depth(1)
        .follow_links(false)
        .into_iter();
    while let Some(entry) = walk.next() {
        check()?;
        let entry = entry?;
        let path = entry.path();
        let leaf = file_name(path)?;
        let name = relative(path.strip_prefix(dir)?)?;
        let kind = entry.file_type();
        ensure!(
            !kind.is_symlink(),
            "Remove symbolic links from the selection: {name}"
        );
        if leaf == ".DS_Store"
            || (!restoring
                && ((leaf.starts_with('.') && !matches!(leaf, ".kehpt" | ".greycard"))
                    || name == ".kehpt/write.lock"))
        {
            if kind.is_dir() {
                walk.skip_current_dir();
            }
            excluded += 1;
            continue;
        }
        ensure!(safe_path(&name), "Unsupported path: {name}");
        if kind.is_dir() {
            ensure!(
                !leaf.ends_with(".kehpt-archive"),
                "Keep archives outside the project"
            );
        } else {
            ensure!(kind.is_file(), "Expected a regular file: {name}");
            paths.push(name);
        }
    }
    let mut scan = Scan::new(
        if restoring {
            "Checking restore folder"
        } else {
            "Checking project files"
        },
        paths.len(),
    );
    let mut files = Files::new();
    let mut bytes = 0;
    for (i, name) in paths.into_iter().enumerate() {
        check()?;
        let path = within(dir, &dir.join(&name))?;
        let before = path.metadata()?.len();
        let sha256 = digest(&path)?;
        ensure!(
            path.metadata()?.len() == before,
            "File changed during review: {name}"
        );
        bytes += before;
        files.insert(
            name,
            Record {
                bytes: before,
                sha256,
            },
        );
        scan.update(i + 1, bytes);
    }
    Ok((files, excluded))
}

fn category(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if [".kehpt.json", ".xmp", ".gcd", ".gcd.other"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    {
        "edit"
    } else if name.starts_with(".kehpt/") {
        "project"
    } else if photo::photo(Path::new(name)) {
        "original"
    } else {
        "other"
    }
}

pub(super) fn run(opts: Options) -> Result<Value> {
    let dest = root(&opts.destination)?;
    let (dir, store, previous) = if opts.restore {
        ensure!(!opts.source.is_symlink(), "Choose a snapshot file directly");
        let path = absolute(&opts.source)?;
        let snapshots = path.parent().context("Missing snapshots folder")?;
        ensure!(
            file_name(snapshots)? == "snapshots",
            "Choose a file inside snapshots"
        );
        let store = snapshots.parent().context("Missing archive")?.to_path_buf();
        (dest.clone(), store, Some(path))
    } else {
        let dir = root(&opts.source)?;
        references::check_output(&dir, &dest)?;
        let store = within(
            &dest,
            &dest.join(format!("{}.kehpt-archive", file_name(&dir)?)),
        )?;
        let prior = latest(&store)?;
        (dir, store, prior)
    };
    ensure!(
        !file_name(&dir)?.ends_with(".kehpt-archive"),
        "Choose a project folder outside the archive"
    );
    ensure!(
        !dir.starts_with(&store) && !store.starts_with(&dir),
        "Keep project and archive folders separate"
    );
    let project_guard = transfer::Anchor::open(&dir)?;
    let archive_guard = transfer::Anchor::existing(&store)?;
    let stop = transfer::stop_token();
    let check = || {
        ensure!(
            project_guard.current() && archive_guard.current(),
            "A folder changed or disconnected. Reconnect and check again."
        );
        if stop() {
            return Err(transfer::stopped(
                "Stopped between files. Check again to reuse verified copies.",
            ));
        }
        Ok(())
    };
    let prior = previous.as_deref().map(read_snapshot).transpose()?;
    let (local, excluded) = inventory(&dir, opts.restore, &check)?;
    let old = prior.as_ref().map(|s| &s.files);
    let files = if opts.restore {
        old.context("Choose a snapshot")?
    } else {
        &local
    };
    ensure!(!files.is_empty(), "No files to archive");
    if opts.restore {
        for (name, record) in &local {
            ensure!(files.get(name) == Some(record), "Restore folder has unrelated or different files. Choose an empty folder. First difference: {name}");
        }
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let mut copies = Vec::new();
    let mut bytes = 0u64;
    let mut existing_originals = 0;
    let mut changed_edits = 0;
    let mut scan = Scan::new("Verifying archived files", files.len());
    for (i, (name, record)) in files.iter().enumerate() {
        check()?;
        let path = object(&store, record)?;
        let first = seen.insert(&record.sha256);
        let present = path.try_exists()?;
        if first && (opts.restore || present) {
            verify(&path, record)?;
        }
        let copy = if opts.restore {
            !local.contains_key(name)
        } else {
            first && !present
        };
        if copy {
            copies.push(name);
            bytes = bytes
                .checked_add(record.bytes)
                .context("Archive size overflow")?;
        }
        let kind = category(name);
        let state = if opts.restore {
            if copy {
                "Restore"
            } else {
                "Verified"
            }
        } else {
            match old.and_then(|list| list.get(name)) {
                None => "New",
                Some(previous) if previous != record => "Changed",
                _ => "Unchanged",
            }
        };
        if kind == "original" && (if opts.restore { !copy } else { present }) {
            existing_originals += 1;
        }
        if kind == "edit" && state == "Changed" {
            changed_edits += 1;
        }
        rows.push(json!({"path":name,"kind":kind,"state":state,"bytes":record.bytes,"copy":copy}));
        scan.update(i + 1, 0);
    }
    if let Some(old) = old.filter(|_| !opts.restore) {
        let mut scan = Scan::new("Checking earlier versions", old.len());
        for (i, (name, record)) in old.iter().enumerate() {
            if files.get(name) != Some(record) && seen.insert(&record.sha256) {
                check()?;
                verify(&object(&store, record)?, record)?;
            }
            if !files.contains_key(name) {
                rows.push(
                    json!({"path":name,"kind":category(name),"state":"Earlier only","copy":false}),
                );
            }
            scan.update(i + 1, 0);
        }
    }
    let plan = hash(&serde_json::to_vec(&(
        &dir,
        &store,
        &previous,
        opts.restore,
        files,
        &copies,
    ))?);
    let new_snapshot = !opts.restore && old != Some(files);
    let copy_count = copies.len();
    let mut snapshot = previous.clone();
    if opts.write {
        ensure!(
            opts.expect.as_ref() == Some(&plan),
            "Files or destination changed. Check again."
        );
        check()?;
        let _lock = if opts.restore {
            None
        } else {
            fs::create_dir_all(&store)?;
            let lock = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(within(&store, &store.join("archive.lock"))?)?;
            lock.try_lock().context("Archive is in use")?;
            ensure!(latest(&store)? == previous, "Archive changed. Check again.");
            Some(lock)
        };
        let guard = transfer::Anchor::open(&store)?;
        let mut progress = Scan::new("Copying and verifying files", copies.len());
        let mut done = 0;
        for (i, &name) in copies.iter().enumerate() {
            check()?;
            ensure!(guard.current(), "Archive disconnected");
            let record = &files[name];
            let local = within(&dir, &dir.join(name))?;
            let remote = object(&store, record)?;
            let (source, target) = if opts.restore {
                (remote, local)
            } else {
                (local, remote)
            };
            copy_verified(&source, &target, &record.sha256)?;
            done += record.bytes;
            progress.update(i + 1, done);
        }
        if opts.restore {
            // Re-enumerate to catch case or Unicode aliases on a different filesystem.
            ensure!(
                inventory(&dir, true, &check)?.0 == *files,
                "Restored names or contents differ. Check the destination filesystem."
            );
        } else {
            let mut progress = Scan::new("Checking completed copy", files.len());
            for (i, record) in files.values().enumerate() {
                check()?;
                ensure!(guard.current(), "Archive disconnected");
                verify(&object(&store, record)?, record)?;
                progress.update(i + 1, 0);
            }
        }
        check()?;
        ensure!(guard.current(), "Archive disconnected");
        if new_snapshot {
            let next = previous
                .as_deref()
                .map(number)
                .transpose()?
                .map_or(1, |(n, _)| n + 1);
            ensure!(next <= 99_999_999, "Archive snapshot limit reached");
            let data = serde_json::to_vec(&Snapshot {
                format: FORMAT.to_owned(),
                created: chrono::Utc::now().to_rfc3339(),
                files: local,
            })?;
            ensure!(data.len() as u64 <= LIMIT, "Snapshot list exceeds 128 MiB");
            let folder = within(&store, &store.join("snapshots"))?;
            fs::create_dir_all(&folder)?;
            let path = within(
                &store,
                &folder.join(format!("{next:08}-{}.json", hash(&data))),
            )?;
            atomic(&path, &data, false)?;
            read_snapshot(&path)?;
            snapshot = Some(path);
        }
    }
    Ok(
        json!({"archive":store,"folder":dir,"snapshot":snapshot,"previous":previous,
        "previous_date":prior.map(|s|s.created),"restore":opts.restore,"plan":plan,"written":opts.write,
        "new_snapshot":new_snapshot,"transfer_bytes":bytes,"copies":copy_count,"excluded":excluded,
        "existing_originals":existing_originals,"changed_edits":changed_edits,"rows":rows}),
    )
}
