//! Intermediate for external processing. Never feed the 8-bit display
//! buffer into the TIFF encoder, even when a version has finishing edits.
use super::*;

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// New .tif or .tiff file outside the project.
    output: PathBuf,
    /// Preserve highlights above white in 32-bit linear sRGB instead of 16-bit sRGB.
    #[arg(long)]
    float: bool,
    /// Exclude finishing edits such as curves, masks and repairs.
    #[arg(long)]
    before_finishing: bool,
    /// Open the new TIFF in this trusted editor.
    #[arg(long)]
    editor: Option<PathBuf>,
}

fn has_finishing(recipe: &Recipe) -> bool {
    if !recipe.masks.is_empty() || !recipe.spots.is_empty() {
        return true;
    }
    let mut global = recipe.global.clone();
    let mut defaults = edit::defaults();
    edit::omit_inactive(&mut global);
    edit::omit_inactive(&mut defaults);
    global.as_object().unwrap().iter().any(|(k, v)| {
        k != "exposure"
            && v != &defaults[k]
            && !(v.is_number() && v.as_f64() == defaults[k].as_f64())
    })
}

pub(super) fn run(opts: Options, row: Value) -> Result<Value> {
    let dir = root(&opts.folder)?;
    retouched::handoff(&dir, &opts.output, opts.editor.as_deref(), || {
        write(&dir, &opts, row)
    })
}

fn write(dir: &Path, opts: &Options, row: Value) -> Result<Value> {
    let output = destination(&opts.output)?;
    ensure!(
        output
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tif") || ext.eq_ignore_ascii_case("tiff"))
            && !output.starts_with(dir),
        "Choose a new .tif or .tiff file outside the project"
    );
    ensure!(row["legacy"] != true, "Choose an editable version");
    let recipe = settings(&row["settings"])?;
    let linear = recipe
        .linear
        .as_ref()
        .context("Enable Linear colour in Develop first")?;
    let excluded = has_finishing(&recipe);
    ensure!(!excluded || opts.before_finishing,
        "This version has finishing edits. Use --before-finishing to export only Linear colour, exposure and framing, or export a finished JPEG.");
    let path = path_for_verification(dir, &row)?;
    let before = stamp(&path)?;
    ensure!(
        row["stamp"] == json!(before),
        "Original changed. Reopen the project."
    );
    transfer::progress("Checking original", 0, 3, 0);
    let source = digest(&path)?;
    ensure!(
        row["source"].is_null() || row["source"] == source,
        "Original changed. Reopen the project."
    );
    transfer::progress("Developing full resolution", 1, 3, 0);
    let ev = number(&recipe.global["exposure"]) as f32;
    let pixels = linear.full_precision(&path, ev)?;
    let image = crop::finish(pixels, recipe.crop, recipe.rotation, recipe.distortion);
    let (width, height) = image.dimensions();
    if opts.float {
        ensure!(
            image.as_raw().iter().all(|v| (0.0..=65535.).contains(v)),
            "Highlights exceed the supported range. Lower exposure or increase roll-off."
        );
    }
    transfer::progress("Writing working TIFF", 2, 3, 0);
    let mut temp =
        tempfile::NamedTempFile::new_in(output.parent().context("Invalid destination")?)?;
    let bits = if opts.float { 32 } else { 16 };
    // Keep source paths, metadata and edit history out of the shared file.
    let description = json!({"format":"kehpt.working-tiff/1","bits":bits});
    // The encoder always emits the Predictor tag. Deflate lets libtiff
    // recognise that tag on both integer and floating-point images.
    let compression = tiff::encoder::Compression::Deflate(tiff::encoder::DeflateLevel::Fast);
    crate::studio::save_tiff(
        temp.as_file_mut(),
        image,
        opts.float,
        compression,
        &description,
    )?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    let bytes = temp.as_file().metadata()?.len();
    ensure!(
        digest(&path)? == source && stamp(&path)? == before,
        "Original changed during export. Reopen the project."
    );
    publish_new(temp.into_temp_path(), &output)?;
    transfer::progress("Finished", 3, 3, bytes);
    Ok(
        json!({"output":opts.output,"bytes":bytes,"bits":bits,"width":width,"height":height,"finishing_excluded":excluded}),
    )
}
