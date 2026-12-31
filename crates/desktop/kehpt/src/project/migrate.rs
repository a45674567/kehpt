use super::*;
use std::collections::{BTreeSet, HashMap};

#[derive(clap::Args)]
pub struct Options {
    catalog: PathBuf,
    destination: PathBuf,
    /// Map a root ID in the preview onto a local folder. May be repeated.
    #[arg(long, value_name = "ID=FOLDER")]
    root: Vec<String>,
    /// Include a folder of Lightroom user presets.
    #[arg(long)]
    presets: Vec<PathBuf>,
    #[arg(long)]
    no_installed: bool,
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
fn merge(doc: &mut Value, incoming: &[Value]) -> Result<usize> {
    let mut conflicts = 0;
    let versions = doc["versions"].as_array_mut().context("Invalid versions")?;
    for input in incoming {
        let mut v = input.clone();
        let fingerprint = working(&v)?;
        v["baseline"] = json!(fingerprint);
        v["imported"] = json!(fingerprint);
        let Some(i) = versions.iter().position(|s| s["id"] == v["id"]) else {
            versions.push(v);
            continue;
        };
        let previous = &versions[i];
        if previous["imported"] == fingerprint {
            continue;
        }
        if previous["baseline"] == working(previous)?
            && previous.get("history").is_none()
            && previous.get("snapshots").is_none()
        {
            versions[i] = v;
        } else {
            versions[i]["imported"] = json!(fingerprint);
            v["id"] = json!(format!("{}-{}", text(&v["id"]), fingerprint));
            v["name"] = json!(format!("Lightroom · {}", text(&v["name"])));
            if !versions.iter().any(|s| s["id"] == v["id"]) {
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
    fn read(dir: &Path) -> Result<Self> {
        let mut map = HashMap::new();
        for sc in walk(dir)? {
            let Some(photo) = reconnect::owner(&sc) else {
                continue;
            };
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
        Ok(Self(map))
    }

    fn target(&self, dir: &Path, photo: &classic::Photo) -> Result<PathBuf> {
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
            ensure!(
                digest(&target)? == *source && digest(&photo.path)? == *source,
                "Changed original for {}. Check the project before refreshing.",
                path.display()
            );
        }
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
    let existing = if opt.refresh || opt.resume {
        let previous = read_json(&info, 16 << 20)?;
        ensure!(
            previous["format"] == "kehpt.project/1" && previous["catalog"] == json!(path),
            "Choose the same catalog and project"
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
    let catalog = classic::load(&path, &redirects)?;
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
    presets.extend(opt.presets);
    presets.sort();
    presets.dedup();
    let mut extra = vec![];
    let mut bytes = 0u64;
    for dir in &presets {
        let base = root(dir)?;
        ensure!(
            !out.starts_with(&base) && !base.starts_with(&out),
            "Keep preset sources outside the destination"
        );
        for p in walk(&base)? {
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
    let mut missing = vec![];
    let mut unsupported = vec![];
    let mut planned = vec![];
    let mut samples = vec![];
    let mut review = vec![];
    let mut names = BTreeSet::new();
    let mut version_count = 0;
    let mut stars = 0;
    let imported = if opt.refresh || opt.resume {
        Imported::read(&out)?
    } else {
        Imported::default()
    };
    let mut stacks = BTreeSet::new();
    for photo in &catalog.photos {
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
            continue;
        }
        let location = imported.target(&out, photo)?;
        let name = relative(&location)?;
        ensure!(
            names.insert(name.to_lowercase()),
            "Ambiguous destination {name}"
        );
        let revision = stamp(&photo.path)?;
        bytes += revision.0;
        version_count += photo.versions.len();
        for v in &photo.versions {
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
        let companion = companions(&photo.path)?;
        for (c, _) in &companion {
            bytes += c.metadata()?.len();
        }
        samples.push((name, revision, &photo.path, companion.clone()));
        planned.push((photo, companion, location));
    }
    ensure!(
        !opt.write || !planned.is_empty(),
        "No originals found. Reconnect the source folders."
    );
    let token = hash(&serde_json::to_vec(&(
        &catalog.signature,
        &catalog.roots,
        &out,
        &samples,
        &extra,
        &existing,
    ))?);
    let companions: usize = planned.iter().map(|(_, a, _)| a.len()).sum();
    for name in ["catalog.lrcat", "catalog.lrcat-wal"] {
        let item = catalog.snapshot.path().join(name);
        if item.is_file() {
            bytes += item.metadata()?.len();
        }
    }
    let mut report = json!({"plan":token,"catalog":path,"root":out,"roots":catalog.roots,"files":planned.len(),"companions":companions,"virtualCopies":version_count-planned.len(),"collections":catalog.groups.len(),"stacks":stacks.len(),"rated":stars,"bytes":bytes,"missing":missing,"unsupported":unsupported,"presets":extra.len(),"presetFolders":presets,"review":review,"written":false});
    if !opt.write {
        return Ok(report);
    }
    ensure!(
        opt.expect.as_ref().is_none_or(|s| s == &token),
        "Migration changed. Check the project again."
    );
    if !opt.resume && !opt.refresh {
        fs::create_dir(&out)?;
    }
    let _guard = lock(&out)?;
    if opt.refresh || opt.resume {
        ensure!(
            read_json(&info, 16 << 20)? == existing,
            "Project changed. Check again."
        );
    }
    if opt.refresh || opt.resume {
        let live = Imported::read(&out)?;
        for (photo, _, location) in &planned {
            ensure!(
                live.target(&out, photo)? == *location,
                "Project files moved. Check the migration again."
            );
        }
    }
    let mut record = json!({"format":"kehpt.project/1","catalog":path,"redirects":redirects,"complete":false,"signature":catalog.signature,"missing":missing});
    if opt.resume {
        ensure!(
            existing["signature"] == catalog.signature,
            "Source changed. Review a refresh instead."
        );
    }
    write_json(&info, &record, info.try_exists()?)?;
    let archive = within(&out, &meta.join("migration").join(&catalog.signature))?;
    fs::create_dir_all(&archive)?;
    for name in ["catalog.lrcat", "catalog.lrcat-wal"] {
        let file = catalog.snapshot.path().join(name);
        if file.exists() {
            copy(&out, &file, &archive.join(name))?;
        }
    }
    let stop = transfer::stop_token();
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
        copy_verified(&source, &within(&out, &target)?, &digest)?;
        done += 1;
        transfer::progress("Copying presets", done, total, copied);
    }
    for (index, (photo, companion, location)) in planned.iter().enumerate() {
        if stop() {
            return Err(transfer::stopped(
                "Migration paused. Resume to verify and continue.",
            ));
        }
        ensure!(
            stamp(&photo.path)? == samples[index].1,
            "Source changed during migration"
        );
        let target = within(&out, &out.join(location))?;
        let moved = location != &photo.target;
        let h = if moved {
            // Never recreate a vanished file at a relocated path.
            let source = digest(&photo.path)?;
            let current = document(&within(&out, &sidecar(&target)?)?)?;
            ensure!(
                current["source"] == source && digest(&target)? == source,
                "Reconnected original changed during refresh"
            );
            source
        } else {
            copy(&out, &photo.path, &target)?
        };
        for (c, sha) in companion {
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
        let before = doc.clone();
        conflicts += merge(&mut doc, &photo.versions)?;
        if doc != before {
            commit(&out, &sc, &doc, existed.then_some(&before))?;
        }
        done += 1;
        copied += samples[index].1 .0;
        transfer::progress("Verifying photographs", done, total, copied);
    }
    ensure!(
        classic::signature(&path)? == catalog.signature,
        "Source catalog changed. Review a refresh."
    );
    report["written"] = json!(true);
    report["conflicts"] = json!(conflicts);
    write_json(&archive.join("report.json"), &report, true)?;
    write_json(
        &archive.join("collections.json"),
        &json!(catalog.groups),
        true,
    )?;
    record["complete"] = json!(true);
    write_json(&info, &record, true)?;
    Ok(report)
}
