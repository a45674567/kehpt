//! Plan a whole card before copying. Persist each verified result as it happens.
mod pairs;
mod selection;
use super::*;

// Separate from the final JSON response. Only the desktop asks for these
// records and filenames never travel in the progress stream.
pub(crate) fn progress(stage: &str, done: usize, total: usize, bytes: u64) {
    if std::env::var_os("KEHPT_IMPORT_PROGRESS").is_some() {
        eprintln!(
            "KEHPT_PROGRESS {}",
            json!({"stage":stage,"done":done,"total":total,"bytes":bytes})
        );
    }
}

// The desktop supplies a fresh, private path per job. There is no global
// flag and no signal handler interrupting an in-flight publish or checksum.
pub(crate) fn stop_token() -> impl Fn() -> bool {
    let token = std::env::var_os("KEHPT_IMPORT_CANCEL").map(PathBuf::from);
    move || {
        token
            .as_ref()
            .is_some_and(|path| path.is_file() && !path.is_symlink())
    }
}

// Emit only after any partial report has been saved. A failed copy or log
// write must still surface as a failure, even if Stop was clicked at the time.
pub(crate) fn stopped(message: impl Into<String>) -> anyhow::Error {
    if std::env::var_os("KEHPT_IMPORT_PROGRESS").is_some() {
        eprintln!(
            "KEHPT_PROGRESS {}",
            json!({
                "stage":"Stopped", "done":0, "total":0, "bytes":0, "stopped":true
            })
        );
    }
    let detail: String = message.into();
    anyhow::Error::msg(detail)
}

fn preflight(stop: &impl Fn() -> bool) -> Result<()> {
    if stop() {
        return Err(stopped(
            "No files were copied. Run the import again when ready.",
        ));
    }
    Ok(())
}

fn photos(folder: &Path, stop: &impl Fn() -> bool) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in walk_files(walkdir::WalkDir::new(folder)) {
        let path = entry?;
        preflight(stop)?;
        if photo(&path) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

pub fn ingest(cmd: &Import) -> Result<Value> {
    ingest_with_stop(cmd, &stop_token()).map_err(import_error)
}

fn import_error(error: anyhow::Error) -> anyhow::Error {
    use std::io::ErrorKind;
    let Some(io) = error.downcast_ref::<std::io::Error>() else {
        return error;
    };
    let message = match io.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded =>
            "A drive ran out of space. Keep the card, free space on the destination or backup, then check the import again.",
        ErrorKind::ReadOnlyFilesystem | ErrorKind::PermissionDenied =>
            "Check that the card is readable and both copy locations are writable. Keep the card until verification finishes.",
        _ => return error,
    };
    error.context(message)
}

// Keep the original directory handle alive. A volume can disappear and leave
// an ordinary directory at the very same path. Never silently copy there.
pub(crate) struct Anchor<'a> {
    path: &'a Path,
    handle: same_file::Handle,
}

impl<'a> Anchor<'a> {
    pub(crate) fn existing(path: &'a Path) -> Result<Self> {
        let mut dir = path;
        while !dir.try_exists()? {
            dir = dir.parent().context("Missing import drive")?;
        }
        Self::open(dir)
    }

    // A scan must pin the exact directory, never a surviving parent.
    pub(crate) fn open(dir: &'a Path) -> Result<Self> {
        ensure!(
            dir.is_dir() && !dir.is_symlink(),
            "Invalid folder {}",
            dir.display()
        );
        let handle = same_file::Handle::from_path(dir)
            .with_context(|| format!("Could not open folder {}", dir.display()))?;
        Ok(Self { path: dir, handle })
    }

    pub(crate) fn directory(&self) -> &fs::File {
        self.handle.as_file()
    }

    pub(crate) fn current(&self) -> bool {
        !self.path.is_symlink()
            && same_file::Handle::from_path(self.path).is_ok_and(|h| h == self.handle)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            self.current(),
            "Import location changed or disconnected. Reconnect the original drive at {} and check the import again. Keep the card until both copies are verified.",
            self.path.display()
        );
        Ok(())
    }
}

fn locations<'a>(
    src: &'a Path,
    dest: &'a Path,
    backup: Option<&'a Path>,
) -> Result<Vec<Anchor<'a>>> {
    [Some(src), Some(dest), backup]
        .into_iter()
        .flatten()
        .map(Anchor::existing)
        .collect()
}

fn check_locations(anchors: &[Anchor<'_>]) -> Result<()> {
    anchors.iter().try_for_each(Anchor::check)
}

fn plan_new(
    cmd: &Import,
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
    stop: &impl Fn() -> bool,
) -> Result<selection::Batch> {
    progress("Finding photos", 0, 0, 0);
    let mut files = photos(src, stop)?;
    let pairing = cmd.options.pair_raw_jpeg;
    let mut eligible = HashSet::new();
    if pairing {
        for (raw, _) in raw_jpeg_pairs(&files, false)? {
            eligible.insert(files[raw].clone());
        }
    }
    let excluded = selection::filter(cmd, src, &mut files)?;
    let mut indexed = HashMap::new();
    let mut ambiguous = HashSet::new();
    let mut names = pairs::Names::default();
    let mut counts = HashMap::new();
    if dest.is_dir() {
        progress("Finding library photos", 0, 0, 0);
        let library = photos(dest, stop)?;
        let n = library.len();
        let mut seconds = HashSet::new();
        if pairing {
            for (_, jpeg) in raw_jpeg_pairs(&library, false)? {
                seconds.insert(jpeg);
            }
        }
        progress("Checking library for duplicates", 0, n, 0);
        for (index, path) in library.into_iter().enumerate() {
            preflight(stop)?;
            if !seconds.contains(&index) {
                *counts
                    .entry(path.parent().unwrap().to_path_buf())
                    .or_insert(0usize) += 1;
            }
            let hash = digest(&path)?;
            if indexed.insert(hash.clone(), path).is_some() && pairing {
                ambiguous.insert(hash);
            }
            progress("Checking library for duplicates", index + 1, n, 0);
        }
    }
    let scanned = pairs::scan(&files, &eligible, cmd, stop)?;
    let mut reserved = HashMap::new();
    let mut folders = std::collections::BTreeSet::new();
    let mut plan = Vec::new();
    let mut done = 0;
    progress("Planning folders", 0, files.len(), 0);
    for frames in scanned {
        preflight(stop)?;
        let first = &frames[0];
        let when = first.when;
        let path = first.photo.source;
        let jpeg = frames.get(1).map(|frame| &frame.photo);
        let paired = jpeg.is_some();
        let primary = if let Some(existing) =
            pairs::existing(&frames, &indexed, &ambiguous, &mut names, &reserved)?
        {
            existing
        } else {
            let folder = when.format(&cmd.folder_format).to_string();
            ensure!(
                folder
                    .split('/')
                    .all(|s| !s.is_empty() && !s.starts_with('.') && !s.contains(':')),
                "Unsafe folder format"
            );
            let folder = within(dest, &dest.join(folder))?;
            let count = counts.entry(folder.clone()).or_default();
            *count += 1;
            let filename = renamed(
                path,
                cmd.rename.as_deref(),
                when,
                &first.data,
                *count,
                "",
                0,
            )?;
            first
                .photo
                .targets(&folder.join(filename), jpeg, &reserved, |a, b| {
                    if pairing {
                        names.available(a, b)
                    } else {
                        Ok(true)
                    }
                })?
        };
        let mut backups = if let Some(b) = backup {
            let desired = within(b, &b.join(path.strip_prefix(src)?))?;
            first.photo.targets(&desired, jpeg, &reserved, |a, b| {
                if pairing {
                    names.available(a, b)
                } else {
                    Ok(true)
                }
            })?
        } else {
            Vec::new()
        }
        .into_iter();

        for (position, (frame, output)) in frames.into_iter().zip(primary).enumerate() {
            let pairs::Frame { photo, when, data } = frame;
            let path = photo.source;
            let Target {
                image: target,
                edits: companions,
            } = output;
            let (second, secondary) = backups
                .next()
                .map_or((None, vec![]), |t| (Some(t.image), t.edits));
            let status = if indexed.contains_key(&photo.hash) {
                if reserved.contains_key(&utf(&target)?.to_lowercase()) {
                    "duplicate-in-source"
                } else {
                    "duplicate"
                }
            } else {
                folders.insert(target.parent().unwrap().to_owned());
                indexed.insert(photo.hash.clone(), target.clone());
                "new"
            };
            if pairing {
                names.reserve(&target)?;
                if let Some(p) = &second {
                    names.reserve(p)?;
                }
            }
            let mut add = |source: &Path,
                           hash: &str,
                           kind,
                           primary: Option<PathBuf>,
                           backup: Option<PathBuf>,
                           status|
             -> Result<()> {
                for output in primary.iter().filter(|_| status == "new").chain(&backup) {
                    reserved.insert(utf(output)?.to_lowercase(), hash.into());
                    if kind == "image" {
                        for full in [false, true] {
                            let key = utf(&xmp_name(output, full, "xmp")?)?.to_lowercase();
                            reserved.entry(key).or_default();
                        }
                    }
                }
                plan.push(Item {
                    source: source.to_owned(),
                    hash: hash.into(),
                    kind,
                    primary,
                    backup,
                    status,
                    size: source.metadata()?.len(),
                    when,
                    exif: data["capture_ts"].is_number(),
                    paired_next: paired && position == 0 && kind == "image",
                });
                Ok(())
            };
            // Publish companions before the image. If interrupted, retrying can
            // reuse them without mistaking a partial group for a library duplicate.
            for (i, c) in photo.companions.iter().enumerate() {
                // A stem XMP belongs to the capture. Record and verify it once.
                if position == 1 && c.role == Role::StemXmp {
                    continue;
                }
                // Retrying an interrupted import must include previously verified
                // XMPs in the final report. An existing photo can have newer edits,
                // so only include byte-identical sidecars and never publish to them.
                let mut primary = companions.get(i).cloned();
                let mut disposition = if status == "new" {
                    "new"
                } else {
                    "image-skipped"
                };
                if status == "duplicate" {
                    if let Some(path) = c.role.existing(&target)? {
                        let path = within(dest, &path)?;
                        if digest(&path)? == c.hash {
                            primary = Some(path);
                            disposition = "matching-sidecar";
                        }
                    }
                }
                add(
                    &c.path,
                    &c.hash,
                    "sidecar",
                    primary,
                    secondary.get(i).cloned(),
                    disposition,
                )?;
            }
            add(path, &photo.hash, "image", Some(target), second, status)?;
            done += 1;
            progress("Planning folders", done, files.len(), 0);
        }
    }
    Ok(selection::Batch {
        items: plan,
        folders,
        excluded,
        greycard: cmd.greycard,
    })
}

fn ingest_with_stop(cmd: &Import, stop: &impl Fn() -> bool) -> Result<Value> {
    if cmd.list_cards {
        return Ok(json!({"cards":cards()}));
    }
    preflight(stop)?;
    let src = root(cmd.card.as_deref().context("Supply a source")?)?;
    let dest = destination(cmd.library.as_deref().context("Supply a destination")?)?;
    separate(&src, &dest)?;
    let backup = cmd.backup.as_deref().map(destination).transpose()?;
    if let Some(b) = &backup {
        separate(&src, b)?;
        separate(&dest, b)?;
    }
    ensure!(
        cmd.folder_format.contains('%')
            && !cmd.folder_format.contains('\\')
            && chrono::format::StrftimeItems::new(&cmd.folder_format)
                .all(|item| item != chrono::format::Item::Error),
        "Invalid folder format"
    );
    let anchors = locations(&src, &dest, backup.as_deref())?;
    let selective = cmd.select.is_some() || cmd.resume.is_some();
    ensure!(
        cmd.expect_plan.is_none() || selective,
        "--expect-plan requires --select or --resume"
    );
    let selection::Batch {
        items: plan,
        folders,
        excluded,
        greycard,
    } = if let Some(path) = &cmd.resume {
        selection::load(path, &src, &dest, backup.as_deref(), stop)?
    } else {
        plan_new(cmd, &src, &dest, backup.as_deref(), stop)?
    };
    let file_count = plan.iter().filter(|i| i.kind == "image").count();
    let pairs = plan.iter().filter(|i| i.paired_next).count();
    let skipped_jpegs = &excluded.paired;
    let count = |status: &str| {
        plan.iter()
            .filter(|i| i.kind == "image" && i.status == status)
            .count()
    };
    let bytes = plan
        .iter()
        .filter(|i| i.status == "new")
        .map(|i| i.size)
        .sum::<u64>();
    let mut outcome = json!({"files":file_count,"new":count("new"),"duplicates":count("duplicate"),
        "duplicates_in_source":count("duplicate-in-source"),"bytes":bytes,
        "sidecars":plan.iter().filter(|i|i.kind=="sidecar" && i.status=="new").count(),
        "folders":folders,"dry_run":cmd.options.dry_run});
    if greycard {
        let mut edits = 0;
        let mut conflicts = 0;
        let mut skipped = Vec::new();
        for item in &plan {
            if let Some((Role::Greycard { other, .. }, _)) = greycard_owner(&item.source) {
                edits += 1;
                conflicts += usize::from(other);
                if item.primary.is_none() {
                    skipped.push(item.source.strip_prefix(&src)?);
                }
            }
        }
        outcome["greycard_files"] = json!(edits);
        outcome["greycard_other"] = json!(conflicts);
        outcome["greycard_omitted"] = json!(skipped.len());
        outcome["greycard_skipped_paths"] = json!(skipped);
    }
    if cmd.options.pair_raw_jpeg || pairs > 0 {
        outcome["raw_jpeg_pairs"] = json!(pairs);
        outcome["captures"] = json!(file_count - pairs);
        if cmd.options.dry_run && pairs > 0 {
            let mut preview = Vec::new();
            let mut images = plan.iter().filter(|i| i.kind == "image");
            while let Some(raw) = images.find(|i| i.paired_next) {
                let jpeg = images.next().context("Missing paired JPEG")?;
                for member in [raw, jpeg] {
                    let target = member
                        .primary
                        .as_ref()
                        .context("Missing paired destination")?;
                    preview.push(json!({"from":member.source.strip_prefix(&src)?,"to":target.strip_prefix(&dest)?}));
                }
                if preview.len() == 6 {
                    break;
                }
            }
            outcome["renamed"] = json!(preview);
        }
    }
    let matching = plan
        .iter()
        .filter(|i| i.status == "matching-sidecar")
        .count();
    let omitted = plan.iter().filter(|i| i.status == "image-skipped").count();
    if cmd.skip_paired_jpegs || !skipped_jpegs.is_empty() {
        outcome["paired_jpegs_skipped"] = json!(skipped_jpegs.len());
    }
    if selective {
        let id = selection::review_id(&src, &dest, backup.as_deref(), &plan, &excluded)?;
        ensure!(
            cmd.expect_plan.as_ref().is_none_or(|expected| expected == &id),
            "The photos, edits or destinations have changed. Check Import again. No files were copied."
        );
        outcome["plan_id"] = json!(id);
        outcome["resumed"] = json!(cmd.resume.is_some());
    }
    if selective || !excluded.companions.is_empty() {
        outcome["excluded"] = json!(excluded);
    }
    let needs_review = (selective || greycard) && omitted > 0;
    if selective || greycard {
        outcome["needs_review"] = json!(needs_review);
    }
    if matching > 0 {
        outcome["matching_sidecars"] = json!(matching);
    }
    if omitted > 0 {
        outcome["omitted_sidecars"] = json!(omitted);
    }
    preflight(stop)?;
    check_locations(&anchors)?;
    if cmd.options.dry_run {
        return Ok(outcome);
    }
    if !cmd.yes {
        if !skipped_jpegs.is_empty() {
            eprintln!(
                "Leaving {} paired JPEGs on the card, excluded from both copies.",
                skipped_jpegs.len()
            );
        }
        eprint!(
            "Import {} new photos to {}? [y/N] ",
            count("new"),
            dest.display()
        );
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        ensure!(
            matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"),
            "Import cancelled"
        );
    }
    // The prompt can stay open while the user changes mounted drives.
    ensure!(
        root(&src)? == src && destination(&dest)? == dest,
        "Source or library location changed"
    );
    if let Some(b) = &backup {
        ensure!(destination(b)? == *b, "Backup location changed");
    }
    preflight(stop)?;
    check_locations(&anchors)?;
    let logs = within(&dest, &dest.join("kehpt_import_logs"))?;
    fs::create_dir_all(&logs)?;
    let log = logs.join(uuid::Uuid::new_v4().simple().to_string());
    fs::create_dir(&log)?;
    let log_anchor = Anchor::existing(&log)?;
    let manifest = log.join("summary.json");
    let start = std::time::Instant::now();
    let now = || Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut summary = json!({"source":src,"destination":dest,"backup":backup,"algorithm":"sha256",
        "kehpt_version":env!("CARGO_PKG_VERSION"), "run":file_name(&log)?,"log_dir":log,
        "folder_format":cmd.folder_format,"rename":cmd.rename,"planned_images":file_count,
        "started":now(), "completed":false, "manifest":manifest, "entries":[]});
    if cmd.skip_paired_jpegs || !skipped_jpegs.is_empty() {
        summary["skipped_jpeg_paths"] = json!(skipped_jpegs);
    }
    if selective {
        let frozen = if let Some(path) = &cmd.resume {
            absolute(path)?
        } else {
            selection::save(
                &log,
                &src,
                &dest,
                backup.as_deref(),
                &plan,
                excluded,
                greycard,
            )?
        };
        outcome["selection_manifest"] = json!(frozen);
        summary["selection_manifest"] = json!(frozen);
        if cmd.resume.is_some() {
            summary["folder_format"] = Value::Null;
            summary["rename"] = Value::Null;
        }
    }
    write_json(&manifest, &summary, false)?;
    let mut entries = Vec::new();
    check_locations(&anchors)?;
    log_anchor.check()?;
    let result = execute(
        &plan,
        &log,
        &src,
        &dest,
        backup.as_deref(),
        &mut entries,
        stop,
    );
    let cancelled = matches!(result, Ok(Completion::Stopped));
    let complete = matches!(result, Ok(Completion::Complete)) && !needs_review;
    progress("Saving verification report", 0, 0, 0);
    let copied = entries.iter().filter(|e| e["copied"] == true).count();
    outcome["manifest"] = json!(manifest);
    outcome["copied"] = json!(copied);
    outcome["already_present"] = json!(entries.len() - copied);
    outcome["completed"] = json!(complete);
    summary
        .as_object_mut()
        .unwrap()
        .extend(outcome.as_object().unwrap().clone());
    // The persisted count covers all library sidecars, as expected by
    // verify-import (including older clients). The UI counts new files alone.
    summary["sidecars"] = json!(plan
        .iter()
        .filter(|i| i.kind == "sidecar" && i.primary.is_some())
        .count());
    summary["finished"] = json!(now());
    summary["seconds"] = json!(start.elapsed().as_secs_f64());
    // The CLI counts all verified transfers. Keep separate image and backup
    // totals for photographers comparing these logs to older imports.
    let mut images = 0;
    let mut sidecars = 0;
    let mut backed_up = 0;
    let mut transferred = 0u64;
    let mut skipped = 0;
    for entry in &entries {
        let path = Path::new(text(&entry["dest"]));
        if backup.as_ref().is_some_and(|b| path.starts_with(b)) {
            backed_up += 1;
        } else if entry["copied"] == true {
            if photo(path) {
                images += 1;
            } else {
                sidecars += 1;
            }
            transferred += entry["bytes"].as_u64().unwrap_or_default();
        } else if photo(path) {
            skipped += 1;
        }
    }
    summary["images_copied"] = json!(images);
    summary["sidecars_copied"] = json!(sidecars);
    summary["backed_up"] = json!(backed_up);
    summary["skipped_duplicates"] = json!(skipped);
    summary["planned_bytes"] = json!(bytes);
    summary["bytes"] = json!(transferred);
    summary["aborted"] = json!(!complete);
    summary["error"] = json!(result.as_ref().err().map(|e| format!("{e:#}")));
    if cancelled {
        summary["cancelled"] = json!(true);
    }
    summary["entries"] = Value::Array(entries);
    log_anchor.check()?;
    write_json(&manifest, &summary, true).with_context(|| {
        format!(
            "Couldn’t finish the verification report. Check the copy log in {}.",
            log.display()
        )
    })?;
    let retry = outcome["selection_manifest"]
        .as_str()
        .map(|path| {
            if std::env::var_os("KEHPT_IMPORT_PROGRESS").is_some() {
                format!("In Import, choose Resume with the same card and destinations. Open this saved selection.\n{path}")
            } else {
                format!("Resume with the same card and destinations using --resume \"{path}\".")
            }
        })
        .unwrap_or_else(|| "Run the same import again to continue.".into());
    if cancelled {
        return Err(stopped(format!(
            "Verified copies were kept. {retry}\n\
             Photos copied   {images}     Backup files verified   {backed_up}\n\
             Partial report   {}",
            manifest.display()
        )));
    }
    result.with_context(|| format!("Import failed. See {}. {retry}", manifest.display()))?;
    if cmd.cull && complete {
        let mut results = vec![];
        for folder in folders {
            results.push(crate::cull::run(&folder, &cmd.options)?);
        }
        outcome["culled"] = json!(results);
    }
    Ok(outcome)
}

struct Item {
    source: PathBuf,
    hash: String,
    kind: &'static str,
    primary: Option<PathBuf>,
    backup: Option<PathBuf>,
    status: &'static str,
    size: u64,
    when: DateTime<Local>,
    exif: bool,
    paired_next: bool,
}

enum Completion {
    Complete,
    Stopped,
}

fn execute(
    plan: &[Item],
    log: &Path,
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
    entries: &mut Vec<Value>,
    stop: &impl Fn() -> bool,
) -> Result<Completion> {
    let mut anchors = locations(src, dest, backup)?;
    let mut scan = csv::Writer::from_writer(Vec::new());
    scan.write_record([
        "kind",
        "source",
        "relative_path",
        "size",
        "sha256",
        "capture_time",
        "date_source",
        "status",
        "planned_destination",
        "duplicate_of",
    ])?;
    for i in plan {
        let target = i
            .primary
            .as_deref()
            .map(utf)
            .transpose()?
            .unwrap_or_default();
        scan.write_record([
            i.kind,
            utf(&i.source)?,
            &utf(i.source.strip_prefix(src)?)?.replace('\\', "/"),
            &i.size.to_string(),
            &i.hash,
            &i.when.format("%Y-%m-%d %H:%M:%S").to_string(),
            if i.exif { "exif" } else { "mtime" },
            i.status,
            if i.status == "new" { target } else { "" },
            if i.status == "new" { "" } else { target },
        ])?;
    }
    atomic(&log.join("scan_manifest.csv"), &scan.into_inner()?, false)?;
    let file = fs::File::create_new(log.join("copy_log.csv"))?;
    let mut writer = csv::Writer::from_writer(file);
    writer.write_record([
        "time",
        "kind",
        "source",
        "destination",
        "status",
        "sha256",
        "bytes",
        "backup",
        "error",
    ])?;
    writer.flush()?;
    let total = plan
        .iter()
        .map(|i| usize::from(i.primary.is_some()) + usize::from(i.backup.is_some()))
        .sum();
    let mut verified = 0;
    progress("Copying and verifying", 0, total, 0);
    // The planner places the sidecars before each original. Once the first
    // file starts, finish that entire group on both drives and flush the log.
    // A stop during the last group therefore yields a valid completed import.
    let mut start_of_group = true;
    for i in plan {
        if start_of_group && stop() {
            writer.get_ref().sync_all()?;
            return Ok(Completion::Stopped);
        }
        start_of_group = i.kind == "image" && !i.paired_next;
        let (mut primary, mut second) = ("", "");
        let result = (|| -> Result<&str> {
            ensure!(
                !src.is_symlink() && !dest.is_symlink(),
                "Source or library became a symbolic link"
            );
            check_locations(&anchors)?;
            let source = within(src, &i.source)?;
            let status = if let Some(target) = &i.primary {
                let to = within(dest, target)?;
                let copied = if i.status == "matching-sidecar" {
                    // No copy fallback if the destination vanishes after planning.
                    ensure!(
                        to.is_file()
                            && source.is_file()
                            && digest(&to)? == i.hash
                            && digest(&source)? == i.hash,
                        "Sidecar changed during verification: {}",
                        to.display()
                    );
                    entries.push(json!({"source":source,"dest":to,"sha256":i.hash,"bytes":i.size,"copied":false}));
                    false
                } else {
                    transfer(entries, &source, &to, &i.hash)?
                };
                primary = utf(target)?;
                verified += i.size;
                progress("Verifying destination", entries.len(), total, verified);
                if i.status == "matching-sidecar" {
                    "verified-sidecar"
                } else if i.status != "new" {
                    "skipped-duplicate"
                } else if copied {
                    "copied"
                } else {
                    "already-present"
                }
            } else {
                "skipped-image-duplicate"
            };
            if let Some(target) = &i.backup {
                check_locations(&anchors)?;
                let drive = backup.context("Missing backup root")?;
                ensure!(!drive.is_symlink(), "Backup became a symbolic link");
                let to = within(drive, target)?;
                transfer(entries, &source, &to, &i.hash)?;
                second = utf(target)?;
                verified += i.size;
                progress("Verifying backup", entries.len(), total, verified);
            }
            check_locations(&anchors)?;
            // A newly created destination now has its own directory identity.
            for (guard, path) in anchors
                .iter_mut()
                .zip([Some(src), Some(dest), backup].into_iter().flatten())
            {
                if guard.path != path && path.try_exists()? {
                    *guard = Anchor::existing(path)?;
                }
            }
            Ok(status)
        })();
        let error = result
            .as_ref()
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default();
        writer.write_record([
            &Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
            i.kind,
            utf(&i.source)?,
            primary,
            result.as_deref().unwrap_or("error"),
            &i.hash,
            &i.size.to_string(),
            second,
            &error,
        ])?;
        writer.flush()?;
        result?;
    }
    writer.get_ref().sync_all()?;
    Ok(Completion::Complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected_import(base: &Path) -> Import {
        Import {
            card: Some(base.join("card")),
            library: Some(base.join("pictures")),
            backup: Some(base.join("backup")),
            folder_format: "%Y-%m-%d".into(),
            no_xmp: false,
            select: Some(base.join("selection.txt")),
            expect_plan: None,
            resume: None,
            skip_paired_jpegs: false,
            greycard: false,
            list_cards: false,
            yes: true,
            cull: false,
            rename: None,
            options: Default::default(),
        }
    }

    #[test]
    fn stopping_after_the_raw_finishes_the_pair_on_both_drives() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = root(temp.path())?;
        let mut args = selected_import(&base);
        args.rename = Some("Photo-{seq}".into());
        args.options.pair_raw_jpeg = true;
        let card = base.join("card");
        fs::create_dir(&card)?;
        let files = ["A.CR2", "A.JPG", "A.xmp", "A.CR2.XMP", "A.JPG.xmp"];
        for name in files.into_iter().chain(["B.JPG"]) {
            fs::write(card.join(name), name)?;
            fs::File::options()
                .write(true)
                .open(card.join(name))?
                .set_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000),
                )?;
        }
        fs::write(base.join("selection.txt"), "A.CR2\nA.JPG\nB.JPG")?;
        let backup = base.join("backup");
        let stop = || backup.join("A.CR2").is_file();
        let err = ingest_with_stop(&args, &stop).unwrap_err();
        assert!(err.to_string().contains("Verified copies were kept"));
        let log = fs::read_dir(base.join("pictures/kehpt_import_logs"))?
            .next()
            .unwrap()?
            .path();
        let report: Value = serde_json::from_slice(&fs::read(log.join("summary.json"))?)?;
        assert_eq!(report["cancelled"], true);
        assert_eq!(report["images_copied"], 2);
        assert_eq!(report["sidecars_copied"], 3);
        assert_eq!(report["backed_up"], 5);
        assert!(!backup.join("B.JPG").exists());
        for name in files {
            assert_eq!(fs::read(backup.join(name))?, name.as_bytes());
        }
        args.select = None;
        args.options.pair_raw_jpeg = false;
        args.resume = Some(PathBuf::from(text(&report["selection_manifest"])));
        args.rename = None;
        let done = ingest_with_stop(&args, &|| false)?;
        assert_eq!(done["raw_jpeg_pairs"], 1);
        assert_eq!(done["copied"], 2);
        assert_eq!(done["already_present"], 10);
        assert_eq!(done["completed"], true);
        Ok(())
    }

    #[test]
    fn stop_finishes_one_photo_group_and_retry_reuses_its_verified_copies() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = root(temp.path())?;
        let src = base.join("card");
        let dest = base.join("pictures");
        let backup = base.join("backup");
        fs::create_dir(&src)?;
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        for (name, red) in [("one", 30), ("two", 180)] {
            let file = src.join(format!("{name}.jpg"));
            image::RgbImage::from_pixel(16, 16, image::Rgb([red, 60, 90])).save(&file)?;
            fs::OpenOptions::new()
                .write(true)
                .open(file)?
                .set_modified(time)?;
            fs::write(
                src.join(format!("{name}.xmp")),
                format!("<edit>{name}</edit>"),
            )?;
        }
        let list = base.join("selection.txt");
        fs::write(&list, "one.jpg\ntwo.jpg")?;
        let mut args = selected_import(&base);

        // The request is observable as soon as a sidecar has been published.
        // Never leave it behind without its photo or the verified second copy.
        let error = ingest_with_stop(&args, &|| backup.join("one.xmp").is_file()).unwrap_err();
        let log = fs::read_dir(dest.join("kehpt_import_logs"))?
            .next()
            .unwrap()?
            .path();
        let report = log.join("summary.json");
        assert!(error.to_string().contains(utf(&report)?));
        let saved = fs::read(&report)?;
        let stopped: Value = serde_json::from_slice(&saved)?;
        assert_eq!(stopped["completed"], false);
        assert_eq!(stopped["aborted"], true);
        assert_eq!(stopped["cancelled"], true);
        assert_eq!(stopped["planned_images"], 2);
        assert_eq!(stopped["images_copied"], 1);
        assert_eq!(stopped["sidecars_copied"], 1);
        assert_eq!(stopped["backed_up"], 2);
        let entries = stopped["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 4);
        for entry in entries {
            assert_eq!(
                digest(Path::new(text(&entry["dest"])))?,
                text(&entry["sha256"])
            );
        }
        for (filename, expected) in [("scan_manifest.csv", 4), ("copy_log.csv", 2)] {
            let rows = csv::Reader::from_path(log.join(filename))?
                .records()
                .collect::<csv::Result<Vec<_>>>()?;
            assert_eq!(rows.len(), expected);
        }
        let primary = Path::new(text(&stopped["folders"][0]));
        for dir in [primary, &backup] {
            assert_eq!(fs::read_dir(dir)?.count(), 2);
            for name in ["one.jpg", "one.xmp"] {
                assert_eq!(fs::read(dir.join(name))?, fs::read(src.join(name))?);
            }
        }
        args.select = None;
        args.resume = Some(PathBuf::from(text(&stopped["selection_manifest"])));
        let resumed = ingest_with_stop(&args, &|| false)?;
        assert_eq!(resumed["completed"], true);
        assert_eq!(resumed["duplicates"], 1);
        assert_eq!(resumed["new"], 1);
        assert_eq!(resumed["copied"], 4);
        assert_eq!(resumed["matching_sidecars"], 1);
        let complete: Value = serde_json::from_slice(&fs::read(text(&resumed["manifest"]))?)?;
        assert_eq!(complete["sidecars"], 2);
        assert_eq!(complete["entries"].as_array().unwrap().len(), 8);
        assert_eq!(fs::read(report)?, saved);
        for dir in [primary, &backup] {
            assert_eq!(fs::read_dir(dir)?.count(), 4);
            for name in ["one.jpg", "one.xmp", "two.jpg", "two.xmp"] {
                assert_eq!(fs::read(dir.join(name))?, fs::read(src.join(name))?);
            }
        }
        Ok(())
    }

    #[test]
    fn low_space_keeps_the_underlying_error_and_explains_recovery() {
        let source = std::io::Error::from(std::io::ErrorKind::StorageFull);
        let error = import_error(anyhow::Error::new(source).context("Could not finish the log"));
        assert!(error.to_string().contains("Keep the card"));
        assert!(format!("{error:#}").contains("finish the log"));
    }

    #[test]
    fn a_replaced_backup_directory_stops_before_the_next_photo() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = root(tmp.path())?;
        let card = base.join("card");
        let library = base.join("library");
        let backup = base.join("backup");
        let old = base.join("old");
        fs::create_dir(&card)?;
        let mut plan = Vec::new();
        for name in ["first.jpg", "second.jpg"] {
            let source = card.join(name);
            fs::write(&source, name)?;
            plan.push(Item {
                hash: digest(&source)?,
                source,
                kind: "image",
                primary: Some(library.join(name)),
                backup: Some(backup.join(name)),
                status: "new",
                size: name.len() as u64,
                when: Local::now(),
                exif: false,
                paired_next: false,
            });
        }
        let mut entries = Vec::new();
        let error = execute(
            &plan,
            &base,
            &card,
            &library,
            Some(&backup),
            &mut entries,
            &|| {
                if backup.join("first.jpg").exists() {
                    fs::rename(&backup, &old).unwrap();
                    fs::create_dir(&backup).unwrap();
                }
                false
            },
        )
        .err()
        .context("Expected disconnected drive")?;
        assert!(error.to_string().contains("disconnected"));
        assert_eq!(entries.len(), 2);
        assert_eq!(fs::read(old.join("first.jpg"))?, b"first.jpg");
        assert!(!library.join("second.jpg").exists());
        assert_eq!(fs::read_dir(backup)?.count(), 0);
        Ok(())
    }

    #[test]
    fn failure_records_verified_primary_and_stops_before_next_image() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (src, dest, backup) = (
            temp.path().join("card"),
            temp.path().join("shoot"),
            temp.path().join("backup"),
        );
        fs::create_dir(&src)?;
        fs::create_dir(&backup)?;
        let mut plan = Vec::new();
        for name in ["one.jpg", "two.jpg", "three.jpg"] {
            let source = src.join(name);
            fs::write(&source, name)?;
            plan.push(Item {
                hash: digest(&source)?,
                source,
                kind: "image",
                primary: Some(dest.join(name)),
                backup: Some(backup.join(name)),
                status: "new",
                size: name.len() as u64,
                when: Local::now(),
                exif: false,
                paired_next: false,
            });
        }
        // Another process writes to a reserved backup path after planning.
        // A stop request during the second photo cannot mask the failure.
        fs::write(backup.join("two.jpg"), "other shoot")?;
        let mut entries = vec![];
        assert!(execute(
            &plan,
            temp.path(),
            &src,
            &dest,
            Some(&backup),
            &mut entries,
            &|| dest.join("two.jpg").is_file()
        )
        .is_err());
        assert_eq!(entries.len(), 3);
        let scan = csv::Reader::from_path(temp.path().join("scan_manifest.csv"))?
            .records()
            .collect::<csv::Result<Vec<_>>>()?;
        let log = csv::Reader::from_path(temp.path().join("copy_log.csv"))?
            .records()
            .collect::<csv::Result<Vec<_>>>()?;
        assert_eq!(scan.len(), 3);
        assert_eq!(log.len(), 2);
        assert_eq!(&log[0][4], "copied");
        assert_eq!(&log[1][4], "error");
        assert_eq!(Path::new(&log[1][3]), dest.join("two.jpg"));
        assert!(!log[1][8].is_empty());
        assert_eq!(fs::read_to_string(backup.join("two.jpg"))?, "other shoot");
        assert!(!dest.join("three.jpg").exists());
        Ok(())
    }
}
