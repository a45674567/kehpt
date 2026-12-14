//! Project and global preference models. Version 1 is shared with the original CLI.
use crate::{models::Embedder, photo, storage::*};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const LOCAL: &str = ".kehpt_taste.json";
const NAMES: [&str; 24] = [
    "sharpness",
    "exposure",
    "expression",
    "blink_flag",
    "has_faces",
    "face_count_norm",
    "mean_luminance_norm",
    "highlight_clip_norm",
    "shadow_clip_norm",
    "min_ear_norm",
    "log_iso_norm",
    "focal_norm",
    "aperture_norm",
    "center_sharpness_ratio",
    "contrast",
    "dynamic_range",
    "saturation_mean",
    "saturation_std",
    "warmth",
    "center_brightness",
    "edge_brightness",
    "dark_fraction",
    "bright_fraction",
    "aspect_landscape",
];
#[derive(clap::Subcommand)]
pub enum Taste {
    Train {
        #[arg(required = true)]
        directories: Vec<PathBuf>,
        #[arg(long, conflicts_with = "out")]
        project: bool,
        #[arg(long)]
        fresh: bool,
        #[arg(long)]
        onnx: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        weight: Option<f64>,
    },
    Status {
        directory: Option<PathBuf>,
        #[arg(long)]
        model: Option<PathBuf>,
    },
    Apply {
        directory: PathBuf,
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long)]
        weight: Option<f64>,
    },
    Predict {
        directory: PathBuf,
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long)]
        weight: Option<f64>,
        #[arg(long, default_value_t = 5)]
        top: usize,
    },
    Reset {
        directory: Option<PathBuf>,
        #[arg(long)]
        global: bool,
    },
}
fn mean(a: &[f64]) -> f64 {
    a.iter().sum::<f64>() / a.len().max(1) as f64
}
fn variance(a: &[f64]) -> f64 {
    let m = mean(a);
    a.iter().map(|v| (v - m).powi(2)).sum::<f64>() / a.len().max(1) as f64
}
fn lap(a: &[f64], w: usize) -> f64 {
    let mut v = vec![];
    for y in 1..(a.len() / w).saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            v.push(a[i - w] + a[i + w] + a[i + 1] + a[i - 1] - 4. * a[i]);
        }
    }
    variance(&v)
}
fn feature_names(extra: usize) -> Vec<String> {
    NAMES
        .iter()
        .map(|k| k.to_string())
        .chain((0..extra).map(|i| format!("onnx_{i}")))
        .collect()
}
fn encoder(path: Option<PathBuf>, m: Option<&Value>) -> Result<Option<Embedder>> {
    if m.is_some_and(|v| int(&v["onnx_dim"]) == 0) {
        return Ok(None);
    }
    let default = home()?.join("models/visual_embedder.onnx");
    let Some(p) = path
        .or_else(|| std::env::var_os("KEHPT_EMBEDDER_ONNX").map(PathBuf::from))
        .or_else(|| default.is_file().then_some(default))
    else {
        ensure!(
            m.is_none(),
            "Set KEHPT_EMBEDDER_ONNX to the encoder used for training"
        );
        return Ok(None);
    };
    let e = Embedder::load(&p)?;
    if let Some(hash) = m.and_then(|v| v["encoder_sha256"].as_str()) {
        ensure!(e.digest == hash, "Visual encoder differs from training");
    }
    Ok(Some(e))
}
fn features(dir: &Path, row: &Value, encoder: &mut Option<Embedder>) -> Result<Vec<f64>> {
    let p = within(dir, Path::new(text(&row["preview_path"])))?;
    ensure!(
        p.starts_with(dir.join(".kehpt_previews")) && photo::ext(&p) == "jpg",
        "Invalid preview path"
    );
    let im = photo::resize(photo::decode(&p)?, 128);
    let (w, h) = im.dimensions();
    let mut grey = Vec::new();
    let mut center = Vec::new();
    let mut edges = Vec::new();
    let mut sat = Vec::new();
    let mut warmth = 0.;
    for (x, y, p) in im.enumerate_pixels() {
        let l = (0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64).round();
        grey.push(l);
        if (w / 4..(3 * w / 4).max(1)).contains(&x) && (h / 4..(3 * h / 4).max(1)).contains(&y) {
            center.push(l)
        } else {
            edges.push(l)
        }
        let max = *p.0.iter().max().unwrap() as f64;
        let min = *p.0.iter().min().unwrap() as f64;
        sat.push((max - min) / max.max(1.));
        warmth += p[0] as f64 - p[2] as f64;
    }
    let n = grey.len() as f64;
    let full = lap(&grey, w as usize);
    let mid = lap(&center, ((3 * w / 4).max(1) - w / 4) as usize);
    grey.sort_unstable_by(f64::total_cmp);
    let f = |k: &str| number(&row[k]);
    let iso = f("iso");
    let mut values = vec![
        f("sharpness"),
        f("exposure"),
        f("expression"),
        f("blink_flag"),
        f("face_count").min(1.),
        f("face_count") / 5.,
        f("mean_luminance") / 255.,
        20. * f("highlight_clip"),
        20. * f("shadow_clip"),
        row["min_ear"].as_f64().unwrap_or(0.25) * 2.,
        if iso > 0. {
            (iso / 50.).log2() / 10.
        } else {
            0.3
        },
        row["focal_mm"].as_f64().unwrap_or(50.) / 200.,
        row["aperture"].as_f64().unwrap_or(4.) / 16.,
        if full + mid < 1e-6 {
            0.5
        } else {
            mid / (full + mid)
        },
        variance(&grey).sqrt() / 128.,
        (grey[grey.len() * 95 / 100] - grey[grey.len() / 20]) / 255.,
        mean(&sat),
        variance(&sat).sqrt() * 255. / 128.,
        warmth / n / 255. + 0.5,
        mean(&center) / 255.,
        mean(&edges) / 255.,
        grey.iter().filter(|v| **v < 40.).count() as f64 / n,
        grey.iter().filter(|v| **v > 215.).count() as f64 / n,
        (w >= h) as u8 as f64,
    ];
    for v in &mut values {
        *v = v.clamp(0., 1.)
    }
    if let Some(e) = encoder {
        values.extend(e.vector(&p)?);
    }
    Ok(values)
}
fn model_path(dir: Option<&Path>) -> Result<PathBuf> {
    if let Some(d) = dir {
        let p = root(d)?.join(LOCAL);
        if p.exists() {
            return Ok(p);
        }
    }
    Ok(std::env::var_os("KEHPT_TASTE_MODEL")
        .map(PathBuf::from)
        .unwrap_or(home()?.join("taste_model.json")))
}
fn load(path: &Path) -> Result<Value> {
    let m = read_json(path, 128 * 1024 * 1024)?;
    let extra = m["onnx_dim"].as_u64().unwrap_or_default() as usize;
    ensure!(extra <= 16384, "Feature dimension too large");
    ensure!(
        m["version"] == 1
            && m["feature_names"] == json!(feature_names(extra))
            && m["intercept"].is_number(),
        "Expected a version 1 core taste model. Custom ONNX features require a compatible model."
    );
    for key in ["coef", "scaler_scale", "scaler_mean"] {
        let values: Vec<f64> = serde_json::from_value(m[key].clone())?;
        ensure!(
            values.len() == 24 + extra && (key != "scaler_scale" || values.iter().all(|n| *n > 0.)),
            "Invalid model {key}"
        );
    }
    Ok(m)
}
fn sigmoid(z: f64) -> f64 {
    1. / (1. + (-z.clamp(-30., 30.)).exp())
}
fn predict(m: &Value, x: &[f64]) -> Result<f64> {
    ensure!(
        x.len() == m["coef"].as_array().context("Missing coefficients")?.len(),
        "Encoder output dimension differs from training"
    );
    Ok(sigmoid(x.iter().enumerate().fold(
        number(&m["intercept"]),
        |z, (i, v)| {
            z + (v - number(&m["scaler_mean"][i])) * number(&m["coef"][i])
                / number(&m["scaler_scale"][i])
        },
    )))
}
fn weight(w: Option<f64>, m: &Value) -> Result<f64> {
    let n = w.or(m["taste_weight"].as_f64()).unwrap_or(0.3);
    ensure!((0.0..=1.).contains(&n), "Taste weight must be in 0–1");
    Ok(n)
}
pub fn apply(db: &Connection, dir: &Path, w: Option<f64>) -> Result<()> {
    let model = load(&model_path(Some(dir))?)?;
    let w = weight(w, &model)?;
    let mut e = encoder(None, Some(&model))?;
    for r in rows(
        db,
        "SELECT i.*,s.* FROM images i JOIN scores s ON s.image_id=i.id",
        [],
    )? {
        let prob = predict(&model, &features(dir, &r, &mut e)?)?;
        db.execute(
            "UPDATE scores SET taste_score=?,composite=? WHERE image_id=?",
            params![
                prob,
                (1. - w) * number(&r["composite"]) + w * prob,
                int(&r["id"])
            ],
        )?;
    }
    Ok(())
}
fn fit(samples: Vec<Value>, w: Option<f64>) -> Result<Value> {
    let human = samples
        .iter()
        .filter(|s| number(&s["weight"]) >= 0.9)
        .count();
    let pos = samples.iter().filter(|s| s["label"] == 1).count();
    let n = samples.len();
    ensure!(
        human >= 6 && pos > 0 && pos < n,
        "Review at least six frames and include both keepers and rejects"
    );
    let dims = samples[0]["features"]
        .as_array()
        .context("Invalid features")?
        .len();
    ensure!(
        (24..=16408).contains(&dims),
        "Unexpected number of features"
    );
    let mut x = vec![];
    for s in &samples {
        let v: Vec<f64> = serde_json::from_value(s["features"].clone())?;
        ensure!(
            v.len() == dims
                && v.iter().all(|n| n.is_finite())
                && (0.0..=2.).contains(&number(&s["weight"])),
            "Bad sample"
        );
        x.push(v);
    }
    let mut avg = vec![0.; dims];
    let mut scale = vec![0.; dims];
    for i in 0..dims {
        let col = x.iter().map(|r| r[i]).collect::<Vec<_>>();
        avg[i] = mean(&col);
        scale[i] = variance(&col).sqrt();
        if scale[i] < 1e-6 {
            scale[i] = 1.
        }
        for row in &mut x {
            row[i] = (row[i] - avg[i]) / scale[i];
        }
    }
    let mut coef = vec![0.; dims];
    let mut bias = 0.;
    let dot = |row: &[f64], c: &[f64]| row.iter().zip(c).map(|(x, y)| x * y).sum::<f64>();
    for _ in 0..200 {
        let mut grad = vec![0.; dims];
        let mut b = 0.;
        for (row, s) in x.iter().zip(&samples) {
            let d = (sigmoid(bias + dot(row, &coef)) - number(&s["label"])) * number(&s["weight"]);
            b += d;
            for (j, g) in grad.iter_mut().enumerate() {
                *g += row[j] * d;
            }
        }
        bias -= 0.1 * b / n as f64;
        for j in 0..dims {
            coef[j] -= 0.1 * (grad[j] + coef[j]) / n as f64;
        }
    }
    let correct = x
        .iter()
        .zip(&samples)
        .filter(|(r, s)| (bias + dot(r, &coef) >= 0.) == (s["label"] == 1))
        .count();
    let shoots = samples
        .iter()
        .filter_map(|s| text(&s["key"]).split_once("::").map(|p| p.0))
        .collect::<std::collections::HashSet<_>>()
        .len();
    Ok(
        json!({"version":1,"backend":"rust-logistic","feature_names":feature_names(dims-24),"trained_at":chrono::Utc::now().timestamp(),"onnx_dim":dims-24,
 "taste_weight":weight(w,&Value::Null)?,"scaler_mean":avg,"scaler_scale":scale,"coef":coef,"intercept":bias,"samples":samples,
 "stats":{"human_samples":human,"baseline_samples":n-human,"positives":pos,"negatives":n-pos,"samples":n,"shoots":shoots,"train_accuracy":correct as f64/n as f64,"cv_accuracy":null}}),
    )
}
pub fn run(cmd: Taste) -> Result<Value> {
    let (path, m, save) = match cmd {
        Taste::Train {
            directories,
            project,
            fresh,
            onnx,
            out,
            weight: w,
        } => {
            ensure!(!project || directories.len() == 1, "Select one project");
            let path = if project {
                root(&directories[0])?.join(LOCAL)
            } else {
                out.unwrap_or(model_path(None)?)
            };
            let mut samples = BTreeMap::new();
            let mut e = encoder(onnx, None)?;
            if path.try_exists()? {
                let old = load(&path)?;
                if !fresh {
                    ensure!(
                        old["encoder_sha256"].as_str().is_none_or(|hash| e
                            .as_ref()
                            .is_some_and(|model| model.digest == hash)),
                        "Use the original visual encoder or --fresh"
                    );
                    for s in old["samples"].as_array().context("Missing samples")? {
                        samples.insert(text(&s["key"]).to_owned(), s.clone());
                    }
                }
            }
            for d in directories {
                let dir = root(&d)?;
                let db = db(&dir, false, false)?;
                let rows = selections(&db)?;
                let mut human: Vec<_> = rows.iter().filter(|r| r["human_override"] == 1).collect();
                for label in [0, 1] {
                    if !human.is_empty() && !human.iter().any(|r| r["selected"] == label) {
                        let mut extra: Vec<_> =
                            rows.iter().filter(|r| r["selected"] == label).collect();
                        if label == 0 {
                            extra.reverse()
                        }
                        human.extend(extra.into_iter().take(human.len().clamp(4, 10)));
                    }
                }
                for row in human {
                    let key = format!("{}::{}", utf(&dir)?, text(&row["path"]));
                    let importance = if row["human_override"] != 1 {
                        0.4
                    } else if int(&row["star"]) >= 4 {
                        1.2
                    } else {
                        1.
                    };
                    samples.insert(key.clone(),json!({"key":key,"features":features(&dir,row,&mut e)?,"label":row["selected"],"weight":importance}));
                }
            }
            let mut model = fit(samples.into_values().collect(), w)?;
            if let Some(e) = e {
                model["encoder_sha256"] = json!(e.digest);
            }
            (path, model, true)
        }
        Taste::Status { directory, model } => {
            let path = model.unwrap_or(model_path(directory.as_deref())?);
            let m = load(&path)?;
            (path, m, false)
        }
        Taste::Apply {
            directory,
            model,
            weight: w,
        } => {
            let mut m = load(&model.unwrap_or(model_path(None)?))?;
            m["taste_weight"] = json!(weight(w, &m)?);
            (root(&directory)?.join(LOCAL), m, true)
        }
        Taste::Predict {
            directory,
            model,
            weight: w,
            top,
        } => {
            let dir = root(&directory)?;
            let db = db(&dir, false, false)?;
            let m = load(&model.unwrap_or(model_path(Some(&dir))?))?;
            let w = weight(w, &m)?;
            let mut e = encoder(None, Some(&m))?;
            let mut out = vec![];
            for r in selections(&db)? {
                let p = predict(&m, &features(&dir, &r, &mut e)?)?;
                out.push(json!({"id":r["id"],"filename":r["filename"],"taste_score":p,"blended":number(&r["composite"])*(1.-w)+w*p}))
            }
            out.sort_by(|a, b| number(&b["blended"]).total_cmp(&number(&a["blended"])));
            return Ok(json!({"top":&out[..top.min(out.len())],"predictions":out}));
        }
        Taste::Reset { directory, global } => {
            ensure!(
                global != directory.is_some(),
                "Select a project or --global"
            );
            let p = if let Some(dir) = directory {
                root(&dir)?.join(LOCAL)
            } else {
                model_path(None)?
            };
            load(&p)?;
            fs::remove_file(&p)?;
            return Ok(json!({"removed":p}));
        }
    };
    if save {
        if path.try_exists()? {
            load(&path)?;
        }
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        write_json(&path, &m, true)?;
    }
    let mut drivers: Vec<_> = m["feature_names"]
        .as_array()
        .context("Missing names")?
        .iter()
        .enumerate()
        .map(|(i, k)| json!({"feature":k,"weight":m["coef"][i]}))
        .collect();
    drivers.sort_by(|a, b| {
        number(&b["weight"])
            .abs()
            .total_cmp(&number(&a["weight"]).abs())
    });
    Ok(json!({"path":path,"stats":m["stats"],"drivers":&drivers[..5]}))
}
