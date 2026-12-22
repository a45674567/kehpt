//! Build immutable render caches for verified media. The recipe, artifact
//! hashes and frame-map receipts are shared with the review server.
use super::{
    catalogue, compat, probe, text,
    tools::{self, path},
};
use crate::{
    files,
    vault::{Vault, audit},
};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use rusqlite::params;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, io::Read, path::Path, sync::LazyLock};

const RECIPE: &str = "web-960-v2-pts";
const SAMPLE_LIMIT: usize = 120;
const SAMPLE_BYTES: usize = 8 * 8 * 3;

fn sample(source: &Path, seconds: f64) -> Result<Vec<u8>> {
    let seek = seconds.to_string();
    let mut args = vec![
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
    ];
    if seconds > 0.0 {
        args.extend(["-ss", &seek]);
    }
    args.extend([
        "-i",
        path(source)?,
        "-vf",
        "scale=8:8:flags=area",
        "-frames:v",
        "1",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
        "-",
    ]);
    let raw = tools::run("ffmpeg", &args)?;
    ensure!(
        raw.len() == SAMPLE_BYTES,
        "Cannot read a frame at that time"
    );
    Ok(raw)
}

pub fn similar(
    v: &Vault,
    rev: &str,
    reference: &Path,
    seconds: f64,
    limit: usize,
) -> Result<Value> {
    ensure!(
        seconds.is_finite() && seconds >= 0.0,
        "Invalid reference time"
    );
    let rgb = sample(&reference.canonicalize()?, seconds)?;
    let mut stmt = v.db.prepare("SELECT fid,info FROM assets WHERE rev=?")?;
    let mut rows = stmt.query([rev])?;
    let mut hits = vec![];
    while let Some(row) = rows.next()? {
        let fid = row.get_ref(0)?.as_str()?;
        let info: Value = serde_json::from_str(row.get_ref(1)?.as_str()?)?;
        if let Some(points) = info["samples"].as_array() {
            for point in points {
                let hex = text(point, "rgb")?;
                ensure!(
                    hex.len() == SAMPLE_BYTES * 2 && hex.is_ascii(),
                    "Invalid frame sample"
                );
                let mut sum = 0_u32;
                for (i, x) in rgb.iter().enumerate() {
                    let y = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)?;
                    sum += u32::from(x.abs_diff(y)).pow(2);
                }
                hits.push((
                    sum,
                    fid.to_owned(),
                    point["start_ms"].as_u64().context("Invalid shot time")?,
                ));
            }
        }
    }
    hits.sort_unstable();
    Ok(Value::Array(hits.into_iter().take(limit).map(|(distance,file,start)|
        json!({"file":file,"start_ms":start,"squared_rgb_distance":distance})).collect()))
}

fn digest(root: &Path, name: &str) -> Result<String> {
    let data = files::regular(root, Path::new(name))?;
    let len = data.metadata()?.len();
    Ok(files::stream(data, std::io::sink(), len, false)?.digest)
}

fn load(root: &Path, name: &str) -> Result<Value> {
    let file = files::regular(root, Path::new(name))?;
    ensure!(
        file.metadata()?.len() <= 64 * 1024 * 1024,
        "Oversized render metadata"
    );
    let mut data = Vec::new();
    file.take(64 * 1024 * 1024 + 1).read_to_end(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

struct Recipe<'a> {
    source: &'a Path,
    original: &'a Value,
    digest: &'a str,
    video: bool,
    key: String,
    expected: BTreeSet<&'static str>,
}

impl Recipe<'_> {
    fn cached(&self, dest: &Path) -> Result<Value> {
        let mut data = load(dest, "complete.json")?;
        let checksum = data
            .as_object_mut()
            .context("Invalid receipt")?
            .remove("checksum")
            .context("Missing receipt hash")?;
        ensure!(
            checksum == compat::digest(&data, false)
                && data["key"] == self.key
                && data["source"] == self.digest
                && data["recipe"] == RECIPE,
            "Changed receipt"
        );
        let hashes = data["artifacts"].as_object().context("Missing artifacts")?;
        ensure!(
            hashes.len() == self.expected.len() && (!self.video || data["timeline"].is_object()),
            "Incomplete render"
        );
        for &name in &self.expected {
            ensure!(
                hashes.get(name).and_then(Value::as_str) == Some(&digest(dest, name)?),
                "Changed artifact"
            );
        }
        Ok(data)
    }
    fn encode(&self, args: &[&str], output: &Path) -> Result<()> {
        let mut ff = vec![
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            path(self.source)?,
            "-map_metadata:s",
            "-1",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
        ];
        ff.extend_from_slice(args);
        ff.push(path(output)?);
        tools::run("ffmpeg", &ff)?;
        Ok(())
    }
    fn generate(&self, stage: &Path) -> Result<Value> {
        let mut receipt =
            json!({"key":self.key,"source":self.digest,"recipe":RECIPE,"artifacts":{}});
        self.encode(
            &["-vf", "scale=min(960\\,iw):-2", "-frames:v", "1"],
            &stage.join("poster.jpg"),
        )?;
        if self.video {
            let stream = probe::stream(self.original, "video").context("Missing video stream")?;
            let proxy = stage.join("proxy.mp4");
            self.encode(
                &[
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a:0?",
                    "-vf",
                    "scale=min(960\\,iw):-2,pad=ceil(iw/2)*2:ceil(ih/2)*2",
                    "-fps_mode",
                    "passthrough",
                    "-enc_time_base:v",
                    text(stream, "time_base")?,
                    "-pix_fmt",
                    "yuv420p",
                    "-c:v",
                    "libx264",
                    "-bf",
                    "0",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "23",
                    "-c:a",
                    "aac",
                    "-movflags",
                    "+faststart",
                ],
                &proxy,
            )?;
            receipt["timeline"] = probe::build(self.source, self.original, stage)?;
            if self.expected.contains("wave.png") {
                self.encode(
                    &[
                        "-filter_complex",
                        "[0:a:0]showwavespic=s=960x100:colors=0x59c9ae",
                        "-frames:v",
                        "1",
                    ],
                    &stage.join("wave.png"),
                )?;
            }
            let cuts = cuts(&proxy)?;
            files::write_new(&stage.join("cuts.json"), &serde_json::to_vec(&cuts)?)?;
        }
        for &name in &self.expected {
            files::regular(stage, Path::new(name))?.sync_all()?;
            receipt["artifacts"][name] = json!(digest(stage, name)?);
        }
        receipt["checksum"] = json!(compat::digest(&receipt, false));
        files::write_new(&stage.join("complete.json"), &serde_json::to_vec(&receipt)?)?;
        Ok(receipt)
    }
    fn prepare(&self, dest: &Path) -> Result<(Value, bool)> {
        if let Ok(hit) = self.cached(dest) {
            return Ok((hit, true));
        }
        let parent = dest.parent().context("Invalid render root")?;
        let tmp = tempfile::tempdir_in(parent)?;
        let stage = tmp.path().join("build");
        files::mkdir(&stage)?;
        let receipt = self.generate(&stage)?;
        if dest.symlink_metadata().is_ok() {
            fs::rename(dest, tmp.path().join("invalid"))?;
        }
        fs::rename(stage, dest)?;
        files::sync_dir(parent)?;
        Ok((receipt, false))
    }
}

fn cuts(proxy: &Path) -> Result<BTreeSet<i64>> {
    static SCENE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"pts_time:([0-9.]+)").expect("scene timestamp"));
    let data = tools::run(
        "ffmpeg",
        &[
            "-nostdin",
            "-v",
            "error",
            "-copyts",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            path(proxy)?,
            "-vf",
            "select='gt(scene,0.32)',metadata=print:file=-",
            "-an",
            "-f",
            "null",
            "-",
        ],
    )?;
    let mut points = BTreeSet::from([0]);
    for stamp in SCENE.captures_iter(std::str::from_utf8(&data)?) {
        points.insert(catalogue::millis(&json!(stamp[1].parse::<f64>()?))?);
    }
    Ok(points)
}

fn details(source: &Path, original: &Value) -> Result<Value> {
    let video =
        probe::stream(original, "video").context("Expected a playable video or photograph")?;
    ensure!(
        video["disposition"]["attached_pic"].as_u64().unwrap_or(0) == 0,
        "Attached image"
    );
    let mut info = json!({});
    for field in [
        "codec_name",
        "width",
        "height",
        "time_base",
        "avg_frame_rate",
        "start_time",
    ] {
        info[field] = video[field].clone();
    }
    info["duration"] = original["format"]["duration"].clone();
    info["stream_timecode"] = video["tags"]["timecode"].clone();
    info["format_timecode"] = original["format"]["tags"]["timecode"].clone();
    info["timecode"] = info["stream_timecode"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map_or_else(|| info["format_timecode"].clone(), |s| json!(s));
    match tools::run(
        "exiftool",
        &[
            "-json",
            "-G1",
            "-EXIF:All",
            "-XMP:All",
            "-IPTC:All",
            path(source)?,
        ],
    ) {
        Ok(data) => {
            let mut result: Value = serde_json::from_slice(&data)?;
            let record = result
                .as_array_mut()
                .and_then(|a| a.first_mut())
                .and_then(Value::as_object_mut)
                .context("Invalid tag response")?;
            record.remove("SourceFile");
            info["embedded"] = Value::Object(std::mem::take(record));
        }
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {}
        Err(e) => return Err(e),
    }
    Ok(info)
}

struct Render {
    info: Value,
    shots: Vec<(i64, i64)>,
    reused: bool,
}

fn render(v: &Vault, source: &Path, hash: &str, suffix: &str, video: bool) -> Result<Render> {
    use std::fmt::Write;
    let original = probe::inspect(source)?;
    let mut info = details(source, &original)?;
    let key = files::sha(format!("{hash}{RECIPE}{suffix}").as_bytes());
    let dest = v.root.join("renders").join(&key);
    let mut expected = BTreeSet::from(["poster.jpg"]);
    if video {
        expected.extend(["proxy.mp4", "frames.bin", "cuts.json"]);
        if probe::stream(&original, "audio").is_some() {
            expected.insert("wave.png");
        }
    }
    let recipe = Recipe {
        source,
        original: &original,
        digest: hash,
        video,
        key,
        expected,
    };
    let (mut receipt, reused) = recipe.prepare(&dest)?;
    info["render"] = json!(recipe.key);
    info["mode"] = json!(if video { "video" } else { "photo" });
    info["recipe"] = json!(RECIPE);
    info["artifacts"] = receipt["artifacts"].take();
    info["waveform"] = json!(recipe.expected.contains("wave.png"));
    let mut shots = Vec::new();
    let mut points = vec![0];
    if video {
        info["timeline"] = receipt["timeline"].take();
        info["duration"] = info["timeline"]["duration"].clone();
        let end = catalogue::millis(&json!(text(&info, "duration")?.parse::<f64>()?))?;
        points = serde_json::from_value(load(&dest, "cuts.json")?)?;
        ensure!(
            points.first() == Some(&0) && points.windows(2).all(|p| p[0] < p[1]),
            "Invalid shot times"
        );
        for (i, &start) in points.iter().enumerate() {
            shots.push((
                start,
                points.get(i + 1).copied().unwrap_or_else(|| end.max(start)),
            ));
        }
    }
    let mut samples = vec![];
    let proxy = dest.join("proxy.mp4");
    for ms in points.into_iter().take(SAMPLE_LIMIT) {
        let seconds = format!("{}.{:03}", ms / 1000, ms % 1000).parse()?;
        let raw = sample(if video { &proxy } else { source }, seconds)?;
        let mut rgb = String::with_capacity(SAMPLE_BYTES * 2);
        for byte in raw {
            write!(rgb, "{byte:02x}")?;
        }
        samples.push(json!({"start_ms":ms,"rgb":rgb}));
    }
    info["samples"] = Value::Array(samples);
    info["visual_sample_limit"] = json!(SAMPLE_LIMIT);
    Ok(Render {
        info,
        shots,
        reused,
    })
}

fn save(v: &Vault, rev: &str, fid: &str, mut render: Render) -> Result<()> {
    let db = v.transaction()?;
    let old = super::Asset::read(&db, rev, fid)?;
    let info = &mut render.info;
    for key in ["custom", "overrides", "sharing"] {
        if let Some(data) = old.info.get(key) {
            info[key] = data.clone();
        }
    }
    catalogue::refresh(rev, fid, info);
    db.execute(
        "DELETE FROM video_consent WHERE rev=? AND fid=? AND (digest<>? OR frame_map<>?)",
        params![
            rev,
            fid,
            old.digest,
            info["artifacts"]["frames.bin"].as_str().unwrap_or_default()
        ],
    )?;
    db.execute(
        "UPDATE assets SET info=? WHERE rev=? AND fid=?",
        params![info.to_string(), rev, fid],
    )?;
    db.execute(
        "DELETE FROM spans WHERE rev=? AND fid=? AND kind='shot'",
        [rev, fid],
    )?;
    for (i, (a, b)) in render.shots.into_iter().enumerate() {
        db.execute(
            "INSERT INTO spans VALUES(?,?,?,?,'shot',?)",
            params![rev, fid, a, b, format!("Shot {}", i + 1)],
        )?;
    }
    db.commit()?;
    Ok(())
}

pub fn run(v: &Vault, rev: &str) -> Result<Value> {
    let _lock = v.exclusive()?;
    v.verify(rev)?;
    let raw = v.stored(rev)?;
    let package = crate::manifest::Package::decode(&raw)?;
    let root = v.folder(rev)?;
    let mut indexed = 0;
    let mut reused = 0;
    let mut failed = vec![];
    let mut entries = package.files().collect::<Vec<_>>();
    entries.sort_unstable_by_key(|(_, record)| record.get("path"));
    for (fid, record) in entries {
        let source = root.join(record.get("path"));
        let Some(extension) = source.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        let suffix = format!(".{}", extension.to_ascii_lowercase());
        let video = match suffix.as_str() {
            ".jpeg" | ".jpg" | ".png" | ".tif" | ".tiff" | ".webp" => false,
            ".mp4" | ".mov" | ".mxf" | ".mkv" | ".webm" | ".avi" | ".m4v" => true,
            _ => continue,
        };
        match render(v, &source, record.get("sha256"), &suffix, video) {
            Ok(output) => {
                reused += i32::from(output.reused);
                save(v, rev, fid, output)?;
                indexed += 1;
            }
            Err(e) => {
                let reason = e.to_string();
                audit(
                    &v.db,
                    "operator",
                    "index-failed",
                    &json!({"revision":rev,"file":fid,"reason":reason}),
                )?;
                failed.push(json!({"file":fid,"reason":reason}));
            }
        }
    }
    audit(
        &v.db,
        "operator",
        "indexed",
        &json!({"revision":rev,"indexed":indexed,"reused":reused,"failed":failed}),
    )?;
    Ok(json!({"indexed":indexed,"reused":reused,"failed":failed}))
}
