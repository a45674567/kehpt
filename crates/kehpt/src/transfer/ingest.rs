//! Plan a whole card before copying. Persist each verified result as it happens.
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

pub fn ingest(cmd: &Import) -> Result<Value> {
    if cmd.list_cards {
        return Ok(json!({"cards":cards()}));
    }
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
    progress("Finding photos", 0, 0, 0);
    let files: Vec<_> = walk(&src)?.into_iter().filter(|p| photo(p)).collect();
    let mut indexed = HashMap::new();
    let mut counts = HashMap::new();
    if dest.is_dir() {
        progress("Finding library photos", 0, 0, 0);
        let library: Vec<_> = walk(&dest)?.into_iter().filter(|p| photo(p)).collect();
        let n = library.len();
        progress("Checking library for duplicates", 0, n, 0);
        for (index, path) in library.into_iter().enumerate() {
            *counts
                .entry(path.parent().unwrap().to_path_buf())
                .or_insert(0usize) += 1;
            indexed.insert(digest(&path)?, path);
            progress("Checking library for duplicates", index + 1, n, 0);
        }
    }
    let mut scanned = Vec::new();
    progress("Reading photos and checksums", 0, files.len(), 0);
    for path in &files {
        let data = exif(path);
        let when = date(path, &data)?;
        scanned.push((when, data, PhotoCopy::read(path, !cmd.no_xmp)?));
        progress(
            "Reading photos and checksums",
            scanned.len(),
            files.len(),
            0,
        );
    }
    // The reference importer assigns sequence numbers in capture order.
    scanned.sort_by_key(|(when, _, _)| *when);
    let mut reserved = HashMap::new();
    let mut folders = std::collections::BTreeSet::new();
    let mut plan = Vec::new();
    progress("Planning folders", 0, files.len(), 0);
    for (index, (when, data, photo)) in scanned.into_iter().enumerate() {
        let path = photo.source;
        let (target, companions, status) = if let Some(old) = indexed.get(&photo.hash) {
            let status = if reserved.contains_key(&utf(old)?.to_lowercase()) {
                "duplicate-in-source"
            } else {
                "duplicate"
            };
            (old.clone(), Vec::new(), status)
        } else {
            let folder = when.format(&cmd.folder_format).to_string();
            ensure!(
                folder
                    .split('/')
                    .all(|s| !s.is_empty() && !s.starts_with('.') && !s.contains(':')),
                "Unsafe folder format"
            );
            let folder = within(&dest, &dest.join(folder))?;
            let count = counts.entry(folder.clone()).or_default();
            *count += 1;
            let filename = renamed(path, cmd.rename.as_deref(), when, &data, *count, "", 0)?;
            let (target, companions) = photo.targets(&folder.join(filename), &reserved)?;
            folders.insert(folder);
            indexed.insert(photo.hash.clone(), target.clone());
            (target, companions, "new")
        };
        let (second, secondary) = if let Some(b) = &backup {
            let desired = within(b, &b.join(path.strip_prefix(&src)?))?;
            let (image, sidecars) = photo.targets(&desired, &reserved)?;
            (Some(image), sidecars)
        } else {
            (None, Vec::new())
        };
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
            });
            Ok(())
        };
        // Publish companions before the image. If interrupted, retrying can
        // reuse them without mistaking a partial group for a library duplicate.
        for (i, c) in photo.companions.iter().enumerate() {
            add(
                &c.path,
                &c.hash,
                "sidecar",
                companions.get(i).cloned(),
                secondary.get(i).cloned(),
                if status == "new" {
                    "new"
                } else {
                    "image-skipped"
                },
            )?;
        }
        add(path, &photo.hash, "image", Some(target), second, status)?;
        progress("Planning folders", index + 1, files.len(), 0);
    }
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
    let mut outcome = json!({"files":files.len(),"new":count("new"),"duplicates":count("duplicate"),
        "duplicates_in_source":count("duplicate-in-source"),"bytes":bytes,
        "sidecars":plan.iter().filter(|i|i.kind=="sidecar" && i.status=="new").count(),
        "folders":folders,"dry_run":cmd.options.dry_run});
    if cmd.options.dry_run {
        return Ok(outcome);
    }
    if !cmd.yes {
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
    let logs = within(&dest, &dest.join("kehpt_import_logs"))?;
    fs::create_dir_all(&logs)?;
    let log = logs.join(uuid::Uuid::new_v4().simple().to_string());
    fs::create_dir(&log)?;
    let manifest = log.join("summary.json");
    let start = std::time::Instant::now();
    let now = || Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut summary = json!({"source":src,"destination":dest,"backup":backup,"algorithm":"sha256",
        "kehpt_version":env!("CARGO_PKG_VERSION"), "run":file_name(&log)?,"log_dir":log,
        "folder_format":cmd.folder_format,"rename":cmd.rename,"planned_images":files.len(),
        "started":now(), "completed":false, "manifest":manifest, "entries":[]});
    write_json(&manifest, &summary, false)?;
    let mut entries = Vec::new();
    let result = execute(&plan, &log, &src, &dest, backup.as_deref(), &mut entries);
    if result.is_ok() {
        progress("Saving verification report", 0, 0, 0);
    }
    let copied = entries.iter().filter(|e| e["copied"] == true).count();
    outcome["manifest"] = json!(manifest);
    outcome["copied"] = json!(copied);
    outcome["already_present"] = json!(entries.len() - copied);
    outcome["completed"] = json!(result.is_ok());
    summary
        .as_object_mut()
        .unwrap()
        .extend(outcome.as_object().unwrap().clone());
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
    summary["aborted"] = json!(result.is_err());
    summary["error"] = json!(result.as_ref().err().map(|e| format!("{e:#}")));
    summary["entries"] = Value::Array(entries);
    write_json(&manifest, &summary, true)?;
    result.with_context(|| format!("Import failed. See {}", manifest.display()))?;
    if cmd.cull {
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
}

fn execute(
    plan: &[Item],
    log: &Path,
    src: &Path,
    dest: &Path,
    backup: Option<&Path>,
    entries: &mut Vec<Value>,
) -> Result<()> {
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
    for i in plan {
        let (mut primary, mut second) = ("", "");
        let result = (|| -> Result<&str> {
            ensure!(
                !src.is_symlink() && !dest.is_symlink(),
                "Source or library became a symbolic link"
            );
            let source = within(src, &i.source)?;
            let status = if let Some(target) = &i.primary {
                let to = within(dest, target)?;
                let copied = transfer(entries, &source, &to, &i.hash)?;
                primary = utf(target)?;
                verified += i.size;
                progress("Verifying destination", entries.len(), total, verified);
                if i.status != "new" {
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
                let drive = backup.context("Missing backup root")?;
                ensure!(!drive.is_symlink(), "Backup became a symbolic link");
                let to = within(drive, target)?;
                transfer(entries, &source, &to, &i.hash)?;
                second = utf(target)?;
                verified += i.size;
                progress("Verifying backup", entries.len(), total, verified);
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
            });
        }
        // Another process writes to a reserved backup path after planning.
        fs::write(backup.join("two.jpg"), "other shoot")?;
        let mut entries = vec![];
        assert!(execute(&plan, temp.path(), &src, &dest, Some(&backup), &mut entries).is_err());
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
