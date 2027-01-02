//! Reconnect a closed catalog without opening SQLite, checking photo roots,
//! loading presets or changing the last migration report.
use super::*;

#[derive(clap::Args)]
pub struct Options {
    folder: PathBuf,
    catalog: PathBuf,
    /// Save only the catalog location verified in the preview.
    #[arg(long, requires = "expect")]
    write: bool,
    /// The plan returned by the read-only check.
    #[arg(long, requires = "write")]
    expect: Option<String>,
}

pub(super) fn run(opt: Options) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let info = within(&dir, &dir.join(".kehpt/project.json"))?;
    let anchor = transfer::Anchor::open(info.parent().context("Missing project folder")?)?;
    let project = record::read(&info)?;
    ensure!(
        (project["format"] == "kehpt.project/1" || project["format"] == references::FORMAT)
            && project["complete"].is_boolean()
            && project["catalog"].is_string()
            && project["signature"].is_string(),
        "Open a Lightroom project"
    );
    ensure!(!opt.catalog.is_symlink(), "Choose the original catalog");
    let path = absolute(&opt.catalog)?;
    ensure!(
        photo::ext(&path) == "lrcat" && !path.starts_with(&dir),
        "Choose the Lightroom Classic .lrcat file outside this project"
    );
    ensure!(
        project["catalog"] != json!(path),
        "This catalog is already linked"
    );
    let plan = hash(&serde_json::to_vec(&(
        "locate-catalog",
        &dir,
        &path,
        &project,
    ))?);
    if opt.write {
        ensure!(
            opt.expect.as_ref() == Some(&plan),
            "The project or catalog location changed. Check the location again."
        );
    }
    let stop = transfer::stop_token();
    let check = || -> Result<()> {
        if stop() {
            return Err(transfer::stopped(
                "Catalog check stopped. The saved location is unchanged.",
            ));
        }
        Ok(())
    };
    check()?;
    let before = classic::files(&path, stamp)?;
    let mut scan = Scan::new("Verifying Lightroom catalog", before.len());
    let mut bytes = 0;
    let mut fingerprints = Vec::new();
    for (file, suffix, (size, _)) in &before {
        let digest =
            digest_with_progress(fs::File::open(file)?.take(size.saturating_add(1)), |n| {
                check()?;
                bytes += n as u64;
                scan.update(fingerprints.len(), bytes);
                Ok(())
            })?;
        fingerprints.push((file.clone(), *suffix, digest));
    }
    ensure!(project["signature"] == classic::combined(&fingerprints),
        "This catalog or its write-ahead log differs from the last copy. Choose the unchanged catalog or start a separate project.");
    scan.update(scan.total, bytes);

    // A legacy checkpoint above 16 MiB is streamed into a compact summary.
    // Never replace its inline list unless a complete second copy survives.
    if info.metadata()?.len() > record::LIMIT {
        missing::list(&dir).context("Cannot preserve the original list of offline photos. Restore the migration report before changing the catalog location.")?;
    }
    let mut next = project.clone();
    // A second move must retain the location recorded at copy time.
    if next["complete"] == true && next.get("reportCatalog").is_none() {
        next["reportCatalog"] = project["catalog"].clone();
    }
    next["catalog"] = json!(path);
    let data = serde_json::to_vec_pretty(&next)?;
    ensure!(
        data.len() as u64 <= record::LIMIT,
        "Project details exceed 16 MiB"
    );
    ensure!(
        anchor.current(),
        "Project drive disconnected. Check the location again."
    );
    let _guard = opt.write.then(|| lock(&dir)).transpose()?;
    ensure!(
        anchor.current() && record::read(&within(&dir, &info)?)? == project,
        "Project changed. Check the location again."
    );
    ensure!(
        classic::files(&path, stamp)? == before,
        "Catalog changed during verification. Close Lightroom and check again."
    );
    check()?;
    let mut result = json!({"previous":project["catalog"],"catalog":path,"plan":plan,
        "root":dir,"bytes":bytes,"written":opt.write});
    if opt.write {
        atomic(&info, &data, true)?;
        result["project"] = next;
    }
    Ok(result)
}
