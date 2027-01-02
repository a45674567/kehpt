//! A retouch has its own pixels, so it must never share a sidecar with the
//! capture. Publish both files together, only after the copy can be opened.
mod source;
use super::*;
pub(super) use source::compare;

pub(super) fn handoff(
    dir: &Path,
    output: &Path,
    program: Option<&Path>,
    render: impl FnOnce() -> Result<Value>,
) -> Result<Value> {
    references::check_output(dir, output)?;
    let Some(program) = program else {
        return render();
    };
    let target = destination(output)?;
    ensure!(
        matches!(
            photo::ext(&target).as_str(),
            "tiff" | "tif" | "jpg" | "jpeg"
        ),
        "Choose a JPEG or TIFF copy"
    );
    let folder = target.parent().context("Invalid copy folder")?;
    let editor = crate::handoff::Editor::new(dir, program, Some(folder))?;
    let mut report = render()?;
    if let Err(error) = editor.open_copy(&target) {
        report["editor_warning"] = json!(format!("Copy saved. {error}"));
    }
    Ok(report)
}

fn parent(dir: &Path, row: &Value, path: &Path, digest: &str) -> Result<Value> {
    ensure!(
        row["stamp"] == json!(stamp(path)?) && (row["source"].is_null() || row["source"] == digest),
        "The original changed. Reopen the project."
    );
    let sc = within(dir, &sidecar(path)?)?;
    let version = if sc.try_exists()? {
        let mut doc = document(&sc)?;
        ensure!(
            doc["source"] == digest,
            "The sidecar belongs to another original"
        );
        doc["versions"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["id"] == row["id"])
            .context("The selected version is missing")?
            .take()
    } else {
        save::starting(
            dir,
            path,
            digest,
            row["source"].is_null(),
            row["from_classic"] == true,
        )?
    };
    ensure!(
        version["legacy"] != true
            && version["id"] == row["id"]
            && row["revision"] == hash(&serde_json::to_vec(&version)?),
        "The selected version changed. Reopen the project."
    );
    Ok(version)
}

fn check_image(file: &Path, tiff: bool) -> Result<()> {
    let mut header = [0; 12];
    fs::File::open(file)?.read_exact(&mut header)?;
    let expected = if tiff {
        image::ImageFormat::Tiff
    } else {
        image::ImageFormat::Jpeg
    };
    ensure!(
        image::guess_format(&header)? == expected,
        "The extension does not match the returned photo"
    );
    if tiff {
        linear::read(file)?;
    } else {
        photo::decode(file)?;
    }
    Ok(())
}

pub(super) fn run(dir: &Path, file: &Path, row: Value) -> Result<Value> {
    references::require_copy(dir)?;
    ensure!(
        file.is_file() && !file.is_symlink(),
        "Choose a regular JPEG or TIFF file"
    );
    let file = absolute(file)?;
    ensure!(
        !file.starts_with(dir),
        "Choose a retouched file outside the project"
    );
    let ext = match photo::ext(&file).as_str() {
        "tiff" | "tif" => "tif",
        "jpg" | "jpeg" => "jpg",
        _ => anyhow::bail!("Save a flattened JPEG or TIFF from your editor"),
    };
    let path = original(dir, &row)?;
    let before = stamp(&file)?;
    transfer::progress("Checking the source version", 0, 3, 0);
    let source = digest(&path)?;
    let version = parent(dir, &row, &path, &source)?;
    let incoming = digest(&file)?;
    ensure!(
        source != incoming,
        "The selected file is identical to the original"
    );
    let origin =
        json!({"path":relative(path.strip_prefix(dir)?)?, "id":version["id"], "source":source});
    let identity = hash(&serde_json::to_vec(&(&origin, &incoming))?);
    let stem: String = path
        .file_stem()
        .context("Invalid original filename")?
        .to_string_lossy()
        .chars()
        .take(48)
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let folder = within(dir, &dir.join("Retouched"))?;
    let destination = within(dir, &folder.join(&identity[..20]))?;
    let name = format!("{stem}-Edit.{ext}");
    let target = within(dir, &destination.join(&name))?;
    let existing = destination.try_exists()?;
    if !existing && folder.try_exists()? {
        if let Some(saved) = source::previous(dir, &folder, &origin, &incoming, before.0)? {
            parent(dir, &row, &path, &source)?;
            transfer::progress("Retouch verified", 3, 3, before.0);
            return Ok(json!({"added":false,"local":saved,"original":reference(&row)}));
        }
    }
    if !existing {
        transfer::progress("Copying retouch", 1, 3, 0);
        let stage = tempfile::Builder::new()
            .prefix(".retouch-")
            .tempdir_in(dir)?;
        let copy = stage.path().join(&name);
        copy_verified(&file, &copy, &incoming)?;
        transfer::progress("Checking pixels and metadata", 2, 3, before.0);
        check_image(&copy, ext == "tif")
            .context("Cannot read the retouch. Save a flattened RGB JPEG or TIFF.")?;
        let mut local = initial();
        local["name"] = json!("Retouched");
        local["retouched_from"] = origin.clone();
        // Store evidence separately so old copy identities remain stable.
        local["retouched_stamp"] = row["stamp"].clone();
        local["retouched_revision"] = row["revision"].clone();
        local["retouched_had_sidecar"] = json!(sidecar(&path)?.try_exists()?);
        local["retouched_duplicate"] = json!(source::has_duplicate(dir, &path, &source)?);
        // Keep the retouch out of picks until explicitly approved. Never
        // reapply the source's adjustments or inherit its Lightroom IDs.
        for key in [
            "star",
            "label",
            "title",
            "caption",
            "time",
            "keywords",
            "collections",
        ] {
            if let Some(v) = version.get(key) {
                local[key] = v.clone();
            }
        }
        if ext == "tif" {
            local["settings"]["linear"] = json!({});
        }
        let sc = sidecar(&copy)?;
        write_json(
            &sc,
            &json!({"format":"kehpt.photo/1","source":incoming,"versions":[local]}),
            false,
        )?;
        document(&sc)?;
        ensure!(
            stamp(&file)? == before && digest(&file)? == incoming && digest(&path)? == source,
            "A photo changed during copying. Try again."
        );
        let _guard = lock(dir)?;
        parent(dir, &row, &path, &source)?;
        within(dir, &destination)?;
        fs::create_dir_all(&folder)?;
        deliver::publish(stage, &destination)?;
    }
    // A repeated selection must never reset decisions or edits on a copy.
    let doc = document(&within(dir, &sidecar(&target)?)?)?;
    let master = doc["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == "master" && v["retouched_from"] == origin)
        .context("An unrelated retouch already occupies the destination")?;
    ensure!(
        doc["source"] == incoming && digest(&target)? == incoming,
        "The saved retouch changed. No files were replaced."
    );
    let local = save::view(master, &target, dir, &doc["source"])?;
    transfer::progress("Retouch verified", 3, 3, before.0);
    Ok(json!({"added":!existing,"local":local,"original":reference(&row)}))
}

fn reference(row: &Value) -> Value {
    json!({"path":row["path"],"id":row["id"],"revision":row["revision"],"stamp":row["stamp"]})
}
