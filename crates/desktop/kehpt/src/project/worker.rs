//! One in-memory base per desktop preview session. The worker has no edit,
//! export or project-management commands. It accepts bounded JSON requests
//! and returns the same RGB frames as project detail, with a request ID.
use super::*;
use crate::preview_time::Stages;
use image::{Rgb32FImage, RgbImage};
use std::io::BufRead;

pub(super) enum Base {
    Linear(Rgb32FImage),
    Display(RgbImage),
}

impl Base {
    fn reduced(&self, edge: u32) -> Option<Self> {
        match self {
            Self::Linear(rgb) => linear::reduced(rgb, edge).map(Self::Linear),
            Self::Display(rgb) => {
                let (w, h) = rgb.dimensions();
                if w.max(h) <= edge {
                    return None;
                }
                let scale = f64::from(edge) / f64::from(w.max(h));
                let dim = |v| (f64::from(v) * scale).round().max(1.) as u32;
                Some(Self::Display(image::imageops::thumbnail(
                    rgb,
                    dim(w),
                    dim(h),
                )))
            }
        }
    }

    pub(super) fn load(
        recipe: &Recipe,
        path: &Path,
        edge: Option<u32>,
        stages: &mut Stages,
    ) -> Result<Self> {
        if let Some(linear) = &recipe.linear {
            return Ok(Self::Linear(linear.load_timed(path, edge, stages)?));
        }
        Ok(Self::Display(match edge {
            Some(n) => image::load_from_memory_with_format(
                &photo::timed_preview(path, n, stages)?,
                image::ImageFormat::Jpeg,
            )?
            .into_rgb8(),
            None => photo::decode(path)?,
        }))
    }
}

#[derive(PartialEq)]
struct Key {
    path: PathBuf,
    stamp: (u64, i64),
    identity: [u64; 4],
    edge: u32,
    // Inversion precedes reduction. White balance, exposure and local tools
    // come later and must not force another decode.
    linear: Option<Vec<u8>>,
}

#[derive(Default)]
pub(super) struct Resident {
    entry: Option<(Key, Base)>,
    // Retain at most one secondary size, derived before applying the recipe.
    reduced: Option<(u32, Option<Base>)>,
    interactive: bool,
    stages: Stages,
    hit: bool,
    verified: Option<Verified>,
    linked: references::Preview,
}

#[derive(PartialEq)]
struct Verified {
    path: PathBuf,
    stamp: (u64, i64),
    identity: [u64; 4],
    digest: String,
}

impl Resident {
    pub(super) fn render(
        &mut self,
        recipe: &mut Recipe,
        path: &Path,
        edge: u32,
    ) -> Result<RgbImage> {
        let key = Key {
            path: path.to_owned(),
            stamp: stamp(path)?,
            identity: preview_identity(path)?,
            edge: if self.interactive { 1600 } else { edge },
            linear: recipe
                .linear
                .as_ref()
                .map(linear::Linear::base_key)
                .transpose()?,
        };
        self.hit = self
            .entry
            .as_ref()
            .is_some_and(|(previous, _)| previous == &key);
        self.stages.lookup_us = self.stages.lap();
        if !self.hit {
            self.entry = None;
            self.reduced = None;
            let base = Base::load(recipe, path, Some(key.edge), &mut self.stages)?;
            ensure!(
                stamp(path)? == key.stamp && preview_identity(path)? == key.identity,
                "Original changed during decode"
            );
            self.entry = Some((key, base));
        }
        let mut base = &self.entry.as_ref().unwrap().1;
        self.stages.prepare_us = self.stages.lap();
        if self.interactive {
            if self.reduced.as_ref().is_none_or(|(size, _)| *size != edge) {
                self.reduced = Some((edge, base.reduced(edge)));
                self.stages.draft_us = self.stages.lap();
            }
            if let Some((_, Some(reduced))) = &self.reduced {
                base = reduced;
            }
        }
        Ok(match base {
            Base::Linear(source) => recipe.apply_linear(source),
            Base::Display(source) => source.clone(),
        })
    }

    fn request(&mut self, folder: &Path, data: &[u8]) -> Result<RgbImage> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            edge: u32,
            row: Value,
            #[serde(default)]
            interactive: bool,
        }
        let Request {
            edge,
            row,
            interactive,
        } = serde_json::from_slice(data)?;
        ensure!((64..=1600).contains(&edge), "Invalid preview size");
        ensure!(
            !interactive || matches!(edge, 768 | 1536),
            "Invalid drag preview size"
        );
        self.interactive = interactive;
        let path = match self.linked.path(folder, &row)? {
            Some(path) => path,
            None => original(folder, &row)?,
        };
        let before = stamp(&path)?;
        let identity = preview_identity(&path)?;
        ensure!(
            row["stamp"].is_null() || row["stamp"] == json!(before),
            "Original changed. Reopen the project."
        );
        if let Some(expected) = row["source"].as_str() {
            let source = Verified {
                path: path.clone(),
                stamp: before,
                identity,
                digest: expected.to_owned(),
            };
            if self.verified.as_ref() != Some(&source) {
                ensure!(
                    digest(&path)? == expected,
                    "Original changed. Reopen the project."
                );
                self.verified = Some(source);
            }
        }
        self.stages.verify_us = self.stages.lap();
        let (image, _) = render_pixels(folder, &row, Some(edge), None, None, Some((self, &path)))?;
        ensure!(
            stamp(&path)? == before && preview_identity(&path)? == identity,
            "Original changed during render"
        );
        self.stages.adjust_us = self.stages.lap();
        Ok(image)
    }
}

// A length prefix makes short reads and oversized requests fatal rather
// than treating part of an edit as another request. Status 0 is a rejected
// edit, 1 a new base, 2 a resident hit. Failures carry no paths or pixels.
pub(super) fn run(folder: &Path) -> Result<Value> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    let trace = std::env::var_os("KEHPT_PREVIEW_TRACE").is_some();
    if trace {
        let _ = writeln!(std::io::stderr().lock(), "kehpt-preview-ready-v1");
    }
    let mut cache = Resident::default();
    let mut data = Vec::new();
    while !input.fill_buf()?.is_empty() {
        let mut header = [0; 12];
        input.read_exact(&mut header)?;
        let len = u32::from_le_bytes(header[8..].try_into().unwrap()) as usize;
        ensure!(len <= 16 << 20, "Preview request too large");
        data.resize(len, 0);
        input.read_exact(&mut data)?;
        if trace {
            cache.stages = Stages::start(u64::from_le_bytes(header[..8].try_into().unwrap()));
        }
        let frame = cache.request(folder, &data);
        output.write_all(&header[..8])?;
        match frame {
            Ok(frame) => {
                output.write_all(&[if cache.hit { 2 } else { 1 }])?;
                output.write_all(b"KHP1")?;
                output.write_all(&frame.width().to_le_bytes())?;
                output.write_all(&frame.height().to_le_bytes())?;
                output.write_all(frame.as_raw())?;
                output.flush()?;
                cache.stages.report();
            }
            Err(_) => {
                output.write_all(&[0])?;
                output.flush()?;
            }
        }
    }
    Ok(Value::Null)
}
