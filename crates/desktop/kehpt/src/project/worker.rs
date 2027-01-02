//! One in-memory base per desktop preview session. The worker has no edit,
//! export or project-management commands. It accepts bounded JSON requests
//! and returns the same RGB frames as project detail, with a request ID.
#[cfg(target_os = "linux")]
mod shared;
use super::*;
use crate::preview_time::Stages;
use image::RgbImage;
use std::io::BufRead;

pub(super) enum Base {
    Linear(linear::Base),
    Display(RgbImage),
}

impl Recipe {
    // A JPEG round trip can move a pixel across a narrow selection boundary.
    // The linear path already keeps the uncompressed pixels.
    fn needs_point_pixels(&self) -> bool {
        self.linear.is_none() && self.masks.iter().any(gradient::Gradient::has_point_colour)
    }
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
            Some(n) if recipe.needs_point_pixels() => photo::preview_rgb(path, n, stages, on_miss)?,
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
    point_pixels: bool,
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
    uploaded: Option<u64>,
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

enum Reply {
    Frame(RgbImage),
    Upload(image::Rgb32FImage),
    Reuse,
}

impl Resident {
    pub(super) fn render(
        &mut self,
        recipe: &mut Recipe,
        path: &Path,
        edge: u32,
    ) -> Result<RgbImage> {
        Ok(match self.prepare(recipe, path, edge)? {
            Base::Linear(source) => {
                let (image, count) = recipe.apply_linear(&source.pixels);
                self.stages.vector_pixels = count;
                image
            }
            Base::Display(source) => source.clone(),
        })
    }

    fn prepare(&mut self, recipe: &Recipe, path: &Path, edge: u32) -> Result<&Base> {
        let key = Key {
            path: path.to_owned(),
            stamp: stamp(path)?,
            identity: preview_identity(path)?,
            edge: if self.interactive { 1600 } else { edge },
            point_pixels: recipe.needs_point_pixels(),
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
            self.uploaded = None;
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
                        write_frame(&mut std::io::stdout().lock(), id, 3, &rgb, false)?;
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
        Ok(base)
    }

    fn request(&mut self, folder: &Path, id: u64, data: &[u8]) -> Result<Reply> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            edge: u32,
            row: Value,
            #[serde(default)]
            interactive: bool,
            #[serde(default)]
            camera_preview: bool,
            gpu_base: Option<u64>,
        }
        let Request {
            edge,
            row,
            interactive,
            camera_preview,
            gpu_base,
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
            None => local_original(folder, &row)?,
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
        let reply = if let Some(upload) = gpu_base {
            // Acknowledgements authorize exactly one unmodified linear base,
            // never a cached display image. Recheck path, source identity and stamp on
            // every request, including drags that transfer no pixel data.
            let values = &row["settings"];
            ensure!(
                interactive
                    && edge == 800
                    && id != 0
                    && row["stamp"].is_array()
                    && cfg!(target_endian = "little")
                    && values["linear"].as_object().is_some_and(|map| map
                        .keys()
                        .all(|k| matches!(k.as_str(), "warmth" | "tint" | "gains" | "rolloff")))
                    && values.as_object().is_some_and(|map| map.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "linear" | "exposure" | "enable_mixer" | "vibrance"
                        ) || kehpt_render::colour::mixer_slot(k).is_some()
                    })),
                "Unsupported GPU preview"
            );
            let recipe = settings(values)?;
            self.prepare(&recipe, &path, edge)?;
            if self.uploaded == Some(upload) {
                Reply::Reuse
            } else {
                let base = match &self.reduced {
                    Some((800, Some(base))) => base,
                    _ => &self.entry.as_ref().unwrap().1,
                };
                let Base::Linear(linear) = base else {
                    anyhow::bail!("Expected linear base")
                };
                let (w, h) = linear.pixels.dimensions();
                ensure!(w.max(h) <= 800 && w.min(h) > 0, "Invalid GPU preview size");
                self.uploaded = Some(id);
                Reply::Upload(linear.pixels.clone())
            }
        } else {
            Reply::Frame(
                render_pixels(
                    folder,
                    &row,
                    Some(edge),
                    None,
                    None,
                    RenderSource::Worker(self, &path),
                )?
                .0,
            )
        };
        ensure!(
            stamp(&path)? == before && preview_identity(&path)? == identity,
            "Original changed during render"
        );
        self.stages.adjust_us = self.stages.lap();
        Ok(reply)
    }
}

fn write_frame(
    output: &mut impl Write,
    id: u64,
    status: u8,
    frame: &RgbImage,
    in_slot: bool,
) -> Result<()> {
    output.write_all(&id.to_le_bytes())?;
    output.write_all(&[status])?;
    output.write_all(if in_slot { b"KHM1" } else { b"KHP1" })?;
    output.write_all(&frame.width().to_le_bytes())?;
    output.write_all(&frame.height().to_le_bytes())?;
    if !in_slot {
        output.write_all(frame.as_raw())?;
    }
    output.flush()?;
    Ok(())
}

// A length prefix makes short reads and oversized requests fatal rather
// than treating part of an edit as another request. Status 0 is a rejected
// edit, 1 a new base, 2 a resident hit. Only opted-in requests may also
// receive a single provisional status 3 before the terminal reply.
// For opt-in GPU drafts, status 4 carries a KHL1 linear RGB32F image and
// status 5 confirms the caller still holds the matching verified base.
pub(super) fn run(folder: &Path) -> Result<Value> {
    #[cfg(target_os = "linux")]
    let mut slot = if std::env::var_os("KEHPT_PREVIEW_CHANNEL_V1").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        shared::offer().ok()
    } else {
        None
    };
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
            Ok(reply) => {
                match reply {
                    Reply::Frame(frame) => {
                        // A failed slot write leaves the control pipe intact.
                        // Send this and all following frames inline instead.
                        #[cfg(target_os = "linux")]
                        let in_slot = {
                            if slot
                                .as_ref()
                                .is_some_and(|file| shared::publish(file, id, &frame).is_err())
                            {
                                slot = None;
                            }
                            slot.is_some()
                        };
                        #[cfg(not(target_os = "linux"))]
                        let in_slot = false;
                        write_frame(
                            &mut output,
                            id,
                            if cache.hit { 2 } else { 1 },
                            &frame,
                            in_slot,
                        )?
                    }
                    Reply::Upload(pixels) => {
                        output.write_all(&header[..8])?;
                        output.write_all(b"\x04KHL1")?;
                        output.write_all(&pixels.width().to_le_bytes())?;
                        output.write_all(&pixels.height().to_le_bytes())?;
                        output.write_all(bytemuck::cast_slice(pixels.as_raw()))?;
                        output.flush()?;
                    }
                    Reply::Reuse => {
                        output.write_all(&header[..8])?;
                        output.write_all(&[5])?;
                        output.flush()?;
                    }
                }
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
