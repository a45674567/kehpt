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
const MODELS: [(&str, &str, &str); 7] = [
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
];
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
) -> Result<Value> {
    ensure!(
        !library_only || search || speech,
        "Choose --search or --speech with --library-only"
    );
    let mut files = vec![];
    let with_faces = !library_only && !subject && !matting;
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
pub fn index(
    dir: &Path,
    conn: &Connection,
    drive: Option<&str>,
    batch_size: Option<usize>,
) -> Result<Value> {
    if let Some(name) = drive {
        ensure!(
            conn.prepare("SELECT 1 FROM drives WHERE name=?")?
                .exists([name])?,
            "Unknown drive. Scan it first or check its name."
        );
    }
    let assets=rows(conn,"SELECT a.id,a.preview FROM assets a JOIN drives d ON a.drive=d.id LEFT JOIN photo_vectors v ON v.asset=a.id AND v.preview=a.preview AND v.version=? WHERE a.present=1 AND a.preview IS NOT NULL AND v.asset IS NULL AND (? IS NULL OR d.name=?) ORDER BY a.id",params![VERSION,drive,drive])?;
    let available = assets.len();
    let mut done = 0;
    if !assets.is_empty() {
        let mut model = session(2)?;
        for r in assets.into_iter().take(batch_size.unwrap_or(available)) {
            let path = preview(dir, text(&r["preview"]))?;
            let vec: Vec<u8> = image_vector(&mut model, &path)?
                .iter()
                .flat_map(|f| f.to_le_bytes())
                .collect();
            done+=conn.execute("INSERT OR REPLACE INTO photo_vectors(asset,preview,version,vector) SELECT id,preview,?,? FROM assets WHERE id=? AND preview=? AND present=1",params![VERSION,vec,int(&r["id"]),text(&r["preview"])])?;
        }
    }
    let mut result = json!({"indexed":done});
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
fn vector(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}
pub fn rank(conn: &Connection, q: &str, similar: Option<i64>) -> Result<()> {
    let base = if let Some(id) = similar {
        ensure!(
            q.trim().is_empty(),
            "Choose a description or a reference image"
        );
        let blob:Vec<u8>=conn.query_row("SELECT v.vector FROM photo_vectors v JOIN assets a ON v.asset=a.id WHERE a.id=? AND a.preview=v.preview AND v.version=?",params![id,VERSION],|r|r.get(0))?;
        normalized(&vector(&blob))?
    } else {
        ensure!(
            !q.trim().is_empty() && q.chars().count() <= 500,
            "Describe a photo in 1–500 characters"
        );
        let tokenizer = tokenizers::Tokenizer::from_file(file(0, false)?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let tokens = tokenizer
            .encode(q.trim(), true)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .get_ids()
            .iter()
            .map(|&t| t as i64)
            .collect::<Vec<_>>();
        ensure!(tokens.len() <= 77, "Description too long");
        let tensor = Tensor::from_array(([1, tokens.len()], tokens))?;
        let mut model = session(1)?;
        let out = model.run(ort::inputs!["input_ids"=>tensor])?;
        normalized(out[0].try_extract_tensor::<f32>()?.1)?
    };
    conn.create_scalar_function(
        "photo_similarity",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DIRECTONLY,
        move |ctx| {
            let data = ctx.get::<Vec<u8>>(0)?;
            Ok(base
                .iter()
                .zip(vector(&data))
                .map(|(a, b)| a * b)
                .sum::<f32>() as f64)
        },
    )?;
    Ok(())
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
