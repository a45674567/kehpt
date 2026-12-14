use crate::{photo::*, storage::*};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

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
    #[arg(long,default_value="general",value_parser=GENRES)]
    pub genre: String,
    #[arg(long,conflicts_with="count",value_parser=clap::value_parser!(u32).range(1..=100))]
    pub target: Option<u32>,
    #[arg(long)]
    pub count: Option<usize>,
    #[arg(long,default_value_t=12,value_parser=clap::value_parser!(u32).range(..=64))]
    pub phash_threshold: u32,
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
fn score(im: image::RgbImage) -> [f64; 9] {
    let im = resize(im, 512);
    let (faces, blink, expression) = crate::faces::detect(&im);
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
        sharp,
        variance,
        exposure,
        lum,
        bright / n,
        dark / n,
        faces.len() as f64,
        blink as u8 as f64,
        expression,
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
struct Frame {
    id: i64,
    time: Option<f64>,
    hash: u64,
    score: f64,
    manual: Option<bool>,
    defect: bool,
}
pub fn run(path: &Path, opt: &Options) -> Result<Value> {
    let dir = root(path)?;
    ensure!(
        opt.timestamp_window.is_finite()
            && opt.timestamp_window >= 0.
            && (0.0..=1.0).contains(&opt.maybe_margin),
        "Invalid cull thresholds"
    );
    let photos: Vec<PathBuf> = walk(&dir)?
        .into_iter()
        .filter(|p| photo(p) && (!opt.no_recursive || p.parent() == Some(&dir)))
        .collect();
    if opt.dry_run {
        return Ok(json!({"files":photos.len(),"dry_run":true}));
    }
    ensure!(!photos.is_empty(), "No supported photos");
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
    let mut conn = db(&dir, false, true)?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut frames = vec![];
    for p in &photos {
        let (size, mtime) = stamp(p)?;
        let original = utf(p)?;
        let preview = thumbnail(p, &dir.join(".kehpt_previews"), 1024)?;
        let ex = exif(p);
        let ts = timestamp(p, &ex);
        tx.execute("INSERT INTO images(path,filename,ext,size_bytes,capture_ts,camera,lens,iso,shutter,aperture,focal_mm,preview_path)
            VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(path) DO UPDATE SET size_bytes=excluded.size_bytes,capture_ts=coalesce(excluded.capture_ts,capture_ts),camera=coalesce(excluded.camera,camera),lens=coalesce(excluded.lens,lens),iso=coalesce(excluded.iso,iso),shutter=coalesce(excluded.shutter,shutter),aperture=coalesce(excluded.aperture,aperture),focal_mm=coalesce(excluded.focal_mm,focal_mm),preview_path=excluded.preview_path",
            params![original,file_name(p)?,format!(".{}",ext(p)),size,ts,ex["camera"].as_str(),ex["lens"].as_str(),ex["iso"],ex["shutter"],ex["aperture"],ex["focal_mm"],utf(&preview)?])?;
        let (id,prior,prior_keep,ts,camera):(i64,Option<i64>,Option<bool>,Option<f64>,Option<String>)=tx.query_row("SELECT i.id,s.human_override,s.selected,i.capture_ts,i.camera FROM images i LEFT JOIN selections s ON s.image_id=i.id WHERE path=?",[original],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        let key = format!("native:score:{id}");
        let cached = meta(&tx, &key)?;
        let (hash, s) = if !opt.force && cached["preview"] == utf(&preview)? {
            (
                cached["hash"].as_u64().context("Bad cached hash")?,
                serde_json::from_value::<[f64; 9]>(cached["values"].clone())?,
            )
        } else {
            let im = decode(&preview)?;
            let hash = phash(&im);
            let s = score(im);
            set_meta(
                &tx,
                &key,
                &json!({"preview":utf(&preview)?,"hash":hash,"values":s}),
            )?;
            (hash, s)
        };
        let c = ((s[0] * w[0] + s[2] * w[1] + s[8] * w[3]) / (w[0] + w[1] + w[3]) - w[2] * s[7])
            .clamp(0., 1.);
        tx.execute("INSERT OR REPLACE INTO scores(image_id,sharpness,lap_variance,exposure,mean_luminance,highlight_clip,shadow_clip,face_count,blink_flag,expression,composite)VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![id,s[0],s[1],s[2],s[3],s[4],s[5],s[6]as i32,s[7]as i32,s[8],c])?;
        ensure!(
            (size, mtime) == stamp(p)?,
            "Photo changed while scoring {original}"
        );
        let offset = offsets
            .iter()
            .find(|(k, _)| camera.as_deref().unwrap_or("").to_lowercase().contains(k))
            .map_or(0., |o| o.1);
        frames.push(Frame {
            id,
            time: ts.map(|t| t + offset),
            hash,
            score: c,
            manual: if prior == Some(1) { prior_keep } else { None },
            defect: s[0] < 0.25 || s[2] < 0.25 || s[7] > 0.,
        });
    }
    ensure!(tx.query_row("SELECT COUNT(*) FROM images",[],|r|r.get::<_,usize>(0))?==photos.len(),"Project includes missing or excluded originals. Restore them before re-culling to preserve decisions.");
    if (opt.taste || opt.taste_weight.is_some() || dir.join(".kehpt_taste.json").exists())
        && !opt.no_taste
        && opt.taste_weight != Some(0.)
    {
        crate::learning::apply(&tx, &dir, opt.taste_weight)?;
        for f in &mut frames {
            f.score = tx.query_row(
                "SELECT composite FROM scores WHERE image_id=?",
                [f.id],
                |r| r.get(0),
            )?;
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
    for f in &frames {
        let Some(t) = f.time else {
            groups.push(vec![f]);
            continue;
        };
        while start < groups.len()
            && groups[start]
                .last()
                .and_then(|frame| frame.time)
                .is_some_and(|previous| t - previous > opt.timestamp_window)
        {
            start += 1;
        }
        let group = groups[start..].iter_mut().find(|g| {
            g.iter()
                .rev()
                .take_while(|m| {
                    m.time
                        .is_some_and(|previous| t - previous <= opt.timestamp_window)
                })
                .any(|m| (m.hash ^ f.hash).count_ones() <= opt.phash_threshold)
        });
        if let Some(g) = group {
            g.push(f)
        } else {
            groups.push(vec![f])
        }
    }
    tx.execute("DELETE FROM groups", [])?;
    tx.execute("DELETE FROM selections WHERE human_override=0", [])?;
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
        if let Some(f) = top {
            candidates.push(f)
        }
        for f in g {
            tx.execute(
                "INSERT INTO groups VALUES(?,?,?,?)",
                params![
                    i + 1,
                    f.id,
                    top.is_some_and(|v| v.id == f.id),
                    format!("{:016x}", f.hash)
                ],
            )?;
        }
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let pct = opt.target.unwrap_or(match opt.genre.as_str() {
        "wedding" | "event" => 20,
        "portrait" => 30,
        "landscape" => 40,
        _ => 25,
    });
    let target = opt
        .count
        .unwrap_or((photos.len() * pct as usize / 100).max(1))
        .min(photos.len());
    let quota = target
        .saturating_sub(frames.iter().filter(|f| f.manual == Some(true)).count())
        .min(candidates.len());
    let cut = if quota > 0 {
        candidates[quota - 1].score
    } else {
        0.
    };
    let chosen: HashSet<_> = candidates[..quota].iter().map(|f| f.id).collect();
    let best: HashSet<_> = candidates.iter().map(|f| f.id).collect();
    let borderline: HashSet<_> = candidates[quota..]
        .iter()
        .filter(|f| {
            quota > 0 && opt.maybe_margin > 0. && !f.defect && f.score >= cut - opt.maybe_margin
        })
        .take(((target as f64 * 0.5).round_ties_even() as usize).max(1))
        .map(|f| f.id)
        .collect();
    for f in frames.iter().filter(|f| f.manual.is_none()) {
        let keep = chosen.contains(&f.id);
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
        let (label, flag, reason) = if keep {
            ("green", "pick", "quality-selected")
        } else if borderline.contains(&f.id) {
            ("yellow", "", "maybe (group best, just below the cut)")
        } else {
            (
                "",
                "reject",
                if !best.contains(&f.id) {
                    "duplicate-inferior"
                } else if f.defect {
                    "blink, focus or exposure below threshold"
                } else {
                    "below-threshold"
                },
            )
        };
        let distance = (f.score - if cut == 0. { 0.25 } else { cut }).abs();
        let confidence = (1. - 1. / (1. + (distance * 15. - 3.).exp())).clamp(0.5, 0.99);
        tx.execute("INSERT INTO selections(image_id,selected,star,colour_label,pick_flag,reason,ai_confidence,human_override)VALUES(?,?,?,?,?,?,?,0)",params![f.id,keep,star,label,flag,reason,confidence])?;
    }
    set_meta(&tx, "directory", &json!(dir))?;
    set_meta(&tx, "genre", &json!(opt.genre))?;
    set_meta(&tx, "kehpt_version", &json!(env!("CARGO_PKG_VERSION")))?;
    set_meta(&tx, "last_run", &json!(chrono::Utc::now().timestamp()))?;
    set_meta(&tx, "cluster_settings", &Value::Null)?;
    tx.commit()?;
    let mut result = status(&conn, &dir)?;
    if !opt.no_export {
        result["export"] =
            crate::transfer::export(&dir, &conn, opt.overwrite_sidecars, false, None)?;
    }
    Ok(result)
}
pub fn status(conn: &Connection, dir: &Path) -> Result<Value> {
    let mut v=rows(conn,"SELECT count(*) total_images,coalesce(sum(selected),0) kept,coalesce(sum(selected=0 AND colour_label='yellow' AND pick_flag='' AND human_override=0),0) maybe, coalesce(avg(ai_confidence),0) avg_confidence, (SELECT count(distinct group_id) FROM groups) total_groups FROM selections",[])?.remove(0);
    v["rejected"] = json!(int(&v["total_images"]) - int(&v["kept"]) - int(&v["maybe"]));
    v["genre"] = meta(conn, "genre")?;
    v["genres"] = json!(GENRES);
    v["directory"] = json!(dir);
    Ok(v)
}
