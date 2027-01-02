mod exact;
mod overview;
mod pairs;
mod targets;
use crate::{brackets, photo::*, storage::*, variation::Signature};
use anyhow::{ensure, Context, Result};
pub use overview::overview;
use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
pub(crate) use targets::{Outcome, Trial};

pub const GENRES: [&str; 7] = [
    "general",
    "wedding",
    "portrait",
    "event",
    "sport",
    "landscape",
    "documentary",
];
#[derive(clap::Args, Clone, Default)]
pub struct Options {
    #[arg(short,long,default_value="general",value_parser=GENRES)]
    pub genre: String,
    #[arg(short, long, conflicts_with = "count")]
    pub target: Option<f64>,
    #[arg(short = 'n', long)]
    pub count: Option<usize>,
    #[arg(long,default_value_t=12,value_parser=clap::value_parser!(u32).range(..=64))]
    pub phash_threshold: u32,
    /// Separate large changes in colour, brightness, framing and aspect ratio within bursts
    #[arg(long)]
    pub protect_variations: bool,
    /// Keep complete shutter brackets together, even above the target. Manual flags win.
    #[arg(long)]
    pub protect_brackets: bool,
    /// Review matching same-folder RAW and JPEG files as one capture. Copy both originals.
    #[arg(long)]
    pub pair_raw_jpeg: bool,
    #[arg(long, default_value_t = 3.)]
    pub timestamp_window: f64,
    #[arg(long, default_value_t = 0.05)]
    pub maybe_margin: f64,
    #[arg(long)]
    pub time_offset: Vec<String>,
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub no_export: bool,
    #[arg(long)]
    pub no_recursive: bool,
    #[arg(long)]
    pub overwrite_sidecars: bool,
    #[arg(long)]
    pub taste: bool,
    #[arg(long)]
    pub no_taste: bool,
    #[arg(long)]
    pub taste_weight: Option<f64>,
    #[arg(long)]
    pub force: bool,
    /// Number of simultaneous image decodes. Lower for large RAW files.
    #[arg(short='w',long,default_value_t=2,value_parser=clap::value_parser!(u8).range(1..=64))]
    pub workers: u8,
    #[arg(long,default_value_t=4,value_parser=clap::value_parser!(u8).range(1..=64))]
    pub score_workers: u8,
    #[arg(long,value_delimiter=',',value_parser=["ingest","cluster","score","select"])]
    pub stages: Vec<String>,
    #[arg(long)]
    pub moment_model: Option<PathBuf>,
    #[arg(long, default_value_t = 0.96)]
    pub similarity: f64,
}
pub fn weights(g: &str) -> [f64; 4] {
    match g {
        "wedding" => [0.35, 0.25, 0.3, 0.1],
        "portrait" => [0.4, 0.25, 0.35, 0.],
        "event" => [0.3, 0.3, 0.25, 0.15],
        "sport" => [0.5, 0.25, 0.15, 0.1],
        "landscape" => [0.5, 0.4, 0., 0.],
        "documentary" => [0.25, 0.25, 0.3, 0.2],
        _ => [0.35, 0.3, 0.25, 0.1],
    }
}
pub const KEYS: [&str; 4] = ["sharpness", "exposure", "blink_penalty", "expression"];
fn score_size(im: image::RgbImage) -> image::RgbImage {
    let (w, h) = im.dimensions();
    let edge = w.max(h);
    if edge <= 512 {
        return im;
    }
    image::imageops::resize(
        &im,
        (w * 512 / edge).max(1),
        (h * 512 / edge).max(1),
        image::imageops::FilterType::Lanczos3,
    )
}
fn rounded(n: f64) -> f64 {
    (n * 10_000.).round_ties_even() / 10_000.
}
fn score(im: image::RgbImage, landmarks: Option<[f64; 4]>) -> [f64; 10] {
    let im = score_size(im);
    let [faces, blink, expression, ear] = landmarks.unwrap_or_else(|| {
        let (faces, blink, expression) = crate::faces::detect(&im);
        [faces.len() as f64, blink as u8 as f64, expression, -1.]
    });
    let (w, h) = im.dimensions();
    let gray: Vec<_> = im
        .pixels()
        .map(|p| ((299 * p[0] as u32 + 587 * p[1] as u32 + 114 * p[2] as u32 + 500) / 1000) as i32)
        .collect();
    let sample = |x: i32, y: i32| {
        gray[(y.clamp(0, h as i32 - 1) * w as i32 + x.clamp(0, w as i32 - 1)) as usize]
    };
    let n = (w * h) as f64;
    let (mut lap2, mut noise, mut noise2, mut total, mut dark, mut bright) =
        (0., 0., 0., 0., 0., 0.);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let p = sample(x, y);
            total += p as f64;
            if p < 5 {
                dark += 1.
            }
            if p >= 250 {
                bright += 1.
            }
            let mut a = std::array::from_fn::<_, 9, _>(|k| {
                sample(x + k as i32 % 3 - 1, y + k as i32 / 3 - 1)
            });
            let lap = a[1] + a[3] + a[5] + a[7] - 4 * p;
            lap2 += (lap * lap) as f64;
            a.sort_unstable();
            let d = p - a[4];
            noise += d as f64;
            noise2 += (d * d) as f64;
        }
    }
    let lum = total / n;
    let variance = lap2 / n;
    let sharp = ((variance - 2. * (noise2 / n - (noise / n).powi(2))).max(0.) / 800.)
        .sqrt()
        .min(1.);
    let value = if lum < 90. {
        lum / 150.
    } else if lum > 210. {
        1. - (lum - 210.) / 75.
    } else {
        1. - (lum - 150.).abs() / 150.
    };
    let exposure = (value - 0.4 * ((dark + bright) / (n * 0.05)).min(1.)).max(0.);
    [
        rounded(sharp),
        variance,
        rounded(exposure),
        lum,
        bright / n,
        dark / n,
        faces,
        blink,
        expression,
        ear,
    ]
}
fn timestamp(p: &Path, ex: &Value) -> Option<f64> {
    ex["capture_ts"].as_f64().or_else(|| {
        p.file_stem()?
            .to_str()?
            .split(|c: char| !c.is_ascii_digit())
            .find(|s| s.len() >= 4)?
            .parse::<u32>()
            .ok()
            .map(|n| 1700000000. + n as f64)
    })
}
#[derive(Default)]
struct Quality {
    sharpness: f64,
    exposure: f64,
    blink: bool,
    faces: i64,
}
impl Quality {
    fn defect(&self) -> Option<&'static str> {
        if self.blink {
            Some("blink-detected")
        } else if self.sharpness < 0.25 {
            Some("too-soft")
        } else if self.exposure < 0.25 {
            Some("bad-exposure")
        } else {
            None
        }
    }
    fn keep_reason(&self) -> String {
        let mut reasons = vec![];
        if self.blink {
            reasons.push("blink-detected (kept — group best)");
        }
        if self.sharpness < 0.3 {
            reasons.push("soft-focus (kept — group best)");
        }
        if self.faces == 0 {
            reasons.push("no faces");
        }
        if reasons.is_empty() {
            "quality-selected".into()
        } else {
            reasons.join(", ")
        }
    }
}
struct Frame {
    capture: Option<brackets::Capture>,
    id: i64,
    time: Option<f64>,
    hash: u64,
    signature: Option<Signature>,
    vector: Option<Vec<f64>>,
    score: f64,
    manual: Option<bool>,
    quality: Quality,
}
pub(crate) struct Prior {
    pub logical: String,
    pub keep: Option<bool>,
    pub stamp: Value,
    pub source: Value,
}
pub fn run(path: &Path, opt: &Options) -> Result<Value> {
    analyze(path, opt, None, &mut [], None)
}
pub(crate) fn suggest(
    dir: &Path,
    opt: &Options,
    prior: &HashMap<PathBuf, Prior>,
    trials: &mut [Trial],
    referenced: bool,
) -> Result<Value> {
    ensure!(
        opt.no_export && opt.stages.is_empty(),
        "Suggestions must be read-only"
    );
    ensure!(
        trials.is_empty() || prior.values().all(|v| v.keep.is_none()),
        "Hide saved decisions before comparing targets"
    );
    // Only the explicitly linked originals belong in a referenced shoot.
    // Preserve project order regardless of how the drives are mounted.
    let linked = referenced.then(|| {
        let mut paths: Vec<_> = prior.keys().cloned().collect();
        paths.sort_by_key(|p| &prior[p].logical);
        paths
    });
    analyze(dir, opt, Some(prior), trials, linked)
}
fn analyze(
    path: &Path,
    opt: &Options,
    portable: Option<&HashMap<PathBuf, Prior>>,
    trials: &mut [Trial],
    linked: Option<Vec<PathBuf>>,
) -> Result<Value> {
    let dir = root(path)?;
    ensure!(
        opt.target.is_none_or(|p| p > 0. && p <= 100.)
            && opt.count != Some(0)
            && opt.timestamp_window.is_finite()
            && opt.timestamp_window >= 0.
            && (0.0..=1.0).contains(&opt.maybe_margin),
        "Invalid cull thresholds"
    );
    let photos = if let Some(files) = linked {
        files
    } else {
        walk(&dir)?
            .into_iter()
            .filter(|p| photo(p) && (!opt.no_recursive || p.parent() == Some(&dir)))
            .collect()
    };
    let pairs = if opt.pair_raw_jpeg {
        pairs::plan(&photos)?
    } else {
        Vec::new()
    };
    if opt.dry_run {
        if opt.pair_raw_jpeg {
            return Ok(
                json!({"files":photos.len(),"raw_jpeg_pairs":pairs.len(),"captures":photos.len()-pairs.len(),"dry_run":true}),
            );
        }
        return Ok(json!({"files":photos.len(),"dry_run":true}));
    }
    ensure!(!photos.is_empty(), "No supported photos");
    ensure!(
        (0.0..=1.).contains(&opt.similarity),
        "Similarity must lie between zero and one"
    );
    let mut encoder = opt
        .moment_model
        .as_deref()
        .map(crate::models::Embedder::load)
        .transpose()?;
    let mut offsets = Vec::new();
    for arg in &opt.time_offset {
        let (key, v) = arg
            .rsplit_once('=')
            .ok_or_else(|| anyhow::anyhow!("Use CAMERA=SECONDS"))?;
        let v = v.parse::<f64>()?;
        ensure!(v.is_finite(), "Invalid offset");
        offsets.push((key.to_lowercase(), v));
    }
    let mut w = weights(&opt.genre);
    let p = dir.join(".kehpt_weights.json");
    if p.exists() {
        let v = read_json(&p, 65536)?;
        for (i, key) in KEYS.iter().enumerate() {
            if let Some(n) = v.get(*key) {
                w[i] = n.as_f64().unwrap_or(-1.);
                ensure!((0.0..=1.).contains(&w[i]), "Invalid weight {key}");
            }
        }
    }
    ensure!(w[0] + w[1] + w[3] > 0., "Invalid weights");
    let enabled = |key: &str| opt.stages.is_empty() || opt.stages.iter().any(|s| s == key);
    let ingest = enabled("ingest");
    let cluster = enabled("cluster");
    ensure!(
        !opt.protect_variations || cluster,
        "Include the cluster stage with --protect-variations"
    );
    ensure!(
        !opt.protect_brackets || cluster,
        "Include the cluster stage with --protect-brackets"
    );
    let scoring = enabled("score");
    let select = enabled("select");
    let full = ingest && cluster && scoring && select;
    ensure!(
        !opt.pair_raw_jpeg || full,
        "Use a full cull to enable RAW+JPEG pairing. Staged runs reuse existing pairs."
    );
    let mut conn = if let Some(input) = portable {
        ensure!(
            photos.len() == input.len() && photos.iter().all(|p| input.contains_key(p)),
            "Cannot read every photo version. Check project notices."
        );
        let connection = Connection::open_in_memory()?;
        connection.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;")?;
        connection.execute_batch(include_str!("project.sql"))?;
        connection
    } else {
        db(&dir, false, ingest)?
    };
    let stop = crate::transfer::stop_token();
    let checkpoint = || -> Result<()> {
        if portable.is_some() && stop() {
            return Err(crate::transfer::stopped(
                "Analysis stopped. Your picks and ratings are unchanged.",
            ));
        }
        Ok(())
    };
    let progress = |stage: &str, done: usize| {
        if portable.is_some()
            && (done == photos.len() || done.is_multiple_of((photos.len() / 200).max(1)))
        {
            crate::transfer::progress(stage, done, photos.len(), 0);
        }
    };
    let completed = std::sync::atomic::AtomicUsize::new(0);
    // Decode and score outside the writer transaction. Only small records
    // survive these bounded worker pools. Commit in stable source order.
    let preview_dir = if portable.is_some() {
        home()?.join("darkroom")
    } else {
        dir.join(".kehpt_previews")
    };
    progress("Reading originals", 0);
    let prepared = rayon::ThreadPoolBuilder::new()
        .num_threads(opt.workers.into())
        .build()?
        .install(|| {
            photos
                .par_iter()
                .map(|path| -> Result<_> {
                    checkpoint()?;
                    let version = stamp(path)?;
                    let sha = digest(path)?;
                    if let Some(input) = portable {
                        let prior = &input[path];
                        ensure!(
                            prior.stamp == json!(version)
                                && (prior.source.is_null() || prior.source == sha),
                            "Original changed: {}",
                            path.display()
                        );
                    }
                    let preview = thumbnail(path, &preview_dir, 1024, Some(&sha))?;
                    let ex = if ingest || opt.protect_brackets {
                        exif(path)
                    } else {
                        Value::Null
                    };
                    ensure!(stamp(path)? == version, "Source changed during ingest");
                    progress(
                        "Reading originals",
                        completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
                    );
                    Ok((version, preview, ex, sha))
                })
                .collect::<Result<Vec<_>>>()
        })?;
    for &(r, j) in &pairs {
        let a = &prepared[r].2;
        let b = &prepared[j].2;
        for key in ["capture_ts", "camera"] {
            ensure!(
                a[key].is_null() || b[key].is_null() || a[key] == b[key],
                "Conflicting {key} for {} and {}. Check these files or disable RAW+JPEG pairing.",
                photos[r].display(),
                photos[j].display()
            );
        }
    }
    let mut detector = if scoring {
        crate::landmarks::Detector::configured()?
    } else {
        None
    };
    let backend = if detector.is_some() {
        "mediapipe-1.4-v2"
    } else {
        "haar-2"
    };
    // The thumbnail name already binds path, content digest, size and decoder
    // version. Cache only measurements for the built-in detector. A custom
    // landmark model can be replaced at any time. Never cache user decisions.
    let score_path = |p: &Path| p.with_extension(format!("{backend}.score-v1.json"));
    let cache_scores = portable.is_some() && detector.is_none();
    let mut reused = 0;
    let mut reuse = Vec::with_capacity(photos.len());
    for (path, (_, preview, _, _)) in photos.iter().zip(&prepared) {
        checkpoint()?;
        if detector.is_some() {
            progress("Checking faces", reuse.len());
        }
        let mut cached = None;
        if cache_scores {
            cached = read_json(&score_path(preview), 8192)
                .ok()
                .and_then(|v| serde_json::from_value::<(u64, [f64; 10], Signature)>(v).ok())
                .map(|(hash, values, signature)| (hash, values, Some(signature)));
            if cached.is_some() {
                reused += 1;
            }
        } else if scoring && !opt.force {
            let id = conn
                .prepare_cached("SELECT id FROM images WHERE path=?")?
                .query_row([utf(path)?], |r| r.get::<_, i64>(0))
                .optional()?;
            if let Some(id) = id {
                let v = meta(&conn, &format!("native:score:{id}"))?;
                if v["preview"] == utf(preview)? && v["backend"] == backend {
                    let signature = v
                        .get("signature")
                        .filter(|v| !v.is_null())
                        .map(|v| serde_json::from_value::<Signature>(v.clone()))
                        .transpose()?;
                    cached = Some((
                        v["hash"].as_u64().context("Bad cached hash")?,
                        serde_json::from_value::<[f64; 10]>(v["values"].clone())?,
                        signature,
                    ));
                }
            }
        }
        let faces = if cached.is_none() {
            detector
                .as_mut()
                .map(|d| d.score(&score_size(decode(preview)?)))
                .transpose()?
        } else {
            None
        };
        reuse.push((cached, faces));
    }
    let copy_sets = if portable.is_some() {
        exact::groups(
            photos
                .iter()
                .zip(&prepared)
                .map(|(path, (_, _, _, sha))| (path.as_path(), sha.as_str())),
        )
    } else {
        Default::default()
    };
    let copies = if scoring && detector.is_none() {
        exact::ExactCopies::new(
            prepared
                .iter()
                .zip(&reuse)
                .filter(|(_, (cached, _))| cached.is_none())
                .map(|((_, _, _, sha), _)| sha.as_str()),
        )
    } else {
        exact::ExactCopies::default()
    };
    completed.store(0, std::sync::atomic::Ordering::Relaxed);
    progress("Scoring photographs", 0);
    let results = rayon::ThreadPoolBuilder::new()
        .num_threads(opt.score_workers.into())
        .build()?
        .install(|| {
            prepared
                .par_iter()
                .zip(reuse)
                .map(|((_, preview, _, sha), (cache, faces))| -> Result<_> {
                    checkpoint()?;
                    if let Some((hash, values, mut signature)) = cache {
                        if opt.protect_variations && signature.is_none() {
                            signature = Some(Signature::measure(&decode(preview)?));
                        }
                        progress(
                            "Scoring photographs",
                            completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
                        );
                        return Ok((hash, values, signature));
                    }
                    if !cluster && !scoring {
                        return Ok((0, [0.; 10], None));
                    }
                    let result = copies.measure(sha, decode(preview)?, |im| {
                        let signature = opt.protect_variations.then(|| Signature::measure(&im));
                        (
                            phash(&im),
                            if scoring { score(im, faces) } else { [0.; 10] },
                            signature,
                        )
                    });
                    progress(
                        "Scoring photographs",
                        completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
                    );
                    if cache_scores {
                        // Cache failures must not prevent a read-only review.
                        let _ = write_json(&score_path(preview), &json!(result), true);
                    }
                    Ok(result)
                })
                .collect::<Result<Vec<_>>>()
        })?;
    let shared_scores = copies.shared_scores();
    drop(copies);
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut frames = vec![];
    // Ranking reorders the rows. Keep borrowed paths by original ID so
    // selection records can still be released one at a time during review.
    let mut original_paths = HashMap::new();
    for ((p, ((size, mtime), preview, ex, sha)), (hash, s, signature)) in
        photos.iter().zip(prepared).zip(results)
    {
        checkpoint()?;
        let original = utf(p)?;
        let ts = timestamp(p, &ex);
        if ingest {
            tx.prepare_cached("INSERT INTO images(path,filename,ext,size_bytes,capture_ts,camera,lens,iso,shutter,aperture,focal_mm,preview_path)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(path) DO UPDATE SET size_bytes=excluded.size_bytes,capture_ts=coalesce(excluded.capture_ts,capture_ts),camera=coalesce(excluded.camera,camera),lens=coalesce(excluded.lens,lens),iso=coalesce(excluded.iso,iso),shutter=coalesce(excluded.shutter,shutter),aperture=coalesce(excluded.aperture,aperture),focal_mm=coalesce(excluded.focal_mm,focal_mm),preview_path=excluded.preview_path")?.execute(params![original,file_name(p)?,format!(".{}",ext(p)),size,ts,ex["camera"].as_str(),ex["lens"].as_str(),ex["iso"],ex["shutter"],ex["aperture"],ex["focal_mm"],utf(&preview)?])?;
        } else {
            ensure!(
                tx.prepare_cached("SELECT 1 FROM images WHERE path=? AND size_bytes=?")?
                    .exists(params![original, size])?,
                "New or changed photo. Include the ingest stage."
            );
        }
        let (id,prior,prior_keep,ts,camera):(i64,Option<i64>,Option<bool>,Option<f64>,Option<String>)=tx.prepare_cached("SELECT i.id,s.human_override,s.selected,i.capture_ts,i.camera FROM images i LEFT JOIN selections s ON s.image_id=i.id WHERE path=?")?.query_row([original],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        crate::recovery::check(&tx, id, p, &sha)?;
        if ingest {
            set_meta(&tx, &crate::recovery::key(id), &json!(sha))?;
        }
        let key = format!("native:score:{id}");
        if scoring {
            set_meta(
                &tx,
                &key,
                &json!({"backend":backend,"preview":utf(&preview)?,"hash":hash,"values":s,"signature":signature}),
            )?;
            let c = ((s[0] * w[0] + s[2] * w[1] + s[8] * w[3]) / (w[0] + w[1] + w[3])
                - w[2] * s[7])
                .clamp(0., 1.);
            tx.prepare_cached("INSERT OR REPLACE INTO scores(image_id,sharpness,lap_variance,exposure,mean_luminance,highlight_clip,shadow_clip,face_count,blink_flag,expression,composite,min_ear)VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")?.execute(params![id,s[0],s[1],s[2],s[3],s[4],s[5],s[6]as i32,s[7]as i32,s[8],rounded(c),(s[9]>=0.).then_some(s[9])])?;
        }
        let (c, quality) = if select || scoring {
            tx.prepare_cached("SELECT composite,sharpness,exposure,blink_flag,face_count FROM scores WHERE image_id=?")?.query_row([id],
                |r|Ok((r.get::<_,f64>(0)?,Quality{
                    sharpness:r.get(1)?,exposure:r.get(2)?,blink:r.get(3)?,faces:r.get(4)?
                }))
            ).context("Score all frames before selecting")?
        } else {
            (0., Quality::default())
        };
        ensure!(
            (size, mtime) == stamp(p)?,
            "Photo changed while scoring {original}"
        );
        let offset = offsets
            .iter()
            .find(|(k, _)| camera.as_deref().unwrap_or("").to_lowercase().contains(k))
            .map_or(0., |o| o.1);
        let mut manual = if prior == Some(1) { prior_keep } else { None };
        if let Some(input) = portable {
            original_paths.insert(id, p.as_path());
            manual = input[p].keep;
            if let Some(keep) = manual {
                tx.prepare_cached("INSERT INTO selections(image_id,selected,reason,human_override) VALUES(?,?,'protected',1)")?.execute(params![id,keep])?;
            }
        }
        frames.push(Frame {
            capture: if opt.protect_brackets {
                brackets::Capture::from_exif(&ex)
            } else {
                None
            },
            id,
            time: ts.map(|t| t + offset),
            hash,
            signature,
            vector: encoder.as_mut().map(|e| e.vector(&preview)).transpose()?,
            score: c,
            manual,
            quality,
        });
    }
    ensure!(tx.query_row("SELECT COUNT(*) FROM images",[],|r|r.get::<_,usize>(0))?==photos.len(),"Project includes missing or excluded originals. Restore them before re-culling, or use relink for a moved project.");
    if full {
        let ids: Vec<_> = frames.iter().map(|f| f.id).collect();
        pairs::replace(&tx, &pairs, &ids)?;
    }
    let companions = pairs::companions(&tx)?;
    frames.retain(|f| !companions.contains(&f.id));
    if scoring
        && (opt.taste || opt.taste_weight.is_some() || dir.join(".kehpt_taste.json").exists())
        && !opt.no_taste
        && opt.taste_weight != Some(0.)
    {
        crate::learning::apply(&tx, &dir, opt.taste_weight)?;
        for f in &mut frames {
            f.score = tx
                .prepare_cached("SELECT composite FROM scores WHERE image_id=?")?
                .query_row([f.id], |r| r.get(0))?;
        }
    }
    frames.sort_by(|a, b| {
        a.time
            .unwrap_or(f64::INFINITY)
            .total_cmp(&b.time.unwrap_or(f64::INFINITY))
            .then(a.id.cmp(&b.id))
    });
    let mut groups: Vec<Vec<&Frame>> = vec![];
    let mut start = 0;
    let mut sets = brackets::Sets::new();
    let mut protected = HashSet::new();
    let mut variation_pairs = HashMap::new();
    if cluster {
        let mut variations = json!({});
        for (index, f) in frames.iter().enumerate() {
            checkpoint()?;
            progress("Comparing bursts", index);
            if protected.contains(&f.id) {
                continue;
            }
            if opt.protect_brackets {
                if let Some(set) = brackets::detect(
                    frames[index..]
                        .iter()
                        .map(|x| (x.id, x.time, x.hash, x.capture.as_ref())),
                    opt.timestamp_window,
                ) {
                    protected.extend(set.keys().copied());
                    groups.push(frames[index..index + set.len()].iter().collect());
                    sets.insert(groups.len() as i64, set);
                    continue;
                }
            }
            let Some(t) = f.time else {
                groups.push(vec![f]);
                continue;
            };
            while start < groups.len()
                && t - groups[start].last().unwrap().time.unwrap() > opt.timestamp_window
            {
                start += 1;
            }
            let mut separate = None;
            let group = groups[start..].iter_mut().find(|g| {
                if protected.contains(&g[0].id) {
                    return false;
                }
                let related = if let Some(v) = &f.vector {
                    let anchor = g[0];
                    t - anchor.time.unwrap() <= opt.timestamp_window
                        && anchor.vector.as_ref().is_some_and(|a| {
                            a.iter().zip(v).map(|(x, y)| x * y).sum::<f64>() >= opt.similarity
                        })
                } else {
                    g.iter()
                        .rev()
                        .take_while(|m| t - m.time.unwrap() <= opt.timestamp_window)
                        .any(|m| (m.hash ^ f.hash).count_ones() <= opt.phash_threshold)
                };
                if related && opt.protect_variations {
                    if let Some(reason) = g[0]
                        .signature
                        .as_ref()
                        .zip(f.signature.as_ref())
                        .and_then(|(a, b)| a.difference(b))
                    {
                        separate = Some((g[0].id, reason));
                        return false;
                    }
                }
                related
            });
            if let Some(g) = group {
                g.push(f)
            } else {
                if let Some((reference, difference)) = separate {
                    variations[(groups.len() + 1).to_string()] = json!(difference.reason());
                    // Only the frame which actually failed the comparison
                    // has evidence. Later members may differ from it again.
                    if portable.is_some() {
                        variation_pairs.insert(f.id, (reference, difference));
                    }
                }
                groups.push(vec![f])
            }
        }
        set_meta(&tx, brackets::KEY, &json!(sets))?;
        set_meta(&tx, "variation_groups:v1", &variations)?;
        tx.execute("DELETE FROM groups", [])?;
    } else if select {
        // The primary key starts with group_id. A lookup per frame by
        // image_id alone scanned the entire groups table on older projects.
        let mut membership = std::collections::HashMap::with_capacity(frames.len());
        let mut stmt = tx.prepare("SELECT image_id,group_id FROM groups")?;
        let mut members = stmt.query([])?;
        while let Some(row) = members.next()? {
            let previous = membership.insert(row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            ensure!(
                previous.is_none(),
                "A frame belongs to multiple groups. Run the cluster stage again."
            );
        }
        let mut persisted = std::collections::BTreeMap::new();
        for f in &frames {
            let key = membership.get(&f.id).copied().unwrap_or(-f.id);
            persisted.entry(key).or_insert_with(Vec::new).push(f);
        }
        for (id, set) in brackets::read(&tx)? {
            ensure!(
                persisted
                    .get(&id)
                    .is_some_and(|group| group.len() == set.len()
                        && group.iter().all(|f| set.contains_key(&f.id))),
                "Bracket membership changed. Run the cluster stage again."
            );
            protected.extend(set.keys().copied());
        }
        groups = persisted.into_values().collect();
    }
    if select {
        tx.execute("DELETE FROM selections WHERE human_override=0", [])?;
    }
    let mut candidates = vec![];
    for (i, g) in groups.iter().enumerate() {
        let top = if g.iter().any(|f| f.manual == Some(true)) {
            None
        } else {
            g.iter()
                .copied()
                .filter(|f| f.manual.is_none())
                .max_by(|a, b| a.score.total_cmp(&b.score).then(b.id.cmp(&a.id)))
        };
        if let Some(f) = top.filter(|f| !protected.contains(&f.id)) {
            candidates.push(f)
        }
        if !cluster {
            continue;
        }
        for f in g {
            tx.prepare_cached("INSERT INTO groups VALUES(?,?,?,?)")?
                .execute(params![
                    i + 1,
                    f.id,
                    top.is_some_and(|v| v.id == f.id),
                    format!("{:016x}", f.hash)
                ])?;
        }
    }
    if select {
        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
        let pct = opt.target.unwrap_or(match opt.genre.as_str() {
            "wedding" | "event" => 20.,
            "portrait" => 30.,
            "landscape" => 40.,
            _ => 25.,
        });
        let target = opt
            .count
            .unwrap_or_else(|| targets::count(frames.len(), pct))
            .min(frames.len());
        let reserved = frames
            .iter()
            .filter(|f| f.manual.unwrap_or_else(|| protected.contains(&f.id)))
            .count();
        let targets::Cut {
            chosen,
            borderline,
            cut,
        } = targets::rank(&candidates, target, reserved, opt.maybe_margin);
        let best: HashSet<_> = candidates.iter().map(|f| f.id).collect();
        for f in frames.iter().filter(|f| f.manual.is_none()) {
            let bracket = protected.contains(&f.id);
            let keep = bracket || chosen.contains(&f.id);
            let star = if !keep {
                0
            } else if f.score >= 0.85 {
                5
            } else if f.score >= 0.70 {
                4
            } else if f.score >= 0.55 {
                3
            } else {
                2
            };
            let explanation;
            let (label, flag, reason) = if bracket {
                ("green", "pick", "exposure bracket")
            } else if keep {
                explanation = f.quality.keep_reason();
                ("green", "pick", explanation.as_str())
            } else if borderline.contains(&f.id) {
                ("yellow", "", "maybe (group best, just below the cut)")
            } else {
                (
                    "",
                    "reject",
                    if !best.contains(&f.id) {
                        "duplicate-inferior"
                    } else {
                        f.quality.defect().unwrap_or("below-threshold")
                    },
                )
            };
            let distance = (f.score - if cut == 0. { 0.25 } else { cut }).abs();
            let confidence = (1. - 1. / (1. + (distance * 15. - 3.).exp())).clamp(0.5, 0.99);
            let confidence = if bracket {
                0.5
            } else {
                (confidence * 1000.).round_ties_even() / 1000.
            };
            tx.prepare_cached("INSERT INTO selections(image_id,selected,star,colour_label,pick_flag,reason,ai_confidence,human_override)VALUES(?,?,?,?,?,?,?,0)")?.execute(params![f.id,keep,star,label,flag,reason,confidence])?;
        }
    }
    set_meta(&tx, "directory", &json!(dir))?;
    set_meta(&tx, "genre", &json!(opt.genre))?;
    set_meta(&tx, "kehpt_version", &json!(env!("CARGO_PKG_VERSION")))?;
    set_meta(&tx, "last_run", &json!(chrono::Utc::now().timestamp()))?;
    set_meta(&tx, "cluster_settings", &Value::Null)?;
    tx.commit()?;
    let mut result = status(&conn, &dir)?;
    result["shared_scores"] = json!(shared_scores);
    if let Some(input) = portable {
        checkpoint()?;
        let mut entries = selections(&conn)?;
        if !trials.is_empty() {
            let alternatives = targets::alternatives(&entries, &candidates);
            for trial in trials {
                checkpoint()?;
                let target = targets::count(entries.len(), f64::from(trial.target));
                let selection =
                    targets::rank(&candidates, target, protected.len(), opt.maybe_margin);
                trial.outcomes = selection.replay(&entries, &protected, &alternatives);
            }
        }
        crate::web::attention::annotate(&mut entries);
        let mut analysis = Vec::with_capacity(entries.len());
        for row in entries {
            let p = Path::new(text(&row["path"]));
            let prior = input.get(p).context("Missing original after analysis")?;
            ensure!(
                prior.stamp == json!(stamp(p)?),
                "Photo changed while comparing bursts"
            );
            let mut analyzed = json!({
                "path":prior.logical,"stamp":prior.stamp,"protected":prior.keep.is_some(),
                "suggested":prior.keep.is_none()&&int(&row["selected"])==1,
                "rating":row["star"],"reason":row["reason"],"group":row["group_id"],
                "score":row["composite"],"sharpness":row["sharpness"],"exposure":row["exposure"],
                "blink":row["blink_flag"],"faces":row["face_count"],"hint":row["review_hint"]
            });
            if let Some((reference, difference)) = variation_pairs.get(&int(&row["id"])) {
                let anchor = original_paths
                    .get(reference)
                    .context("Missing variation reference")?;
                let mut evidence = serde_json::to_value(difference)?;
                evidence["reference"] = json!(
                    input
                        .get(*anchor)
                        .context("Missing linked variation")?
                        .logical
                );
                analyzed["variation"] = evidence;
            }
            if let Some(set) = copy_sets.get(p) {
                analyzed["copy_set"] = json!(set);
            }
            analysis.push(analyzed);
        }
        result["reused_scores"] = json!(reused);
        result["analysis"] = Value::Array(analysis);
        progress("Comparing bursts", photos.len());
    }
    if select && !opt.no_export {
        result["export"] =
            crate::transfer::export(&dir, &conn, opt.overwrite_sidecars, false, None, true)?;
    }
    Ok(result)
}
/// Return only cache entries belonging to this project, with keepers first.
/// Selecting a folder in the desktop app must not initialise or upgrade it.
pub fn previews(dir: &Path) -> Result<Value> {
    let db = crate::recovery::existing(dir, false, true)?;
    Ok(json!(preview_rows(&db, dir)?))
}

fn preview_rows(db: &Connection, dir: &Path) -> Result<Vec<Value>> {
    let cache = dir.join(".kehpt_previews");
    let mut frames = rows(
        db,
        "SELECT i.filename, i.preview_path FROM images i JOIN selections s ON i.id=s.image_id
         WHERE i.preview_path IS NOT NULL ORDER BY s.selected DESC, s.star DESC, i.id LIMIT 6",
        [],
    )?;
    frames.retain(|frame| {
        let p = Path::new(text(&frame["preview_path"]));
        p.parent() == Some(cache.as_path())
            && ext(p) == "jpg"
            && within(dir, p).is_ok()
            && p.is_file()
    });
    Ok(frames)
}

pub fn status(conn: &Connection, dir: &Path) -> Result<Value> {
    let mut v=rows(conn,"SELECT (SELECT count(*) FROM images) total_images,coalesce(sum(selected),0) kept,coalesce(sum(selected=0 AND colour_label='yellow' AND pick_flag='' AND human_override=0),0) maybe, coalesce(avg(ai_confidence),0) avg_confidence, (SELECT count(distinct group_id) FROM groups) total_groups FROM selections",[])?.remove(0);
    v["rejected"] = json!(
        conn.query_row(
            "SELECT count(*) FROM selections WHERE selected=0",
            [],
            |r| r.get::<_, i64>(0)
        )? - int(&v["maybe"])
    );
    let pairs: i64 = conn.query_row("SELECT COUNT(*) FROM raw_jpeg_pairs", [], |r| r.get(0))?;
    if pairs > 0 {
        v["total_files"] = v["total_images"].clone();
        v["total_images"] = json!(int(&v["total_images"]) - pairs);
        v["raw_jpeg_pairs"] = json!(pairs);
    }
    v["bracket_sets"] = json!(brackets::read(conn)?.len());
    v["variation_groups"] = json!(meta(conn, "variation_groups:v1")?
        .as_object()
        .map_or(0, |m| m.len()));
    v["genre"] = meta(conn, "genre")?;
    v["genres"] = json!(GENRES);
    v["directory"] = json!(dir);
    Ok(v)
}
