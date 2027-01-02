//! Portable delivery reads saved versions. Only a gallery-local identifier and
//! numbered filenames cross the boundary between a client and the project.
pub(super) mod history;
pub(super) mod queue;
mod relocate;
use super::*;
pub(super) use relocate::locate;
use std::collections::{BTreeMap, BTreeSet};

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    output: PathBuf,
    /// Include all non-rejected versions. By default only picks are delivered.
    #[arg(long, conflicts_with_all=["selection","favourites"])]
    all: bool,
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u8).range(0..=5),conflicts_with="favourites")]
    min_stars: u8,
    /// Read the desktop's ordered version references on stdin.
    #[arg(long, hide = true, conflicts_with = "favourites")]
    selection: bool,
    /// Make an offline proof gallery using this title.
    #[arg(long, conflicts_with = "favourites")]
    proof: Option<String>,
    /// Render the versions in a returned proof list.
    #[arg(long)]
    favourites: Option<PathBuf>,
    /// Use the verified proof adjustments for every changed favourite.
    #[arg(long, requires = "favourites", conflicts_with = "proof_choices")]
    as_proofed: bool,
    /// Desktop selection of changed returns, indexed within a checked review.
    #[arg(long, hide = true, requires = "favourites")]
    proof_choices: bool,
    /// Limit the long edge in pixels. Proofs default to 2048.
    #[arg(long,value_parser=clap::value_parser!(u32).range(320..=16384))]
    edge: Option<u32>,
    /// Keep local JPEG checkpoints until the batch is published or discarded.
    #[arg(long)]
    resumable: bool,
    /// Recheck a saved batch and reuse its verified JPEGs. See project export-queue.
    #[arg(long, conflicts_with_all=["selection","proof","favourites","edge","all","min_stars","resumable"])]
    resume: Option<String>,
    /// Publish only the exact batch checked with the same options.
    #[arg(long, requires = "expect")]
    write: bool,
    #[arg(long, requires = "write")]
    expect: Option<String>,
}

fn receipt(dir: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid proof gallery identifier"
    );
    within(dir, &dir.join(".kehpt/proofs").join(format!("{id}.json")))
}

// Take only gallery references from a client. Edit choices always come from
// the photographer's review, including when we reopen a local checkpoint.
#[derive(serde::Serialize, serde::Deserialize)]
struct Favourites {
    gallery_id: String,
    favourites: Vec<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ReturnBatch {
    client: Favourites,
    proofed: Vec<usize>,
}

fn returns(dir: &Path, client: &Favourites) -> Result<Vec<Value>> {
    let id = client.gallery_id.as_str();
    let private = read_json(&receipt(dir, id)?, 64 << 20)
        .context("This gallery was not issued from this project")?;
    ensure!(
        private["format"] == "kehpt.proof/1" && private["gallery_id"] == id,
        "Invalid project proof record"
    );
    let issued = private["issued"]
        .as_object()
        .context("Missing proof records")?;
    // Multiple versions of one photo share a path. Identical originals
    // issued under different paths cannot be distinguished after a move.
    let mut paths = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for entry in issued.values() {
        let (source, path) = (text(&entry["source"]), text(&entry["path"]));
        if paths
            .insert(source, path)
            .is_some_and(|previous| previous != path)
        {
            ambiguous.insert(source);
        }
    }
    let mut seen = BTreeSet::new();
    let mut chosen = Vec::new();
    for name in &client.favourites {
        ensure!(seen.insert(name), "Duplicate favourite");
        let entry = issued
            .get(name)
            .context("Unknown photo in favourites list")?;
        ensure!(
            entry["source"].is_string()
                && entry["recipe"].is_string()
                && entry["path"].is_string()
                && entry["id"].is_string(),
            "Damaged project proof record"
        );
        let mut record = entry.clone();
        record["duplicate_source"] = json!(ambiguous.contains(text(&entry["source"])));
        chosen.push(record);
    }
    Ok(chosen)
}
fn key(row: &Value) -> (&str, &str) {
    (text(&row["path"]), text(&row["id"]))
}

// The gallery receipt holds a fingerprint, never a recipe supplied by a
// client. Resolve it against this version only. Return a compact locator so
// even a large proof review need not send mask data back to the desktop.
fn issued_settings<'a>(
    dir: &Path,
    row: &'a Value,
    neutral: &'a Value,
    fingerprint: &Value,
) -> Result<Option<(Value, &'a Value)>> {
    let history = row["history"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .enumerate()
        .rev()
        .map(|(i, h)| (json!({"history":i}), &h["settings"]));
    let snapshots = row["snapshots"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, v)| (json!({"snapshot":name}), v));
    for (location, value) in history
        .chain(snapshots)
        .chain([(json!({"neutral":true}), neutral)])
    {
        let mut candidate = settings(value)?;
        if *fingerprint == candidate.fingerprint()? {
            // A missing historic mask disables that alternative only.
            return Ok(masks::load(dir, &mut candidate.masks)
                .is_ok()
                .then_some((location, value)));
        }
    }
    Ok(None)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Choices {
    review: String,
    proofed: Vec<usize>,
}

fn checkpoint(stop: &impl Fn() -> bool) -> Result<()> {
    if stop() {
        return Err(transfer::stopped(
            "Stopped before publishing. No delivery was created.",
        ));
    }
    Ok(())
}

pub(super) fn publish(stage: tempfile::TempDir, out: &Path) -> Result<()> {
    // Never overwrite a directory that appeared during rendering, even an empty one.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, stage.path(), CWD, out, RenameFlags::NOREPLACE)
            .context("Cannot publish without replacing another folder")?;
    }
    #[cfg(windows)]
    fs::rename(stage.path(), out)?;
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    anyhow::ensure!(false, "This platform cannot safely publish a folder");
    let _ = stage.keep();
    Ok(())
}

pub(super) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let out = destination(&opt.output)?;
    let (project, sources) = references::Batch::start(&dir, &out)?;
    ensure!(
        !out.starts_with(&dir) && !out.try_exists()?,
        "Choose an unused folder outside this project"
    );
    let parent = out
        .parent()
        .filter(|p| p.is_dir())
        .context("Choose an existing parent folder")?;
    let resumable = opt.resumable || opt.resume.is_some();
    if resumable {
        queue::check_destination(&out)?;
    }
    let mut proof = opt.proof;
    let mut edge = opt.edge.or(proof.as_ref().map(|_| 2048));
    let stop = transfer::stop_token();
    checkpoint(&stop)?;
    let _guard = if opt.write { Some(lock(&dir)?) } else { None };
    let mut client = None;
    let mut saved_choices = Vec::new();
    let mut selected = if let Some(plan) = opt.resume.as_deref() {
        let saved = queue::Batch::resume(&dir, plan, &out)?;
        edge = saved.edge;
        proof = saved.proof_title;
        match saved.selection {
            queue::Selection::Versions(rows) => Some(rows),
            queue::Selection::Returns(batch) => {
                client = Some(batch.client);
                saved_choices = batch.proofed;
                None
            }
        }
    } else if opt.selection {
        Some(serde_json::from_reader::<_, Vec<Value>>(
            std::io::stdin().take(64 << 20),
        )?)
    } else {
        None
    };
    if let Some(title) = &proof {
        ensure!(
            !title.trim().is_empty() && title.chars().count() <= 120,
            "Enter a gallery title of 1–120 characters"
        );
        ensure!(edge.is_some(), "Missing proof size");
    }
    if let Some(file) = &opt.favourites {
        let list = read_json(file, 4 << 20)?;
        ensure!(list.is_object(), "Expected a saved favourites list");
        client = Some(serde_json::from_value(list).context("Expected a saved favourites list")?);
    }
    if let Some(list) = &client {
        selected = Some(returns(&dir, list)?);
    }
    let gallery = client.as_ref().map(|list| list.gallery_id.as_str());
    let choices = opt
        .proof_choices
        .then(|| serde_json::from_reader::<_, Choices>(std::io::stdin().take(4 << 20)))
        .transpose()?;
    let mut chosen = BTreeSet::new();
    let indices = choices
        .as_ref()
        .map_or(&saved_choices, |selection| &selection.proofed);
    for &i in indices {
        ensure!(chosen.insert(i), "Duplicate proof choice");
    }
    sources.recheck(&dir)?;
    let folder = scan_project(&dir, project, sources.map.as_ref())?;
    let photos = folder["photos"].as_array().context("Missing photo list")?;
    let by_key: BTreeMap<_, _> = photos.iter().map(|r| (key(r), r)).collect();
    let moved = if let (Some(_), Some(rows)) = (&gallery, &mut selected) {
        relocate::resolve(&dir, rows, &by_key, &stop)?
    } else {
        Vec::new()
    };
    let pairs = if let Some(ref rows) = selected {
        let mut seen = BTreeSet::new();
        rows.iter()
            .map(|ref_| {
                let k = key(ref_);
                ensure!(seen.insert(k), "Duplicate photo version");
                let &row = by_key
                    .get(&k)
                    .context("A selected version is missing. Reload the folder.")?;
                if opt.selection {
                    ensure!(
                        ["revision", "stamp", "source"]
                            .iter()
                            .all(|field| ref_[*field] == row[*field]),
                        "A selection changed. Reload the folder before exporting."
                    );
                }
                Ok((row, ref_))
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        photos
            .iter()
            .filter(|v| {
                if opt.all {
                    int(&v["flag"]) >= 0
                } else {
                    int(&v["flag"]) == 1
                }
            })
            .filter(|v| int(&v["star"]) >= i64::from(opt.min_stars))
            .map(|r| (r, &Value::Null))
            .collect()
    };
    let count = pairs.len();
    ensure!(count > 0, "No matching versions to deliver");
    let mut versions = Vec::with_capacity(count);
    let neutral = json!({});
    let mut review = Vec::new();
    let mut proofed = Vec::new();
    let mut records = Vec::new();
    for (i, (row, requested)) in pairs.into_iter().enumerate() {
        checkpoint(&stop)?;
        transfer::progress("Checking originals", i, count, 0);
        ensure!(
            row["legacy"] != true,
            "Use classic delivery for database edits"
        );
        ensure!(
            int(&row["flag"]) >= 0,
            "A selected version is rejected. Review the flags first."
        );
        let name = text(&row["path"]);
        let path = sources.path_for_verification(&dir, row)?;
        let source = digest(&path)?;
        ensure!(
            row["stamp"] == json!(stamp(&path)?)
                && (row["source"].is_null() || row["source"] == source),
            "Original changed: {name}"
        );
        let mut settings = settings(&row["settings"])?;
        let recipe = settings.fingerprint()?;
        masks::load(&dir, &mut settings.masks)?;
        let changed = gallery.is_some() && requested["recipe"] != recipe;
        ensure!(
            gallery.is_none() || requested["source"] == source,
            "The original changed since proofing: {name}"
        );
        let mut entry = json!({"path":name,"id":row["id"],"recipe":recipe,"source":source,"revision":row["revision"],"stamp":row["stamp"]});
        if let Some(list) = &client {
            entry["proof_recipe"] = requested["recipe"].clone();
            entry["proof_file"] = json!(list.favourites[i]);
            entry["proof_revision"] = requested["revision"].clone();
        }
        let mut render = &row["settings"];
        if changed {
            let previous = issued_settings(&dir, row, &neutral, &requested["recipe"])?;
            let use_proof = opt.as_proofed || chosen.remove(&i);
            if use_proof {
                render = previous.as_ref().with_context(|| format!(
                    "Proof settings unavailable for {name}. Check history, snapshots and saved masks."
                ))?.1;
                proofed.push(i);
            }
            review.push(json!({
                "path":name,"version":row["name"],"id":row["id"],"index":i,
                "previous":previous.map(|(locator,_)|locator),"proofed":use_proof
            }));
        }
        records.push(entry);
        versions.push((row, render));
    }
    sources.recheck(&dir)?;
    ensure!(chosen.is_empty(), "Select only changed client favourites");
    let review_id = hash(&serde_json::to_vec(&(
        &dir, &out, &client, &proof, edge, &records, &moved,
    ))?);
    if let Some(choices) = choices {
        ensure!(
            choices.review == review_id,
            "The proof review changed. Check the delivery again."
        );
    }
    let mut plan = hash(&serde_json::to_vec(&(&review_id, &proofed))?);
    if resumable {
        transfer::progress("Checking saved batch", 0, count, 0);
        plan = queue::identity(&plan, &records)?;
        ensure!(
            opt.resume.as_ref().is_none_or(|saved| *saved == plan),
            "The originals, edits, delivery settings or renderer changed. Start a new batch."
        );
        checkpoint(&stop)?;
    }
    let mut report = json!({"plan":plan,"output":out,"count":count,"changed":review,"gallery":gallery,"edge":edge,"written":false});
    if let Some(title) = &proof {
        report["proof_title"] = json!(title);
    }
    if gallery.is_some() {
        report["moved"] = Value::Array(moved);
        report["review"] = json!(review_id);
        report["proofed"] = json!(proofed.len());
    }
    if !opt.write {
        if resumable {
            report["cached"] = json!(queue::Batch::available(&dir, &plan)?);
        }
        if opt.resume.is_some() {
            report["saved_versions"] = Value::Array(
                versions
                    .iter()
                    .enumerate()
                    .map(|(i, (row, _))| {
                        let mut version = json!({"path":row["path"], "name":row["name"]});
                        if let Some(list) = &client {
                            version["proof"] = json!(list.favourites[i]);
                            version["edit"] = json!(history::edit(
                                &records[i],
                                proofed.binary_search(&i).is_ok()
                            ));
                        }
                        version
                    })
                    .collect(),
            );
        }
        // Returned names belong to the gallery, never the file system. Give
        // the desktop only verified references to the local versions.
        if gallery.is_some() {
            report["returned"]=Value::Array(records.iter().map(|r|json!({"path":r["path"],"id":r["id"],"revision":r["revision"],"stamp":r["stamp"]})).collect());
        }
        return Ok(report);
    }
    ensure!(
        opt.expect.as_deref() == Some(&plan),
        "The reviewed delivery changed. Check it again."
    );
    let cache = if resumable {
        let returned = client.map(|client| ReturnBatch {
            client,
            proofed: proofed.clone(),
        });
        Some(queue::Batch::begin(
            &dir,
            &plan,
            &out,
            edge,
            proof.as_deref(),
            &records,
            returned,
        )?)
    } else {
        None
    };
    let mut reused = 0usize;
    sources.before_write(&dir, &out)?;
    let stage = tempfile::Builder::new()
        .prefix(".kehpt-delivery-")
        .tempdir_in(parent)?;
    let mut entries = Vec::with_capacity(count);
    let mut issued = BTreeMap::new();
    let mut history = Vec::with_capacity(count);
    let mut bytes = 0;
    for (i, ((v, render), record)) in versions.into_iter().zip(&records).enumerate() {
        checkpoint(&stop)?;
        let id = i + 1;
        let cached = if let Some(batch) = &cache {
            transfer::progress("Verifying saved JPEGs", i, count, bytes);
            batch.reuse(id)?
        } else {
            None
        };
        let (data, stage_name) = if let Some(data) = cached {
            // Recheck just before reuse, as the renderer does for fresh frames.
            let path = sources.path_for_verification(&dir, v)?;
            ensure!(
                v["stamp"] == json!(stamp(&path)?) && record["source"] == digest(&path)?,
                "Original changed before resume"
            );
            reused += 1;
            (data, "Verifying saved JPEGs")
        } else {
            transfer::progress("Rendering JPEGs", i, count, bytes);
            let version = json!({
                "path":v["path"],"stamp":record["stamp"],"settings":render,"source":record["source"]
            });
            let data = render_delivery(&dir, &version, edge, RenderSource::Batch(&sources))
                .with_context(|| format!("Could not render {}", text(&v["path"])))?;
            if let Some(batch) = &cache {
                batch.save(id, &data)?;
            }
            (data, "Rendering JPEGs")
        };
        let name = format!("photo-{id:06}.jpg");
        let target = stage.path().join(&name);
        atomic(&target, &data, false)?;
        let sha = hash(&data);
        ensure!(digest(&target)? == sha, "JPEG verification failed");
        bytes += data.len() as u64;
        entries.push(json!({"file":name,"id":id,"sha256":sha}));
        history.push(history::entry(
            v,
            record,
            &name,
            &sha,
            proofed.binary_search(&i).is_ok(),
        ));
        issued.insert(name, record);
        transfer::progress(stage_name, id, count, bytes);
    }
    checkpoint(&stop)?;
    let mut manifest = json!({"completed":true,"entries":entries});
    let mut private = None;
    // Each attempt issues a fresh gallery only after every JPEG is verified.
    // The queue never stores a client identifier or a proof receipt.
    if let Some(title) = proof {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let page = edit::proof_page(&title, &manifest["entries"], &id, None)?;
        atomic(&stage.path().join("index.html"), page.as_bytes(), false)?;
        manifest["gallery_id"] = json!(id);
        manifest["title"] = json!(title);
        report["gallery"] = json!(id);
        let path = receipt(&dir, &id)?;
        let data =
            serde_json::to_vec(&json!({"format":"kehpt.proof/1","gallery_id":id,"issued":issued}))?;
        ensure!(data.len() <= 64 << 20, "Too many photos for one gallery");
        private = Some((path, data));
    }
    write_json(&stage.path().join("manifest.json"), &manifest, false)?;
    checkpoint(&stop)?;
    sources.before_write(&dir, &out)?;
    if let Some((path, data)) = &private {
        fs::create_dir_all(path.parent().unwrap())?;
        atomic(path, data, false)?;
    }
    if let Err(error) = publish(stage, &out) {
        if let Some((path, data)) = private {
            if fs::read(&path).is_ok_and(|v| v == data) {
                let _ = fs::remove_file(path);
            }
        }
        return Err(error);
    }
    if let Some(batch) = cache {
        // Publication succeeded. Cleanup failure must not invite a second delivery.
        report["reused"] = json!(reused);
        report["cleanup_pending"] = json!(batch.discard().is_err());
    }
    let kind = if report["proof_title"].is_string() {
        "proof"
    } else if report["gallery"].is_string() {
        "returns"
    } else {
        "batch"
    };
    history::record(&dir, &out, kind, &mut report, history);
    report["written"] = json!(true);
    report["bytes"] = json!(bytes);
    Ok(report)
}
