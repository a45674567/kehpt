//! One in-memory base per desktop preview session. The worker has no edit,
//! export or project-management commands. It accepts bounded JSON requests
//! and returns the same RGB frames as project detail, with a request ID.
use super::*;
use crate::preview_time::Stages;
use image::RgbImage;
use std::io::BufRead;

pub(super) enum Base {
    Linear(linear::Base),
    Display(RgbImage),
}

impl Base {
    fn reduced(&self, edge: u32) -> Option<Self> {
        match self {
            Self::Linear(rgb) => rgb.draft(edge).map(Self::Linear),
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
        on_miss: impl FnOnce() -> Result<()>,
    ) -> Result<Self> {
        if let Some(linear) = &recipe.linear {
            return Ok(Self::Linear(
                linear.load_timed(path, edge, stages, on_miss)?,
            ));
        }
        Ok(Self::Display(match edge {
            Some(n) => image::load_from_memory_with_format(
                &photo::timed_preview(path, n, stages, on_miss)?,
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
    camera_request: Option<u64>,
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
            // Do not reveal cropped or retouched content in an unedited
            // placeholder. Masks and negatives also need the real pipeline.
            let camera = self.camera_request.filter(|_| {
                recipe.crop.is_none()
                    && recipe.rotation == Default::default()
                    && recipe.distortion.amount() == 0
                    && recipe.spots.is_empty()
                    && recipe.masks.is_empty()
            });
            let base = Base::load(recipe, path, Some(key.edge), &mut self.stages, || {
                if let Some(id) = camera {
                    if let Some(rgb) = photo::camera_preview(path) {
                        ensure!(
                            stamp(path)? == key.stamp && preview_identity(path)? == key.identity,
                            "Original changed during camera preview"
                        );
                        write_frame(&mut std::io::stdout().lock(), id, 3, &rgb)?;
                    }
                }
                Ok(())
            })?;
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
            Base::Linear(source) => recipe.apply_linear(&source.pixels),
            Base::Display(source) => source.clone(),
        })
    }

    fn request(&mut self, folder: &Path, id: u64, data: &[u8]) -> Result<RgbImage> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            edge: u32,
            row: Value,
            #[serde(default)]
            interactive: bool,
            #[serde(default)]
            camera_preview: bool,
        }
        let Request {
            edge,
            row,
            interactive,
            camera_preview,
        } = serde_json::from_slice(data)?;
        ensure!((64..=1600).contains(&edge), "Invalid preview size");
        ensure!(
            !interactive || matches!(edge, 768 | 800 | 1536),
            "Invalid drag preview size"
        );
        self.interactive = interactive;
        self.camera_request = (camera_preview && edge == 1600 && !interactive).then_some(id);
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

fn write_frame(output: &mut impl Write, id: u64, status: u8, frame: &RgbImage) -> Result<()> {
    output.write_all(&id.to_le_bytes())?;
    output.write_all(&[status])?;
    output.write_all(b"KHP1")?;
    output.write_all(&frame.width().to_le_bytes())?;
    output.write_all(&frame.height().to_le_bytes())?;
    output.write_all(frame.as_raw())?;
    output.flush()?;
    Ok(())
}

// A length prefix makes short reads and oversized requests fatal rather
// than treating part of an edit as another request. Status 0 is a rejected
// edit, 1 a new base, 2 a resident hit. Only opted-in requests may also
// receive a single provisional status 3 before the terminal reply.
pub(super) fn run(folder: &Path) -> Result<Value> {
    let mut input = std::io::stdin().lock();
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
        let id = u64::from_le_bytes(header[..8].try_into().unwrap());
        if trace {
            cache.stages = Stages::start(id);
        }
        let frame = cache.request(folder, id, &data);
        let mut output = std::io::stdout().lock();
        match frame {
            Ok(frame) => {
                write_frame(&mut output, id, if cache.hit { 2 } else { 1 }, &frame)?;
                cache.stages.report();
            }
            Err(_) => {
                output.write_all(&header[..8])?;
                output.write_all(&[0])?;
                output.flush()?;
            }
        }
    }
    Ok(Value::Null)
}
