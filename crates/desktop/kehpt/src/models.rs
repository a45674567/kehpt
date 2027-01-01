//! Optional local inference. Downloads happen exclusively in the setup command.
use crate::{photo, storage::*};
use anyhow::{ensure, Context, Result};
use ort::{session::Session, value::Tensor};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const CLIP: &str = "6b7c523703ae26e39be4b03774966f8571c7f523";
pub const VERSION: &str = "clip-b32:6b7c523703ae26e39be4b03774966f8571c7f523:crop224-v1";
pub const SPEECH: &str = "whisper.cpp:5359861c739e955e79d9a303bcbc70fb988958b1:ggml-tiny";
pub const SUBJECT: usize = 5;
pub const MATTING: usize = 6;
pub const DENOISE: usize = 7;
pub const UPSCALE: usize = 8;
const MODELS: [(&str, &str, &str); 9] = [
    (
        "clip-tokenizer.json",
        "tokenizer.json",
        "f7f3b7af117d467b58374797691a6438d3e6b9e9cef800dfd5dced7f697a90cd",
    ),
    (
        "clip-text.onnx",
        "onnx/text_model_quantized.onnx",
        "73baab855d406190da9faa498cfedf65f15cf309f4cc7385b7b032e6d08e5c3a",
    ),
    (
        "clip-vision.onnx",
        "onnx/vision_model_quantized.onnx",
        "583fd1110a514667812fee7d684952aaf82a99b959760c8d7dca7e0ab9839299",
    ),
    (
        "ggml-tiny.bin",
        "ggml-tiny.bin",
        "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
    ),
    ("face_landmarker.task","https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task","64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff"),
    ("birefnet-lite-512.onnx","https://huggingface.co/studioludens/birefnet-lite-512/resolve/962e67969ec6acec9c19fab76acee4f5e22e990c/onnx/model.onnx","1cb0fb360dadd15af77c639085d77a9df67db0c64315560c3de005f676345ac2"),
    ("vitmatte-small.onnx","https://huggingface.co/Xenova/vitmatte-small-composition-1k/resolve/6bc1297f6140f055a227b6d2cfe8c093281f35d2/onnx/model.onnx","bf28d2e0be2c073286e88d60ad649d7123da2749a2d99133fd1098d5887e0225"),
    ("swinir_denoising_color_25.onnx","https://huggingface.co/Heliosoph/swinir-onnx/resolve/a4a77e2c33c32cfa4f39953b2aa87afec7f34aef/swinir_denoising_color_25.onnx","5fb427215c6a893b4c4aa27b6ab0aad66742fb9cb7ab24f65eff27b09cc2ea74"),
    ("realesr-general-x4v3.onnx","https://huggingface.co/CoderViking/realesr-general-x4v3-onnx/resolve/c6a971706797c7502945a2b4c4274fce4900d4ab/realesr-general-x4v3.onnx","1940a93ee08283a0a7286183186357b1688fe9fa8ede74604b424586aaddf112"),
];
pub fn checksum(index: usize) -> &'static str {
    MODELS[index].2
}
pub fn file(index: usize, install: bool) -> Result<PathBuf> {
    let (name, remote, expected) = MODELS[index];
    let dir = home()?.join("models");
    let path = within(&home()?, &dir.join(name))?;
    if path.is_file() && digest(&path)? == expected {
        return Ok(path);
    }
    ensure!(
        install,
        "Missing or damaged {name}. Run kehpt setup {}",
        match index {
            3 => "--speech",
            4 => "",
            SUBJECT => "--subject",
            MATTING => "--matting",
            DENOISE | UPSCALE => "--enhance",
            _ => "--search",
        }
    );
    let url = if index >= 4 {
        remote.to_string()
    } else if index == 3 {
        format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/{remote}")
    } else {
        format!("https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/{CLIP}/{remote}")
    };
    fs::create_dir_all(&dir)?;
    let tmp = tempfile::NamedTempFile::new_in(&dir)?;
    ensure!(
        Command::new("curl")
            .args([
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "-fsSL",
                "--max-time",
                "900",
                "--max-filesize",
                if index == SUBJECT {
                    "192000000"
                } else {
                    "128000000"
                },
                "--output"
            ])
            .arg(tmp.path())
            .arg(url)
            .status()
            .context("Install curl on PATH for the optional model download")?
            .success()
            && digest(tmp.path())? == expected,
        "Failed to download and verify {name}"
    );
    tmp.persist(&path)?;
    Ok(path)
}
pub fn setup(
    search: bool,
    speech: bool,
    library_only: bool,
    subject: bool,
    matting: bool,
    enhance: bool,
) -> Result<Value> {
    ensure!(
        !library_only || search || speech,
        "Choose --search or --speech with --library-only"
    );
    let mut files = vec![];
    let with_faces = !library_only && !subject && !matting && !enhance;
    if with_faces {
        files.push(file(4, true)?);
    }
    if search {
        for i in 0..3 {
            files.push(file(i, true)?);
        }
    }
    if speech {
        files.push(file(3, true)?);
    }
    if subject {
        files.push(file(SUBJECT, true)?);
    }
    if matting {
        files.push(file(MATTING, true)?);
    }
    if enhance {
        files.push(file(DENOISE, true)?);
        files.push(file(UPSCALE, true)?);
    }
    if !with_faces {
        return Ok(json!({"verified":files}));
    }
    Ok(
        json!({"verified":files,"faces":"Set KEHPT_MEDIAPIPE_1_4 for landmark scoring. Haar scoring is built in."}),
    )
}
fn session(index: usize) -> Result<Session> {
    open_model(&file(index, false)?)
}
pub fn runtime() -> Result<PathBuf> {
    let lib = PathBuf::from(
        std::env::var_os("ORT_DYLIB_PATH")
            .context("Set ORT_DYLIB_PATH to the absolute ONNX Runtime shared library path")?,
    );
    ensure!(lib.is_absolute() && lib.is_file(), "Invalid ORT_DYLIB_PATH");
    Ok(lib)
}

fn open_model(path: &Path) -> Result<Session> {
    ort::init_from(runtime()?)?.commit();
    Ok(Session::builder()?
        .with_intra_threads(2)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_file(path)?)
}
fn normalized(data: &[f32]) -> Result<Vec<f32>> {
    let n = data.iter().map(|x| x * x).sum::<f32>().sqrt();
    ensure!(
        data.len() == 512 && n.is_finite() && n > 1e-8,
        "Bad CLIP output"
    );
    Ok(data.iter().map(|v| v / n).collect())
}
fn image_vector(model: &mut Session, path: &Path) -> Result<Vec<f32>> {
    let crop = image::DynamicImage::ImageRgb8(photo::decode(path)?)
        .resize_to_fill(224, 224, image::imageops::FilterType::CatmullRom)
        .into_rgb8();
    let mut pixels = Vec::with_capacity(3 * 224 * 224);
    for (i, (avg, sd)) in [
        (0.48145466, 0.26862954),
        (0.4578275, 0.261_302_6),
        (0.40821073, 0.275_777_1),
    ]
    .into_iter()
    .enumerate()
    {
        pixels.extend(crop.pixels().map(|p| (p[i] as f32 / 255. - avg) / sd));
    }
    let tensor = Tensor::from_array(([1, 3, 224, 224], pixels))?;
    let out = model.run(ort::inputs!["pixel_values"=>tensor])?;
    normalized(out[0].try_extract_tensor::<f32>()?.1)
}
// Read-only evaluation also accepts catalogues created before compact indexing.
pub fn index_source(conn: &Connection) -> Result<&'static str> {
    Ok(
        if conn
            .prepare("SELECT 1 FROM sqlite_schema WHERE type='view' AND name='photo_index'")?
            .exists([])?
        {
            "photo_index"
        } else {
            "photo_vectors"
        },
    )
}

pub fn status() -> Value {
    let verified = |i| file(i, false).is_ok();
    json!({"photo":(0..3).all(verified), "speech":verified(3), "runtime":runtime().is_ok()})
}

fn compact_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|&x| half::f16::from_f32(x).to_le_bytes())
        .collect()
}

// SQLite blobs need not be aligned. Copy into a fixed local array, then
// use half's hardware-accelerated slice conversion where the CPU supports it.
// Keep the original reduction and division order so ties stay reproducible.
fn vector(blob: &[u8]) -> Result<[f32; 512]> {
    use half::slice::{HalfBitsSliceExt, HalfFloatSliceExt};
    let mut out = [0.; 512];
    match blob.len() {
        1024 => {
            let mut bits = [0_u16; 512];
            bytemuck::cast_slice_mut(&mut bits).copy_from_slice(blob);
            #[cfg(target_endian = "big")]
            for v in &mut bits {
                *v = u16::from_le(*v);
            }
            bits.reinterpret_cast::<half::f16>()
                .convert_to_f32_slice(&mut out);
        }
        2048 => {
            bytemuck::cast_slice_mut(&mut out).copy_from_slice(blob);
            #[cfg(target_endian = "big")]
            for v in &mut out {
                *v = f32::from_bits(u32::from_le(v.to_bits()));
            }
        }
        _ => anyhow::bail!("Invalid visual index entry. Index this drive again."),
    }
    Ok(out)
}

fn rank_blob(base: &[f32], blob: &[u8]) -> Result<f32> {
    let mut values = vector(blob)?;
    let n = values.iter().map(|x| x * x).sum::<f32>().sqrt();
    ensure!(n.is_finite() && n > 1e-8, "Bad CLIP output");
    for v in &mut values {
        *v /= n;
    }
    Ok(similarity(base, &values))
}

fn store(conn: &Connection, id: i64, preview: &str, values: &[f32]) -> Result<usize> {
    Ok(conn.execute(
        "INSERT OR REPLACE INTO compact_vectors(asset,preview,version,vector)
         SELECT id,preview,?,? FROM assets WHERE id=? AND preview=? AND present=1",
        params![VERSION, compact_bytes(values), id, preview],
    )?)
}

pub fn index(
    dir: &Path,
    conn: &mut Connection,
    drive: Option<&str>,
    batch_size: Option<usize>,
    compact: bool,
) -> Result<Value> {
    if let Some(name) = drive {
        ensure!(
            conn.prepare("SELECT 1 FROM drives WHERE name=?")?
                .exists([name])?,
            "Unknown drive. Scan it first or check its name."
        );
    }
    let missing = if compact {
        "EXISTS (SELECT 1 FROM photo_vectors v WHERE v.asset=a.id AND v.preview=a.preview AND v.version=?)"
    } else {
        "NOT EXISTS (SELECT 1 FROM photo_index v WHERE v.asset=a.id AND v.preview=a.preview AND v.version=?)"
    };
    let from = format!(
        "FROM assets a JOIN drives d ON a.drive=d.id
         WHERE a.present=1 AND a.preview IS NOT NULL AND {missing} AND (? IS NULL OR d.name=?)"
    );
    let available: usize = conn.query_row(
        &format!("SELECT count(*) {from}"),
        params![VERSION, drive, drive],
        |r| r.get(0),
    )?;
    let total = batch_size.unwrap_or(available).min(available);
    let mut done = 0;
    if total > 0 {
        let stage = if compact {
            "Compacting photo index"
        } else {
            "Indexing photos"
        };
        crate::transfer::progress(stage, 0, total, 0);
        let mut model = if compact { None } else { Some(session(2)?) };
        // Bound both memory and the duration of each write lock for large catalogues.
        let mut last = 0;
        let mut visited = 0;
        while visited < total {
            let assets = rows(
                conn,
                &format!("SELECT a.id,a.preview {from} AND a.id>? ORDER BY a.id LIMIT ?"),
                params![VERSION, drive, drive, last, (total - visited).min(128)],
            )?;
            if assets.is_empty() {
                break;
            }
            for r in assets {
                let id = int(&r["id"]);
                last = id;
                let name = text(&r["preview"]);
                if let Some(model) = &mut model {
                    done += store(conn, id, name, &image_vector(model, &preview(dir, name)?)?)?;
                } else {
                    let tx =
                        conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                    let blob:Vec<u8>=tx.query_row(
                        "SELECT vector FROM photo_vectors WHERE asset=? AND preview=? AND version=?",
                        params![id,name,VERSION],|r|r.get(0)
                    )?;
                    let count = store(&tx, id, name, &normalized(&vector(&blob)?)?)?;
                    if count == 1 {
                        tx.execute(
                            "DELETE FROM photo_vectors WHERE asset=? AND preview=? AND version=?",
                            params![id, name, VERSION],
                        )?;
                    }
                    tx.commit()?;
                    done += count;
                }
                visited += 1;
                crate::transfer::progress(stage, visited, total, 0);
            }
        }
    }
    let mut result = json!({"indexed":done});
    if compact {
        result["compacted"] = json!(done);
    }
    if batch_size.is_some() {
        result["remaining"] = json!(available - done);
    }
    Ok(result)
}
pub fn preview(dir: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        name.ends_with(".jpg") && !name.contains(['/', '\\']),
        "Invalid preview"
    );
    within(dir, &dir.join("previews").join(name))
}
struct TextEncoder {
    tokenizer: tokenizers::Tokenizer,
    model: Session,
}
impl TextEncoder {
    fn open() -> Result<Self> {
        let tokenizer = tokenizers::Tokenizer::from_file(file(0, false)?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Self {
            tokenizer,
            model: session(1)?,
        })
    }
    fn encode(&mut self, description: &str) -> Result<Vec<f32>> {
        let tokens = self
            .tokenizer
            .encode(description, true)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .get_ids()
            .iter()
            .map(|&t| t as i64)
            .collect::<Vec<_>>();
        ensure!(
            tokens.len() <= 77,
            "Description too long. Try a shorter phrase."
        );
        let tensor = Tensor::from_array(([1, tokens.len()], tokens))?;
        let out = self.model.run(ort::inputs!["input_ids"=>tensor])?;
        normalized(out[0].try_extract_tensor::<f32>()?.1)
    }
}

fn compose(
    reference: Option<Vec<f32>>,
    positive: &str,
    negative: &str,
    mut encode: impl FnMut(&str) -> Result<Vec<f32>>,
) -> Result<Vec<f32>> {
    let (positive, negative) = (positive.trim(), negative.trim());
    ensure!(
        reference.is_some() || !positive.is_empty(),
        "Choose a photo or describe one in 1–500 characters"
    );
    ensure!(
        positive.chars().count() <= 500 && negative.chars().count() <= 500,
        "Use up to 500 characters per description"
    );
    ensure!(
        negative.is_empty() || !negative.eq_ignore_ascii_case(positive),
        "Use different descriptions for what you want and what to avoid"
    );
    let mut base = reference.unwrap_or_else(|| vec![0.; 512]);
    // A negative prompt changes the order, never silently discards an asset.
    for (phrase, weight) in [(positive, 1.0), (negative, -0.65)] {
        if !phrase.is_empty() {
            for (value, x) in base.iter_mut().zip(encode(phrase)?) {
                *value += weight * x;
            }
        }
    }
    normalized(&base)
}

fn similarity(query: &[f32], vector: &[f32]) -> f32 {
    query.iter().zip(vector).map(|(a, b)| a * b).sum()
}

pub fn reference(conn: &Connection, id: i64) -> Result<(String, Vec<f32>)> {
    let source = index_source(conn)?;
    let (preview, blob): (String, Vec<u8>) = conn
        .query_row(
            &format!(
                "SELECT v.preview,v.vector FROM {source} v JOIN assets a ON v.asset=a.id
            WHERE a.id=? AND a.preview=v.preview AND a.present=1 AND v.version=?"
            ),
            params![id, VERSION],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .context("Index this photo in Library before using it as a reference")?;
    Ok((preview, normalized(&vector(&blob)?)?))
}

#[derive(Default)]
pub struct SearchProfile {
    pub(crate) fullscan_steps: i32,
    encoder_us: u64,
    prepare_us: u64,
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    similarity_ns: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
impl SearchProfile {
    pub fn metrics(&self, sql: std::time::Duration) -> Value {
        use std::sync::atomic::Ordering::Relaxed;
        json!({"event":"semantic_search","encoder_open_us":self.encoder_us,"prepare_us":self.prepare_us,
        "sql_us":sql.as_micros() as u64,"fullscan_steps":self.fullscan_steps,
        "vectors":self.calls.load(Relaxed),"similarity_us":self.similarity_ns.load(Relaxed)/1000})
    }
}

pub fn rank(
    conn: &Connection,
    q: &str,
    similar: Option<i64>,
    negative: &str,
    mut profile: Option<&mut SearchProfile>,
) -> Result<()> {
    let start = profile.as_ref().map(|_| std::time::Instant::now());
    let reference = similar
        .map(|id| reference(conn, id).map(|r| r.1))
        .transpose()?;
    let mut encoder = None;
    let base = compose(reference, q, negative, |description| {
        if encoder.is_none() {
            let begin = profile.as_ref().map(|_| std::time::Instant::now());
            encoder = Some(TextEncoder::open()?);
            if let (Some(p), Some(begin)) = (profile.as_deref_mut(), begin) {
                p.encoder_us = begin.elapsed().as_micros() as u64;
            }
        }
        encoder
            .as_mut()
            .context("No text encoder")?
            .encode(description)
    })?;
    let counters = profile.zip(start).map(|(p, start)| {
        p.prepare_us = start.elapsed().as_micros() as u64;
        (p.calls.clone(), p.similarity_ns.clone())
    });
    conn.create_scalar_function(
        "photo_similarity",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DIRECTONLY,
        move |ctx| {
            let clock = counters.as_ref().map(|_| std::time::Instant::now());
            let blob = ctx.get_raw(0).as_blob()?;
            let score = rank_blob(&base, blob).map_err(|_| rusqlite::Error::InvalidQuery)? as f64;
            if let (Some((calls, ns)), Some(clock)) = (&counters, clock) {
                use std::sync::atomic::Ordering::Relaxed;
                calls.fetch_add(1, Relaxed);
                ns.fetch_add(clock.elapsed().as_nanos() as u64, Relaxed);
            }
            Ok(score)
        },
    )?;
    Ok(())
}

// A short photographic vocabulary keeps review fast and avoids identity guesses.
// Prompt vectors live for one local browser session. No catalogue writes on lookup.
const KEYWORDS: &[&str] = &[
    "portrait",
    "group portrait",
    "wedding ceremony",
    "bouquet",
    "wedding rings",
    "dance floor",
    "reception",
    "table setting",
    "cake",
    "live music",
    "sports",
    "crowd",
    "silhouette",
    "backlight",
    "sunrise",
    "sunset",
    "night sky",
    "snow",
    "rain",
    "beach",
    "ocean",
    "lake",
    "waterfall",
    "mountains",
    "desert",
    "forest",
    "flowers",
    "wildlife",
    "bird",
    "dog",
    "cat",
    "horse",
    "city skyline",
    "architecture",
    "interior",
    "street",
    "road",
    "car",
    "boat",
    "airplane",
    "food",
    "product photography",
    "black and white",
    "aerial view",
    "macro photography",
];

#[derive(Default)]
pub struct Keywords(Vec<Vec<f32>>);
impl Keywords {
    pub fn suggest(&mut self, (preview, vector): (String, Vec<f32>)) -> Result<Value> {
        if self.0.is_empty() {
            let mut model = TextEncoder::open()?;
            self.0 = KEYWORDS
                .iter()
                .map(|word| model.encode(&format!("a photo of {word}")))
                .collect::<Result<_>>()?;
        }
        let mut ranked: Vec<_> = KEYWORDS
            .iter()
            .zip(&self.0)
            .map(|(word, v)| (*word, similarity(&vector, v)))
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let words: Vec<_> = ranked.into_iter().take(5).map(|r| r.0).collect();
        Ok(json!({"preview":preview,"suggestions":words}))
    }
}

pub fn approve_keywords(conn: &mut Connection, id: i64, data: &Value) -> Result<Value> {
    ensure!(
        data["confirm"] == true,
        "Review the keywords and confirm first"
    );
    let words = data["words"].as_array().context("Select keywords")?;
    ensure!((1..=5).contains(&words.len()), "Select up to five keywords");
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let (preview, _) = reference(&tx, id)?;
    ensure!(
        data["preview"] == preview,
        "The photo changed. Review fresh suggestions."
    );
    let mut added = 0;
    for word in words {
        let name = text(word);
        ensure!(KEYWORDS.contains(&name), "Unknown keyword");
        added += tx.execute(
            "INSERT OR IGNORE INTO labels(asset,kind,name) VALUES(?,'tag',?)",
            params![id, name],
        )?;
    }
    tx.commit()?;
    Ok(json!({"added":added}))
}
pub fn transcribe(p: &Path, language: Option<&str>) -> Result<(String, Value, String)> {
    let model = file(3, false)?;
    let tmp = tempfile::tempdir()?;
    let audio = tmp.path().join("audio.wav");
    let base = tmp.path().join("result");
    let lang = language.unwrap_or("auto");
    ensure!(
        (2..=4).contains(&lang.len()) && lang.chars().all(|c| c.is_ascii_lowercase()),
        "Invalid language code"
    );
    ensure!(
        crate::video::ffmpeg()?
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-i"
            ])
            .arg(p)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
            .arg(&audio)
            .status()
            .context("Choose FFmpeg in Library or install it on PATH")?
            .success(),
        "FFmpeg audio extraction failed"
    );
    ensure!(
        Command::new(std::env::var_os("KEHPT_WHISPER").unwrap_or_else(|| "whisper-cli".into()))
            .arg("-m")
            .arg(model)
            .args(["-l", lang, "-np", "-oj", "-of"])
            .arg(&base)
            .arg("-f")
            .arg(audio)
            .stdout(std::process::Stdio::null())
            .status()
            .context("Choose whisper-cli in Library or install it on PATH")?
            .success(),
        "Whisper inference failed"
    );
    let output = read_json(&base.with_extension("json"), 32 * 1024 * 1024)?;
    let mut segments = vec![];
    let mut body = vec![];
    for row in output["transcription"]
        .as_array()
        .context("Missing segments")?
    {
        let s = text(&row["text"]).trim();
        if !s.is_empty() {
            body.push(s.to_lowercase());
            segments.push(json!([number(&row["offsets"]["from"]) / 1000., s]));
        }
    }
    Ok((
        text(&output["result"]["language"]).into(),
        json!(segments),
        body.join(" "),
    ))
}

/// Load a caller-supplied encoder once per operation. Never open a model path
/// supplied by an untrusted project or catalogue.
pub struct Embedder {
    model: Session,
    pub digest: String,
    dims: Option<usize>,
}
impl Embedder {
    pub fn load(path: &Path) -> Result<Self> {
        ensure!(
            path.is_file() && !path.is_symlink(),
            "Choose a trusted ONNX model file"
        );
        let model = open_model(path)?;
        ensure!(
            model.inputs().len() == 1 && !model.outputs().is_empty(),
            "Expected one image input and at least one output"
        );
        Ok(Self {
            model,
            digest: digest(path)?,
            dims: None,
        })
    }
    pub fn vector(&mut self, preview: &Path) -> Result<Vec<f64>> {
        let shape = self.model.inputs()[0]
            .dtype()
            .tensor_shape()
            .context("Expected an image tensor")?;
        ensure!(
            shape.len() == 4 && shape[0] <= 1,
            "Expected a single four-dimensional image input"
        );
        let first = shape[1] == 3 || (shape[3] != 3 && shape[1] < 0);
        ensure!(
            shape[if first { 1 } else { 3 }] == 3 || shape[if first { 1 } else { 3 }] < 0,
            "Expected three channels"
        );
        let size = |n: i64| if n <= 0 { 224 } else { n as usize };
        let h = size(shape[if first { 2 } else { 1 }]);
        let w = size(shape[if first { 3 } else { 2 }]);
        ensure!(w <= 4096 && h <= 4096, "Encoder image size too large");
        let im = image::imageops::resize(
            &photo::decode(preview)?,
            w as u32,
            h as u32,
            image::imageops::FilterType::Triangle,
        );
        let mut data = Vec::with_capacity(3 * h * w);
        let layout = if first {
            for i in 0..3 {
                data.extend(im.pixels().map(|p| p[i] as f32 / 255.));
            }
            [1, 3, h, w]
        } else {
            data.extend(im.as_raw().iter().map(|v| *v as f32 / 255.));
            [1, h, w, 3]
        };
        let out = self
            .model
            .run(ort::inputs![Tensor::from_array((layout, data))?])?;
        let values = out[0].try_extract_tensor::<f32>()?.1;
        ensure!(
            (1..=16384).contains(&values.len())
                && *self.dims.get_or_insert(values.len()) == values.len(),
            "Invalid or inconsistent embedding dimensions"
        );
        let norm = values
            .iter()
            .map(|v| (*v as f64).powi(2))
            .sum::<f64>()
            .sqrt();
        ensure!(norm.is_finite(), "Non-finite visual features");
        Ok(values
            .iter()
            .map(|v| *v as f64 / if norm > 1e-8 { norm } else { 1. })
            .collect())
    }
}

pub fn cached_bytes(dir: &Path, name: &str) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(preview(dir, name)?)?;
    let mut bytes = Vec::new();
    file.take(16_000_000).read_to_end(&mut bytes)?;
    ensure!(bytes.len() < 16_000_000, "Invalid thumbnail");
    Ok(bytes)
}
pub fn cached_image(dir: &Path, name: &str) -> Result<image::RgbImage> {
    let mut reader = image::ImageReader::with_format(
        std::io::Cursor::new(cached_bytes(dir, name)?),
        image::ImageFormat::Jpeg,
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    reader.limits(limits);
    Ok(reader.decode()?.into_rgb8())
}

#[cfg(test)]
mod search_tests {
    use super::*;

    fn axis(i: usize) -> Vec<f32> {
        let mut v = vec![0.; 512];
        v[i] = 1.;
        v
    }

    #[test]
    fn negative_descriptions_demote_but_do_not_hide_matches() -> Result<()> {
        let query = compose(Some(axis(0)), "sea", "boats", |phrase| {
            Ok(axis(if phrase == "sea" { 1 } else { 2 }))
        })?;
        assert!(similarity(&query, &axis(0)) > 0.);
        assert!(similarity(&query, &axis(1)) > 0.);
        assert!(similarity(&query, &axis(2)) < 0.);
        assert!(compose(None, "", "boats", |_| unreachable!()).is_err());
        assert!(compose(None, "Sea", "sea", |_| unreachable!()).is_err());
        assert!(compose(None, "sea", &"a".repeat(501), |_| unreachable!()).is_err());
        Ok(())
    }

    #[test]
    fn direct_scoring_matches_legacy_rounding_for_unaligned_both_precisions() -> Result<()> {
        let src: Vec<f32> = (0..512).map(|i| (i as f32 - 234.0) / 371.).collect();
        let query = normalized(&src)?;
        for half_precision in [false, true] {
            let mut bytes = vec![0];
            let mut decoded = vec![];
            for &v in &src {
                if half_precision {
                    let item = half::f16::from_f32(v);
                    bytes.extend(item.to_le_bytes());
                    decoded.push(item.to_f32());
                } else {
                    bytes.extend(v.to_le_bytes());
                    decoded.push(v);
                }
            }
            let expected = similarity(&query, &normalized(&decoded)?);
            assert_eq!(
                rank_blob(&query, &bytes[1..])?.to_bits(),
                expected.to_bits()
            );
        }
        for len in [0, 1, 1024, 2048] {
            assert!(rank_blob(&query, &vec![0; len]).is_err());
            assert!(rank_blob(&query, &vec![255; len]).is_err());
        }
        Ok(())
    }

    #[test]
    fn album_search_preserves_rank_and_skips_scans_of_unrelated_photos() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("catalog.sql"))?;
        seed_catalogue(&mut db, 800)?;
        // Album contains the reference, an older FP32 index, two FP16
        // entries, a stale preview and an offline photo.
        db.execute_batch(
            "INSERT INTO labels VALUES (1,'album','test'), (11,'album','test');
             UPDATE assets SET preview='new' WHERE id=200;
             UPDATE assets SET present=0 WHERE id=400;",
        )?;
        let mut f = crate::library::Find {
            limit: 800,
            semantic: true,
            similar: Some(1),
            ..Default::default()
        };
        let expected: Vec<_> = crate::library::find(&db, &f)?
            .into_iter()
            .filter(|row| matches!(row["id"].as_i64(), Some(11 | 600 | 800)))
            .collect();
        assert_eq!(expected.len(), 3);
        f.album = Some("TEST".into());
        let mut profile = SearchProfile::default();
        let hits = crate::library::query_profiled(&db, &f, false, Some(&mut profile))?;
        assert_eq!(hits, expected);
        assert!(profile.fullscan_steps < 80);
        f.limit = 1;
        f.offset = 1;
        assert_eq!(crate::library::find(&db, &f)?, expected[1..2]);

        // Metadata browsing still includes offline album members.
        f.semantic = false;
        f.similar = None;
        f.limit = 10;
        f.offset = 0;
        let members = crate::library::find(&db, &f)?;
        assert_eq!(members.len(), 6);
        assert!(members.iter().any(|row| row["id"] == 400));
        f.album = Some("missing".into());
        assert!(crate::library::find(&db, &f)?.is_empty());
        Ok(())
    }

    #[test]
    fn compact_batches_preserve_legacy_rank_and_skip_stale_vectors() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE photo_vectors(asset INTEGER PRIMARY KEY,preview TEXT,version TEXT,
            vector BLOB CHECK(length(vector)=2048))",
        )?;
        assert_eq!(index_source(&db)?, "photo_vectors");
        db.execute_batch(include_str!("catalog.sql"))?;
        db.execute_batch("INSERT INTO drives(id,name) VALUES(1,'Trial')")?;
        for (id, coords) in [(1, [1., 0.]), (2, [0.7, 0.3]), (3, [0.2, 0.8])] {
            let mut values = vec![0.; 512];
            values[..2].copy_from_slice(&coords);
            let bytes = normalized(&values)?
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>();
            db.execute(
                "INSERT INTO assets(id,path,drive,present,preview) VALUES(?,?,1,1,?)",
                params![id, format!("{id}.cr2"), format!("{id}.jpg")],
            )?;
            db.execute(
                "INSERT INTO photo_vectors VALUES(?,?,?,?)",
                params![id, format!("{id}.jpg"), VERSION, bytes],
            )?;
        }
        let matches = |db: &Connection| {
            crate::library::find(
                db,
                &crate::library::Find {
                    similar: Some(1),
                    semantic: true,
                    limit: 20,
                    ..Default::default()
                },
            )
        };
        let before = matches(&db)?;
        assert_eq!(before[0]["id"], 2);
        assert_eq!(
            index(tmp.path(), &mut db, Some("Trial"), Some(2), true)?["remaining"],
            1
        );
        let after = matches(&db)?;
        assert_eq!(after.len(), 2);
        assert_eq!(after[0]["id"], 2);
        assert!((number(&before[0]["relevance"]) - number(&after[0]["relevance"])).abs() < 0.001);
        assert_eq!(
            db.query_row("SELECT sum(length(vector)) FROM photo_index", [], |r| r
                .get::<_, usize>(
                0
            ))?,
            4096
        );
        assert_eq!(
            index(tmp.path(), &mut db, None, None, true)?["compacted"],
            1
        );
        assert_eq!(index(tmp.path(), &mut db, None, None, false)?["indexed"], 0);
        db.execute("UPDATE assets SET preview='changed.jpg' WHERE id=2", [])?;
        assert_eq!(matches(&db)?.len(), 1);
        assert!(reference(&db, 2).is_err());
        assert!(vector(&[0; 512]).is_err());
        Ok(())
    }

    #[test]
    fn keyword_suggestions_are_read_only_and_approval_is_atomic() -> Result<()> {
        let mut db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("catalog.sql"))?;
        db.execute_batch("INSERT INTO assets(id,present,preview) VALUES(1,1,'1.jpg')")?;
        store(&db, 1, "1.jpg", &axis(1))?;
        let mut model = Keywords((0..KEYWORDS.len()).map(axis).collect());
        let suggestion = model.suggest(reference(&db, 1)?)?;
        assert_eq!(suggestion["suggestions"][0], KEYWORDS[1]);
        let mut decision = json!({"preview":"1.jpg","words":[KEYWORDS[1]]});
        assert!(approve_keywords(&mut db, 1, &decision).is_err());
        decision["confirm"] = json!(true);
        decision["words"] = json!([KEYWORDS[1], "bogus"]);
        assert!(approve_keywords(&mut db, 1, &decision).is_err());
        assert_eq!(
            db.query_row("SELECT count(*) FROM labels", [], |r| r.get::<_, usize>(0))?,
            0
        );
        decision["words"] = json!([KEYWORDS[1]]);
        assert_eq!(approve_keywords(&mut db, 1, &decision)?["added"], 1);
        assert_eq!(approve_keywords(&mut db, 1, &decision)?["added"], 0);
        decision["preview"] = json!("stale.jpg");
        assert!(approve_keywords(&mut db, 1, &decision).is_err());
        Ok(())
    }
}

#[test]
#[ignore = "seeded semantic search benchmark, no downloads"]
fn seeded_catalogue_latency() -> Result<()> {
    let count = benchmark_count()?;
    let mut conn = Connection::open_in_memory()?;
    conn.execute_batch(include_str!("catalog.sql"))?;
    seed_catalogue(&mut conn, count)?;
    for filtered in [true, false] {
        measure_search(&conn, count, filtered)?;
    }
    Ok(())
}

#[test]
#[ignore = "file-backed semantic search benchmark, no downloads"]
fn seeded_catalogue_file_latency() -> Result<()> {
    let count = benchmark_count()?;
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().canonicalize()?;
    seed_catalogue(&mut db(&dir, true, true)?, count)?;
    let bytes = database_path(&dir, true)?.metadata()?.len();
    eprintln!("catalogue_bytes={bytes}");
    for filtered in [true, false] {
        // A new SQLite page cache for each first query. The OS may cache files.
        let now = std::time::Instant::now();
        let conn = crate::recovery::existing(&dir, true, true)?;
        eprintln!("open_us={}", now.elapsed().as_micros());
        measure_search(&conn, count, filtered)?;
    }
    Ok(())
}

#[cfg(test)]
fn benchmark_count() -> Result<usize> {
    let count: usize = std::env::var("KEHPT_BENCH_ASSETS")
        .unwrap_or_else(|_| "100000".into())
        .parse()?;
    ensure!(
        (2000..=1_000_000).contains(&count),
        "Choose 2000 to 1000000 assets"
    );
    Ok(count)
}

#[cfg(test)]
fn seed_catalogue(db: &mut Connection, count: usize) -> Result<()> {
    db.execute_batch("INSERT INTO drives(id,name) VALUES(1,'Trial')")?;
    let tx = db.transaction()?;
    let mut seed = 1781u32;
    for id in 1..=count {
        let values: Vec<_> = (0..512)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as i32) as f32 / i32::MAX as f32
            })
            .collect();
        let v = normalized(&values)?;
        tx.prepare_cached(
            "INSERT INTO assets(id,drive,path,present,preview) VALUES (?,1,?,1,'p')",
        )?
        .execute(params![id, id.to_string()])?;
        if id % 11 == 0 {
            let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            tx.prepare_cached("INSERT INTO photo_vectors VALUES (?,'p',?,?)")?
                .execute(params![id, VERSION, bytes])?;
        } else {
            tx.prepare_cached("INSERT INTO compact_vectors VALUES (?,'p',?,?)")?
                .execute(params![id, VERSION, compact_bytes(&v)])?;
        }
        if id % 200 == 0 {
            tx.prepare_cached("INSERT INTO labels VALUES (?,'album','test')")?
                .execute([id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
fn measure_search(db: &Connection, count: usize, filtered: bool) -> Result<()> {
    let f = crate::library::Find {
        similar: Some(1),
        semantic: true,
        limit: 10,
        album: filtered.then(|| "test".into()),
        ..Default::default()
    };
    let mut samples = Vec::new();
    let mut first = None;
    for n in 0..11 {
        let now = std::time::Instant::now();
        let mut profile = SearchProfile::default();
        let hits = crate::library::query_profiled(db, &f, false, Some(&mut profile))?;
        let elapsed = now.elapsed().as_micros();
        assert_eq!(hits.len(), 10);
        assert_eq!(
            profile.calls.load(std::sync::atomic::Ordering::Relaxed),
            if filtered { count / 200 } else { count - 1 }
        );
        if filtered {
            assert!(
                profile.fullscan_steps < (count / 10) as i32,
                "album searched unrelated rows: {}",
                profile.fullscan_steps
            );
        }
        if n == 0 {
            eprintln!("assets={count} filtered={filtered} first_us={elapsed}");
            first = Some(hits);
        } else {
            assert_eq!(first.as_ref(), Some(&hits));
            samples.push(elapsed);
        }
    }
    samples.sort();
    eprintln!("warm p50_us={} p95_us={}", samples[4], samples[9]);
    Ok(())
}
