mod changes;
mod checkpoint;
use super::*;
use changes::{Action as VersionAction, Changes};
use std::collections::{BTreeSet, HashMap};

#[derive(serde::Serialize)]
struct Original<'a> {
    #[serde(skip)]
    photo: &'a classic::Photo,
    location: PathBuf,
    revision: (u64, i64),
    digest: String,
    edit_state: Option<String>,
    verified: bool,
    companions: Vec<(PathBuf, String)>,
}

#[derive(clap::Args)]
pub struct Options {
    catalog: PathBuf,
    destination: PathBuf,
    /// Map a root ID in the preview onto a local folder. May be repeated.
    #[arg(long, value_name = "ID=FOLDER")]
    root: Vec<String>,
    /// Include a folder of Lightroom user presets. May be repeated.
    #[arg(long)]
    presets: Vec<PathBuf>,
    #[arg(long)]
    no_installed: bool,
    /// Leave originals on their existing drives. Review the plan before writing.
    #[arg(long)]
    reference: bool,
    /// Resume an interrupted copy made from the same catalog.
    #[arg(long, conflicts_with = "refresh")]
    resume: bool,
    /// Merge later changes into the existing project, preserving local versions.
    #[arg(long)]
    refresh: bool,
    /// Explicitly allow writing the reviewed project.
    #[arg(long)]
    write: bool,
    #[arg(long)]
    expect: Option<String>,
}
fn working(v: &Value) -> Result<String> {
    let mut state = v.clone();
    for key in ["baseline", "imported", "history", "snapshots"] {
        state.as_object_mut().unwrap().remove(key);
    }
    Ok(hash(&serde_json::to_vec(&state)?))
}
// A decoder missing on a second computer, or a value outside the
// supported range, can drop settings even when nobody reset them.
// In that case show both versions, including independent curve channels.
fn loses_adjustments(previous: &Value, incoming: &Value) -> bool {
    fn missing(old: &Value, new: &Value) -> bool {
        old.as_object()
            .is_some_and(|fields| fields.keys().any(|key| new.get(key).is_none()))
    }
    let old = &previous["settings"];
    let new = &incoming["settings"];
    matches!(
        incoming["status"].as_str(),
        Some("Partially converted" | "Untranslated")
    ) && (missing(old, new) || missing(&old["point_curves"], &new["point_curves"]))
}

fn merge(
    doc: &mut Value,
    incoming: &[Value],
    mut note: impl FnMut(VersionAction, Option<&Value>, &Value),
) -> Result<usize> {
    let mut conflicts = 0;
    let versions = doc["versions"].as_array_mut().context("Invalid versions")?;
    for input in incoming {
        let mut v = input.clone();
        let fingerprint = working(&v)?;
        v["baseline"] = json!(fingerprint);
        v["imported"] = json!(fingerprint);
        let Some(i) = versions.iter().position(|s| s["id"] == v["id"]) else {
            note(VersionAction::Add, None, &v);
            versions.push(v);
            continue;
        };
        let previous = &versions[i];
        if previous["imported"] == fingerprint {
            continue;
        }
        if !loses_adjustments(previous, &v)
            && previous["baseline"] == working(previous)?
            && previous.get("history").is_none()
            && previous.get("snapshots").is_none()
        {
            note(VersionAction::Update, Some(previous), &v);
            versions[i] = v;
        } else {
            versions[i]["imported"] = json!(fingerprint);
            v["id"] = json!(format!("{}-{}", text(&v["id"]), fingerprint));
            if !versions.iter().any(|s| s["id"] == v["id"]) {
                note(VersionAction::Copy, Some(&versions[i]), &v);
                v["name"] = json!(format!("Lightroom · {}", text(&v["name"])));
                versions.push(v);
                conflicts += 1
            }
        }
    }
    Ok(conflicts)
}
fn copy(dir: &Path, source: &Path, dest: &Path) -> Result<String> {
    let h = digest(source)?;
    copy_verified(source, &within(dir, dest)?, &h)?;
    Ok(h)
}
// Preserve each exact companion, including Greycard conflict copies. Never
// follow a hidden directory link or match a basename in another folder.
pub(super) fn companions(path: &Path) -> Result<Vec<(PathBuf, String)>> {
    let parent = path.parent().context("Missing photo folder")?;
    let name = file_name(path)?;
    let mut paths = BTreeSet::new();
    for suffix in ["xmp", "XMP"] {
        paths.insert(path.with_extension(suffix));
        paths.insert(path.with_file_name(format!("{name}.{suffix}")));
    }
    for suffix in ["gcd", "gcd.other"] {
        let leaf = format!("{name}.{suffix}");
        paths.insert(parent.join(&leaf));
        paths.insert(parent.join(".greycard").join(leaf));
    }
    let mut found = vec![];
    let mut seen = BTreeSet::new();
    for entry in paths {
        within(parent, &entry)?;
        if entry.is_file() {
            // Upper- and lower-case suffixes can both identify the same file.
            let resolved = absolute(&entry)?;
            if seen.insert(resolved.clone()) {
                let source = entry.with_file_name(file_name(&resolved)?);
                found.push((source, digest(&entry)?));
            }
        }
    }
    Ok(found)
}
// Resolve previous imports from portable version identities, even after the
// user moves a photo together with its edits or reconnects an orphaned file.
#[derive(Default)]
struct Imported(HashMap<String, (PathBuf, String)>);
impl Imported {
    fn read(dir: &Path, check_stop: &impl Fn() -> Result<()>) -> Result<Self> {
        let mut map = HashMap::new();
        let mut sidecars = Vec::new();
        for file in walk_files(walkdir::WalkDir::new(dir)) {
            check_stop()?;
            let sc = file?;
            if let Some(photo) = reconnect::owner(&sc) {
                sidecars.push((sc, photo));
            }
        }
        let mut progress = Scan::new("Checking project edits", sidecars.len());
        for (index, (sc, photo)) in sidecars.into_iter().enumerate() {
            check_stop()?;
            progress.update(index, 0);
            let Ok(doc) = document(&sc) else { continue };
            for v in doc["versions"].as_array().unwrap() {
                let id = text(&v["id"]);
                if id.starts_with("lr-") && v["imported"].is_string() {
                    let info = (
                        photo.strip_prefix(dir)?.to_owned(),
                        text(&doc["source"]).to_owned(),
                    );
                    ensure!(map.insert(id.to_owned(),info).is_none(),"Multiple copies of Lightroom version {id}. Resolve duplicate edit files before refreshing.");
                }
            }
        }
        progress.update(progress.total, 0);
        Ok(Self(map))
    }

    fn target(&self, dir: &Path, photo: &classic::Photo, fingerprint: &str) -> Result<PathBuf> {
        let mut previous = None;
        for version in &photo.versions {
            if let Some(info) = self.0.get(text(&version["id"])) {
                ensure!(
                    previous.is_none_or(|old| old == info),
                    "Lightroom versions belong to different originals"
                );
                previous = Some(info);
            }
        }
        let Some((path, source)) = previous else {
            return Ok(photo.target.clone());
        };
        let target = within(dir, &dir.join(path))?;
        ensure!(
            target.is_file(),
            "Missing original for {}. Reconnect edits before refreshing Lightroom.",
            path.display()
        );
        if path != &photo.target {
            let original = within(dir, &dir.join(&photo.target))?;
            ensure!(
                !original.try_exists()? && !within(dir, &sidecar(&original)?)?.try_exists()?,
                "The previous Lightroom location is occupied. Check {}",
                photo.target.display()
            );
        }
        ensure!(
            source == fingerprint,
            "Changed original for {}. Check the project before refreshing.",
            path.display()
        );
        Ok(path.clone())
    }
}

pub(super) fn run(opt: Options) -> Result<Value> {
    ensure!(!opt.catalog.is_symlink(), "Choose the original catalog");
    let path = absolute(&opt.catalog)?;
    let out = destination(&opt.destination)?;
    ensure!(!path.starts_with(&out), "Choose a separate destination");
    let meta = within(&out, &out.join(".kehpt"))?;
    let info = within(&out, &meta.join("project.json"))?;
    let continuing = opt.refresh || opt.resume;
    let format = if opt.reference {
        references::FORMAT
    } else {
        "kehpt.project/1"
    };
    ensure!(
        !opt.reference || !opt.write || opt.expect.is_some(),
        "Check referenced locations first and use --expect with the reviewed plan"
    );
    let destination_anchor = transfer::Anchor::existing(&out)?;
    let existing = if continuing {
        let previous = record::read(&info)?;
        ensure!(
            previous["format"] == format && previous["catalog"] == json!(path),
            "Choose the same catalog, project and storage mode. If the catalog moved, open the project and choose Locate catalog first."
        );
        ensure!(
            opt.refresh || previous["complete"] == false,
            "Use refresh for a completed project"
        );
        previous
    } else {
        ensure!(
            !out.try_exists()?,
            "Choose a new folder, or resume an existing migration"
        );
        Value::Null
    };
    let mut redirects: Vec<String> =
        serde_json::from_value(existing["redirects"].clone()).unwrap_or_default();
    for arg in opt.root {
        let (id, folder) = arg.split_once('=').context("Expected ID=FOLDER")?;
        redirects.retain(|p| !p.starts_with(&format!("{id}=")));
        redirects.push(format!("{id}={}", root(Path::new(folder))?.display()))
    }
    let stop = transfer::stop_token();
    // An unreviewed CLI copy creates a resumable checkpoint before pausing.
    // The desktop always reviews first and can cancel the check without writes.
    let check_stop = || -> Result<()> {
        if (!opt.write || opt.expect.is_some()) && stop() {
            return Err(transfer::stopped("Check stopped. No project files were changed. Check the migration again when ready."));
        }
        Ok(())
    };
    let mut catalog = classic::load(&path, &redirects, &check_stop)?;
    for folder in catalog.roots.values() {
        if folder.is_absolute() && folder.is_dir() {
            ensure!(
                !out.starts_with(root(folder)?),
                "Choose a destination outside the source photo folders"
            );
        }
    }
    let mut presets = if opt.no_installed {
        vec![]
    } else {
        presets::locations(Some(&path))?
    };
    let mut custom = opt
        .presets
        .iter()
        .map(|dir| root(dir))
        .collect::<Result<Vec<_>>>()?;
    custom.sort();
    custom.dedup();
    presets.extend(custom.iter().cloned());
    presets.sort();
    presets.dedup();
    let mut preset_review = presets::Review::default();
    let mut extra = vec![];
    let mut bytes = 0u64;
    for dir in &presets {
        let base = root(dir)?;
        ensure!(
            !out.starts_with(&base) && !base.starts_with(&out),
            "Keep preset sources outside the destination"
        );
        for p in walk(&base)? {
            check_stop()?;
            let sub = match photo::ext(&p).as_str() {
                "xmp" | "lrtemplate" => "presets",
                "dcp" | "cube" | "icc" | "icm" => "profiles",
                _ => continue,
            };
            bytes += p.metadata()?.len();
            let digest = digest(&p)?;
            let dst = meta.join(sub).join(&digest).join(p.strip_prefix(&base)?);
            extra.push((p, dst, digest));
        }
    }
    // Match the order used on reopen, so identical presets in separate
    // source folders have a stable primary name. Leave the copy plan intact.
    let mut review_inputs = extra.iter().collect::<Vec<_>>();
    review_inputs.sort_by(|a, b| a.1.cmp(&b.1));
    for (source, target, digest) in review_inputs {
        check_stop()?;
        preset_review.inspect(source, target, Some(digest))?;
    }
    let mut missing = vec![];
    let mut missing_roots = vec![];
    let mut unsupported = vec![];
    let mut planned = vec![];
    let mut changes = Changes::default();
    let mut verified = 0;
    let mut checked_bytes = 0;
    let mut review = vec![];
    let mut names = BTreeSet::new();
    let mut version_count = 0;
    let mut stars = 0;
    let mut references = references::Map::default();
    let imported = if continuing && !opt.reference {
        Imported::read(&out, &check_stop)?
    } else {
        Imported::default()
    };
    let mut stacks = BTreeSet::new();
    let mut framing = Sha256::new();
    let mut checking = Scan::new("Checking originals", catalog.photos.len());
    for (index, photo) in catalog.photos.iter_mut().enumerate() {
        check_stop()?;
        checking.update(index, checked_bytes);
        let ext = photo::ext(&photo.path);
        if !photo::photo(&photo.path)
            && !crate::video::supported(&ext)
            && !matches!(
                ext.as_str(),
                "heic" | "heif" | "png" | "psd" | "psb" | "avif" | "jxl" | "webp"
            )
        {
            unsupported.push(photo.path.clone());
            continue;
        }
        if !photo.path.is_absolute() || !photo.path.is_file() || photo.path.is_symlink() {
            missing.push(photo.path.clone());
            missing_roots.push(photo.root_id);
            continue;
        }
        let revision = stamp(&photo.path)?;
        photo.develop(&catalog.adjustments);
        let fingerprint = digest(&photo.path)?;
        if opt.reference {
            references.add(&out, photo, &catalog.roots, &fingerprint)?;
        }
        let location = imported.target(&out, photo, &fingerprint)?;
        let name = relative(&location)?;
        ensure!(
            names.insert(name.to_lowercase()),
            "Ambiguous destination {name}"
        );
        ensure!(
            stamp(&photo.path)? == revision,
            "Original changed while checking {name}"
        );
        let mut available = false;
        if continuing {
            let target = within(&out, &out.join(&location))?;
            if opt.reference {
                ensure!(!target.try_exists()?, "A local file shadows a reference");
                available = within(&out, &sidecar(&target)?)?.try_exists()?;
                verified += usize::from(available);
            } else if target.try_exists()? {
                ensure!(
                    target.is_file() && digest(&target)? == fingerprint,
                    "The copied original differs from the source. Check {name} before continuing."
                );
                verified += 1;
                available = true;
            }
        }
        if !opt.reference {
            bytes += revision.0;
        }
        checked_bytes += revision.0;
        version_count += photo.versions.len();
        for v in &photo.versions {
            // Bind the approval to the decoded framing, even if the
            // installed decoder changes between review and copy.
            if v["settings"]["crop"].is_array() || v["settings"]["rotation"].is_array() {
                framing.update(serde_json::to_vec(&(
                    &v["id"],
                    &v["settings"]["crop"],
                    &v["settings"]["rotation"],
                ))?);
            }
            if v["status"].is_string() {
                review.push(json!({"photo":name,"version":v["name"],"status":v["status"],"skipped":v["skipped"]}));
            }
            if int(&v["star"]) > 0 {
                stars += 1;
            }
            if let Some(id) = v["stack"].as_i64() {
                stacks.insert(id);
            }
        }
        let companion = if opt.reference {
            Vec::new()
        } else {
            companions(&photo.path)?
        };
        for (c, _) in &companion {
            bytes += c.metadata()?.len();
        }
        let mut item = Original {
            photo,
            location,
            revision,
            digest: fingerprint,
            companions: companion,
            edit_state: None,
            verified: available,
        };
        if continuing {
            item.edit_state = changes.preview(&out, &item)?;
        }
        planned.push(item);
    }
    check_stop()?;
    drop(catalog.adjustments);
    checking.update(checking.total, checked_bytes);
    let mut inventory = checkpoint::inventory(&planned, &extra, &meta)?;
    let index = opt.reference.then(|| references.encode()).transpose()?;
    if let Some(data) = &index {
        inventory["references"] = json!(hash(data));
        bytes += data.len() as u64;
    }
    let mut issues = if opt.resume {
        checkpoint::issues(&existing, &catalog.signature, &inventory)
    } else {
        vec![]
    };
    if opt.reference && continuing {
        let old = references::Map::load(&out)?.context("Missing referenced project index")?;
        if !references.preserves(&old)
            || (opt.resume && existing["references"] != inventory["references"])
        {
            issues.push("Reconnect all previously linked photos. A refresh cannot remove or replace existing originals.");
        }
    }
    ensure!(
        !opt.write || issues.is_empty(),
        "Cannot resume. {}",
        issues.join(" ")
    );
    ensure!(
        !opt.write || !planned.is_empty(),
        "No originals found. Reconnect the source folders."
    );
    let token = hash(&serde_json::to_vec(&(
        &catalog.signature,
        format!("{:x}", framing.finalize()),
        (opt.resume, opt.refresh, opt.no_installed, &custom),
        &catalog.roots,
        &out,
        &planned,
        &changes,
        &inventory,
        verified,
        &extra,
        &existing,
    ))?);
    let companions: usize = planned.iter().map(|item| item.companions.len()).sum();
    for name in ["catalog.lrcat", "catalog.lrcat-wal"] {
        let item = catalog.snapshot.path().join(name);
        if item.is_file() {
            bytes += item.metadata()?.len();
        }
    }
    let mut details = json!({
        "format": format, "catalog": path, "redirects": redirects,
        "complete": false, "signature": catalog.signature,
        "inventory": inventory, "noInstalled": opt.no_installed
    });
    if opt.reference {
        details["storage"] = json!("referenced");
        details["references"] = inventory["references"].clone();
    }
    if !custom.is_empty() {
        details["customPresetFolders"] = json!(custom);
    }
    let mut record = record::prepare(details, &missing)?;
    let mut report = json!({"plan":token,"catalog":path,"root":out,"roots":catalog.roots,"files":planned.len(),"companions":companions,"virtualCopies":version_count-planned.len(),"collections":catalog.groups.len(),"stacks":stacks.len(),"rated":stars,"bytes":bytes,"missing":missing,"unsupported":unsupported,"presets":extra.len(),"presetFolders":presets,"review":review,"written":false});
    // Paths can overlap or two roots may refer to the same drive.
    // Preserve the catalog's actual root IDs instead of inferring by prefix.
    report["missingRootIds"] = json!(missing_roots);
    report["storage"] = json!(if opt.reference { "referenced" } else { "copy" });
    report["referencedBytes"] = json!(if opt.reference { checked_bytes } else { 0 });
    report["presetReview"] = preset_review.finish().1;
    report["resumeIssues"] = json!(issues);
    report["alreadyVerified"] = json!(verified);
    if continuing {
        report["conflicts"] = json!(changes.conflicts());
        report["changes"] = serde_json::to_value(changes)?;
    }
    if !opt.write {
        return Ok(report);
    }
    ensure!(
        opt.expect.as_ref().is_none_or(|s| s == &token),
        "Migration changed. Check the project again."
    );
    ensure!(
        destination_anchor.current(),
        "The destination changed during the check. Reconnect the drive and check again."
    );
    if !continuing {
        fs::create_dir(&out)?;
    }
    let _guard = lock(&out)?;
    if continuing {
        ensure!(
            record::read(&info)? == existing,
            "Project changed. Check again."
        );
        let live = if opt.reference {
            Imported::default()
        } else {
            Imported::read(&out, &check_stop)?
        };
        for item in &planned {
            ensure!(
                live.target(&out, item.photo, &item.digest)? == item.location,
                "Project files moved. Check the migration again."
            );
        }
    }
    ensure!(
        destination_anchor.current(),
        "The destination changed before copying. Check the drive again."
    );
    if let Some(index) = &index {
        references.install(&out, index)?;
    }
    write_json(&info, &record, continuing)?;
    let active = checkpoint::Active::saved(&out, &info)?;
    let archive = within(&out, &meta.join("migration").join(&catalog.signature))?;
    fs::create_dir_all(&archive)?;
    for name in ["catalog.lrcat", "catalog.lrcat-wal"] {
        let file = catalog.snapshot.path().join(name);
        if file.exists() {
            active.check()?;
            copy(&out, &file, &archive.join(name))?;
        }
    }
    let total = planned.len() + extra.len();
    let mut conflicts = 0;
    let mut done = 0;
    let mut copied = 0;
    for (source, target, digest) in extra {
        if stop() {
            return Err(transfer::stopped(
                "Migration paused. Resume to verify and continue.",
            ));
        }
        active.check()?;
        copy_verified(&source, &within(&out, &target)?, &digest)?;
        done += 1;
        transfer::progress("Copying presets", done, total, copied);
    }
    for item in &planned {
        let photo = item.photo;
        let location = &item.location;
        if stop() {
            return Err(transfer::stopped(
                "Migration paused. Resume to verify and continue.",
            ));
        }
        ensure!(
            stamp(&photo.path)? == item.revision,
            "Source changed during migration"
        );
        active.check()?;
        let target = within(&out, &out.join(location))?;
        if continuing && !opt.reference {
            ensure!(
                target.try_exists()? == item.verified,
                "Original location changed. Check the migration again."
            );
        }
        let moved = location != &photo.target;
        let h = item.digest.as_str();
        if opt.reference {
            ensure!(
                !target.try_exists()? && digest(&photo.path)? == h,
                "Referenced source changed during migration"
            );
            fs::create_dir_all(target.parent().context("Missing edit folder")?)?;
            within(&out, &target)?;
        } else if moved {
            // Never recreate a vanished file at a relocated path.
            let current = document(&within(&out, &sidecar(&target)?)?)?;
            ensure!(
                current["source"] == h && digest(&target)? == h && digest(&photo.path)? == h,
                "Reconnected original changed during refresh"
            );
        } else {
            copy_verified(&photo.path, &target, h)?;
        }
        for (c, sha) in &item.companions {
            active.check()?;
            let relative = c.strip_prefix(photo.path.parent().unwrap())?;
            let dest = within(&out, &target.parent().unwrap().join(relative))?;
            // Retain the original companion name privately after a rename.
            // It may belong to a different photo in the new folder.
            if moved || (dest.try_exists()? && digest(&dest)? != *sha) {
                let archived = archive
                    .join("companions")
                    .join(sha)
                    .join(&photo.target)
                    .join(relative);
                copy_verified(c, &within(&out, &archived)?, sha)?;
            } else {
                copy_verified(c, &dest, sha)?;
            }
        }
        let sc = within(&out, &sidecar(&target)?)?;
        let existed = sc.try_exists()?;
        let mut doc = if existed {
            document(&sc)?
        } else {
            json!({"format":"kehpt.photo/1","source":h,"versions":[]})
        };
        ensure!(doc["source"] == h, "Changed original in destination");
        if continuing {
            let live = existed.then(|| changes::revision(&doc)).transpose()?;
            ensure!(
                live == item.edit_state,
                "Project edits changed. Check the migration again."
            );
        }
        let before = doc.clone();
        conflicts += merge(&mut doc, &photo.versions, |_, _, _| {})?;
        if doc != before {
            active.check()?;
            commit(&out, &sc, &doc, existed.then_some(&before))?;
        }
        done += 1;
        if !opt.reference {
            copied += item.revision.0;
        }
        transfer::progress("Verifying photographs", done, total, copied);
    }
    ensure!(
        classic::signature(&path)? == catalog.signature,
        "Source catalog changed. Review a refresh."
    );
    active.check()?;
    report["written"] = json!(true);
    report["conflicts"] = json!(conflicts);
    let report_hash = {
        let bytes = serde_json::to_vec_pretty(&report)?;
        atomic(&archive.join("report.json"), &bytes, true)?;
        (!missing.is_empty()).then(|| hash(&bytes))
    };
    write_json(
        &archive.join("collections.json"),
        &json!(catalog.groups),
        true,
    )?;
    active.check()?;
    ensure!(
        record::read(&info)? == record,
        "The project checkpoint changed. Check the copy again."
    );
    drop(active);
    record["complete"] = json!(true);
    if let Some(digest) = report_hash {
        record["reportSha256"] = json!(digest);
    }
    write_json(&info, &record, true)?;
    Ok(report)
}
