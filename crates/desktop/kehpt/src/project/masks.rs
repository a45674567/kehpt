//! Generating a mask is optional. Reopening, editing and delivering a saved
//! mask require only its verified opacity grid in the portable folder.
use super::*;
use crate::matte::{self, Matte};

#[derive(clap::Args)]
pub(super) struct Options {
    folder: PathBuf,
    /// Refine an existing subject or brush selection with ViTMatte.
    #[arg(long, conflicts_with = "fine_edges")]
    refine: Option<usize>,
    /// Run ViTMatte on the automatic BiRefNet selection.
    #[arg(long)]
    fine_edges: bool,
}
const LIMIT: u64 = 400 * 1024;

fn asset(dir: &Path, id: &str) -> Result<PathBuf> {
    // IDs come from the portable mask validator or directly from hash().
    within(dir, &dir.join(".kehpt/masks").join(format!("{id}.json")))
}
fn read(dir: &Path, id: &str) -> Result<Matte> {
    let path = asset(dir, id)?;
    ensure!(
        path.is_file(),
        "Missing mask. Restore the project's .kehpt/masks folder."
    );
    let mut bytes = vec![];
    fs::File::open(&path)
        .context("Missing saved mask. Restore the project's .kehpt/masks folder.")?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT && hash(&bytes) == id,
        "Saved mask changed. Restore the project's .kehpt/masks folder."
    );
    let m: Matte = serde_json::from_slice(&bytes)?;
    m.decode()?;
    Ok(m)
}
pub(super) fn load(dir: &Path, layers: &mut [gradient::Gradient]) -> Result<()> {
    for g in layers {
        g.load_asset(|id| read(dir, id))?;
    }
    Ok(())
}

/// Pick a real pixel close to the local mean, favouring the centre in a
/// tie. A 3x3 patch reduces sensitivity to isolated hot pixels without
/// synthesising a new colour when the picker straddles a sharp edge.
fn swatch(image: &image::RgbImage, x: f64, y: f64) -> [u8; 3] {
    let index = |fraction: f64, size: u32| ((fraction * f64::from(size)) as u32).min(size - 1);
    let (x, y) = (index(x, image.width()), index(y, image.height()));
    let mut pixels = vec![image[(x, y)].0];
    for j in y.saturating_sub(1)..=(y + 1).min(image.height() - 1) {
        for i in x.saturating_sub(1)..=(x + 1).min(image.width() - 1) {
            if (i, j) != (x, y) {
                pixels.push(image[(i, j)].0);
            }
        }
    }
    let n = pixels.len() as i32;
    let totals: [i32; 3] = std::array::from_fn(|c| pixels.iter().map(|p| i32::from(p[c])).sum());
    pixels
        .into_iter()
        .min_by_key(|p| {
            (0..3)
                .map(|c| (n * i32::from(p[c]) - totals[c]).pow(2))
                .sum::<i32>()
        })
        .unwrap()
}

pub(super) fn sample(dir: &Path, row: &Value, x: f64, y: f64) -> Result<Value> {
    ensure!(
        [x, y].iter().all(|n| (0.0..=1.0).contains(n)),
        "Choose a colour on the photo"
    );
    let path = original(dir, row)?;
    let before = stamp(&path)?;
    ensure!(
        row["legacy"] != true && row["stamp"] == json!(before),
        "Reopen this photo before sampling a colour."
    );
    transfer::progress("Sampling colour", 0, 1, 0);
    let image = settings(&row["settings"])?.repaired(&path, None, None)?;
    ensure!(image.width() > 0 && image.height() > 0, "Empty photograph");
    let rgb = swatch(&image, x, y);
    ensure!(
        (row["source"].is_null() || row["source"] == digest(&path)?) && before == stamp(&path)?,
        "Original changed. Reopen the project."
    );
    Ok(json!({"rgb":rgb}))
}

pub(super) fn run(opt: Options, row: Value) -> Result<Value> {
    let dir = root(&opt.folder)?;
    let path = original(&dir, &row)?;
    let before = stamp(&path)?;
    ensure!(
        row["legacy"] != true && row["stamp"] == json!(before),
        "Reopen this photo before creating a mask."
    );
    let mut recipe = settings(&row["settings"])?;
    ensure!(
        opt.refine.is_some() || recipe.masks.len() < 8,
        "Use at most eight masks per version"
    );
    load(&dir, &mut recipe.masks)?;
    let selected = opt
        .refine
        .map(|i| recipe.masks.get(i).context("Choose a mask to refine"))
        .transpose()?;
    let stop = transfer::stop_token();
    let checkpoint = |name: &str, step| -> Result<()> {
        if stop() {
            return Err(transfer::stopped("Mask stopped. Your edits are unchanged."));
        }
        transfer::progress(name, step, 3, 0);
        Ok(())
    };
    checkpoint("Checking local models", 0)?;
    matte::preflight(selected.is_some())?;
    if opt.fine_edges {
        matte::preflight(true)?;
    }
    let source = digest(&path)?;
    ensure!(
        row["source"].is_null() || row["source"] == source,
        "The original has changed."
    );
    checkpoint("Reading photograph", 1)?;
    let original = if let Some(linear) = &recipe.linear {
        linear
            .render(
                &linear.load(&path, None)?,
                number(&recipe.global["exposure"]) as f32,
            )
            .0
    } else {
        photo::decode(&path)?
    };
    let mut rgb = photo::resize(original, 1600);
    retouch::apply(&mut rgb, &recipe.spots);
    checkpoint(
        if selected.is_some() {
            "Refining edges"
        } else {
            "Selecting subject"
        },
        2,
    )?;
    let matte = matte::generate(&rgb, selected, opt.fine_edges)?;
    let data = serde_json::to_vec(&matte)?;
    ensure!(
        data.len() as u64 <= LIMIT,
        "Generated mask exceeds storage limit"
    );
    ensure!(
        stamp(&path)? == before && digest(&path)? == source,
        "Photo changed during selection"
    );
    checkpoint("Saving mask", 3)?;
    let _guard = lock(&dir)?;
    let id = hash(&data);
    let target = asset(&dir, &id)?;
    fs::create_dir_all(target.parent().unwrap())?;
    if !target.try_exists()? {
        atomic(&target, &data, false)?;
    }
    read(&dir, &id)?;

    // Refined coverage already incorporates the original brush strokes.
    // Retain inversion and local corrections but do not paint strokes twice.
    let mut layer = json!({"shape":"matte","asset":id,"invert":false,"feather":55,"exposure":0.,"saturation":0});
    if let Some(i) = opt.refine {
        for key in [
            "name",
            "invert",
            "luminance",
            "colour",
            "point_colour",
            "feather",
            "exposure",
            "saturation",
            "warmth",
            "tint",
            "opacity",
        ] {
            if let Some(v) = row["settings"]["gradients"][i].get(key) {
                layer[key] = v.clone();
            }
        }
    }
    Ok(json!({"layer":layer,"source":source}))
}
