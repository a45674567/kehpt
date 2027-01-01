//! A strict, seekable subset of Bloodshot v1. Fail on unsupported fields so
//! footage, effects or audio from richer projects can never disappear silently.
use super::*;
use image::ImageReader;
use rayon::prelude::*;
use std::{
    io::{BufReader, Seek, Write},
    process::Stdio,
};

impl Project {
    // A film can have hundreds of track IDs but only four overlapping shots.
    // Send compact timing data to the desktop, never paths or embedded media.
    pub(super) fn spans(&self) -> Vec<[u32; 3]> {
        let mut spans: Vec<_> = self
            .clips
            .iter()
            .map(|c| [c.at, c.at + c.duration, c.track])
            .collect();
        spans.sort_unstable();
        spans
    }

    pub(super) fn frames(&self) -> Result<u32> {
        dimensions(self.size)?;
        let fps = self.rate.parse::<u32>()?;
        ensure!(
            self.version == 1 && (1..=60).contains(&fps),
            "Expected Bloodshot v1 at 1–60 fps"
        );
        ensure!(
            (1..=1000).contains(&self.clips.len()) && self.media.len() <= 1000,
            "Choose 1 to 1,000 clips"
        );
        let mut end = 0;
        let mut ids = HashSet::new();
        let mut boundaries = vec![];
        for c in &self.clips {
            ensure!(
                !c.id.is_empty() && ids.insert(&c.id) && self.media.contains_key(&c.src),
                "Duplicate clip or missing media"
            );
            let last = c.at.checked_add(c.duration).context("Shot time overflow")?;
            ensure!(
                last <= fps * 3600 && c.duration > 0 && c.start == 0,
                "Use positive still lengths and a timeline up to one hour"
            );
            ensure!(
                matches!(c.fit.as_str(), "contain" | "cover"),
                "Use contain or cover"
            );
            for (name, keys) in &c.transform {
                let range = match name.as_str() {
                    "scale_x" | "scale_y" => 0.1..=10.,
                    "opacity" => 0.0..=1.,
                    "tx" | "ty" => -16384.0..=16384.,
                    _ => anyhow::bail!("Use Bloodshot for {name} transforms"),
                };
                ensure!(
                    !keys.is_empty()
                        && keys.windows(2).all(|p| p[0].at < p[1].at)
                        && keys.iter().all(|k| range.contains(&k.value)),
                    "Invalid {name} keyframes"
                );
            }
            boundaries.extend([(c.at, true, c.track), (last, false, c.track)]);
            end = end.max(last);
        }
        boundaries.sort_unstable();
        let mut tracks = HashSet::new();
        for (_, enter, track) in boundaries {
            if enter {
                ensure!(tracks.insert(track), "Clips overlap on the same track");
                ensure!(
                    tracks.len() <= 4,
                    "Use Bloodshot for more than four simultaneous layers"
                );
            } else {
                tracks.remove(&track);
            }
        }
        Ok(end)
    }
}

struct Timeline {
    root: PathBuf,
    data: Project,
    fps: u32,
    frames: u32,
    hashes: Option<BTreeMap<String, String>>,
    cache: BTreeMap<String, RgbImage>,
}

impl Timeline {
    fn open(path: &Path) -> Result<Self> {
        let mut film = Self::parse(path, &read_json(path, 8 << 20)?)?;
        film.data.clips.sort_by_key(|c| c.track);
        Ok(film)
    }

    // Keep the source order when applying edits to the original JSON array.
    fn parse(path: &Path, source: &Value) -> Result<Self> {
        let data = Project::deserialize(source).context(
            "Expected a Kehpt photo film. Choose the Bloodshot engine for advanced timelines",
        )?;
        let frames = data.frames()?;
        let root = absolute(path)?
            .parent()
            .context("Missing project folder")?
            .to_owned();
        let manifest = root.join("media.sha256.json");
        let hashes = if manifest.try_exists()? {
            Some(serde_json::from_value(read_json(&manifest, 1 << 20)?)?)
        } else {
            None
        };
        for name in data.media.values() {
            ensure!(
                Path::new(name).is_relative()
                    && !name.contains([':', '\\'])
                    && photo::ext(Path::new(name)) == "png",
                "Use project-relative PNGs"
            );
            let file = within(&root, &root.join(name))?;
            ensure!(file.is_file(), "Missing picture {name}");
        }
        Ok(Self {
            root,
            fps: data.rate.parse()?,
            data,
            frames,
            hashes,
            cache: BTreeMap::new(),
        })
    }

    fn load(&self, name: &str) -> Result<RgbImage> {
        let path = within(&self.root, &self.root.join(name))?;
        let mut file = fs::File::open(&path)?;
        ensure!(
            file.metadata()?.len() <= 128 << 20,
            "Oversized film picture"
        );
        if let Some(hashes) = &self.hashes {
            ensure!(
                hashes.get(name) == Some(&digest_reader(&mut file)?),
                "Picture changed since project creation: {name}"
            );
            file.rewind()?;
        }
        let mut reader = ImageReader::with_format(BufReader::new(file), ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(6144);
        limits.max_image_height = Some(6144);
        limits.max_alloc = Some(192 << 20);
        reader.limits(limits);
        let img = reader.decode()?;
        ensure!(
            img.color() == image::ColorType::Rgb8,
            "Use 8-bit RGB images or the Bloodshot engine"
        );
        Ok(img.into_rgb8())
    }

    fn revision(&self, source: &Value) -> Result<String> {
        let bytes = serde_json::to_vec(&(source, &self.hashes))?;
        digest_reader(bytes.as_slice())
    }

    fn report(&self, source: &Value) -> Result<Value> {
        Ok(
            json!({"film":"checked","frames":self.frames,"rate":self.data.rate,"size":self.data.size,"clips":self.data.clips.len(),"checksums":self.hashes.is_some(),"spans":self.data.spans(),"revision":self.revision(source)?}),
        )
    }

    // Stop at every entrance, exit and animated frame, including the final key.
    fn next_change(&self, n: u32, end: u32) -> u32 {
        let mut next = end;
        for clip in &self.data.clips {
            if clip.at > n {
                next = next.min(clip.at);
            } else if n < clip.at + clip.duration {
                if clip
                    .transform
                    .values()
                    .any(|keys| keys.last().is_some_and(|k| k.at > n - clip.at))
                {
                    return n + 1;
                }
                next = next.min(clip.at + clip.duration);
            }
        }
        next
    }

    fn frame(&mut self, n: u32) -> Result<RgbImage> {
        self.frame_at_size(n, self.data.size)
    }

    fn frame_at_size(&mut self, n: u32, [w, h]: [u32; 2]) -> Result<RgbImage> {
        ensure!(
            n < self.frames,
            "Choose a frame from 0 to {}",
            self.frames - 1
        );
        let mut out = RgbImage::new(w, h);
        let active = |c: &&Clip| c.at <= n && n < c.at + c.duration;
        self.cache
            .retain(|src, _| self.data.clips.iter().filter(active).any(|c| c.src == *src));
        for clip in self.data.clips.iter().filter(active) {
            if !self.cache.contains_key(&clip.src) {
                let picture = self.load(&self.data.media[&clip.src])?;
                self.cache.insert(clip.src.clone(), picture);
            }
            layer(
                &mut out,
                &self.cache[&clip.src],
                clip,
                n - clip.at,
                self.data.size,
            );
        }
        Ok(out)
    }
}

fn key(keys: &[Key], frame: u32) -> f64 {
    let i = keys.partition_point(|k| k.at <= frame);
    if i == 0 {
        return keys[0].value;
    }
    let a = &keys[i - 1];
    let Some(b) = keys.get(i) else { return a.value };
    a.value + (b.value - a.value) * f64::from(frame - a.at) / f64::from(b.at - a.at)
}

// Coordinates are sampled at pixel centres. Fixed-point channel weights keep
// the result independent of frame order, worker count and SIMD availability.
fn axis(dst: u32, src: u32, scale: f64, offset: f64) -> Vec<Option<(usize, usize, u32)>> {
    (0..dst)
        .map(|i| {
            let pos =
                (f64::from(i) + 0.5 - f64::from(dst) / 2. - offset) / scale + f64::from(src) / 2.;
            if pos < 0. || pos >= f64::from(src) {
                return None;
            }
            let x = (pos - 0.5).max(0.);
            let left = x as usize;
            Some((
                left,
                (left + 1).min(src as usize - 1),
                (x.fract() * 256.).round() as u32,
            ))
        })
        .collect()
}
fn layer(out: &mut RgbImage, src: &RgbImage, c: &Clip, at: u32, [cw, ch]: [u32; 2]) {
    let val =
        |name: &str, initial: f64| c.transform.get(name).map_or(initial, |keys| key(keys, at));
    let opacity = (val("opacity", 1.) * 256.).round() as u32;
    if opacity == 0 {
        return;
    }
    let (w, h) = out.dimensions();
    let (sw, sh) = src.dimensions();
    // Fit and translate in project pixels before sampling the draft canvas.
    let (dx, dy) = (f64::from(w) / f64::from(cw), f64::from(h) / f64::from(ch));
    let (x, y) = (f64::from(cw) / f64::from(sw), f64::from(ch) / f64::from(sh));
    let fit = if c.fit == "cover" { x.max(y) } else { x.min(y) };
    let xs = axis(w, sw, fit * val("scale_x", 1.) * dx, val("tx", 0.) * dx);
    let ys = axis(h, sh, fit * val("scale_y", 1.) * dy, val("ty", 0.) * dy);
    let stride = sw as usize * 3;
    let data = src.as_raw();
    out.par_chunks_mut(w as usize * 3)
        .zip(ys)
        .for_each(|(line, vertical)| {
            let Some((a, b, fy)) = vertical else { return };
            let above = &data[a * stride..][..stride];
            let below = &data[b * stride..][..stride];
            for (pixel, &horizontal) in line.as_chunks_mut::<3>().0.iter_mut().zip(&xs) {
                let Some((l, r, fx)) = horizontal else {
                    continue;
                };
                for (i, channel) in pixel.iter_mut().enumerate() {
                    let across = |row: &[u8]| {
                        u32::from(row[l * 3 + i]) * (256 - fx) + u32::from(row[r * 3 + i]) * fx
                    };
                    let value = (across(above) * (256 - fy) + across(below) * fy + 32768) >> 16;
                    *channel = ((value * opacity + u32::from(*channel) * (256 - opacity) + 128)
                        >> 8) as u8;
                }
            }
        });
}

pub(super) fn package(path: &Path, out: &Path, approval: crate::oml::Approval) -> Result<Value> {
    // Restrict handover to the layout written by film create. No folder scans,
    // unused media, external audio or timeline execution.
    ensure!(photo::ext(path) == "json", "Choose a native photo timeline");
    let manifest = path.with_file_name("media.sha256.json");
    for (file, limit) in [(path, 8 << 20), (manifest.as_path(), 1 << 20)] {
        ensure!(
            file.is_file() && !file.is_symlink() && file.metadata()?.len() <= limit,
            "Choose a native film with an intact timeline and checksum list"
        );
    }
    let project_hash = digest(path)?;
    let manifest_hash = digest(&manifest).context("Missing photo film checksums")?;
    let film = Timeline::open(path)?;
    let hashes = film
        .hashes
        .as_ref()
        .context("Missing photo film checksums")?;
    let used: HashSet<_> = film.data.clips.iter().map(|clip| &clip.src).collect();
    ensure!(
        hashes.len() == film.data.media.len()
            && used.len() == film.data.media.len()
            && (1..=used.len()).all(|i| film.data.media.get(&format!("photo{i}"))
                == Some(&format!("media/photo{i}.png"))),
        "Recreate the film to package only the pictures used by the timeline"
    );
    verify_media(&film)?;
    crate::oml::film(
        &absolute(path)?,
        out,
        project_hash,
        manifest_hash,
        hashes,
        approval,
    )
}

pub(super) fn report(path: &Path) -> Result<Value> {
    let source = read_json(path, 8 << 20)?;
    Timeline::parse(path, &source)?.report(&source)
}

pub(super) fn check(path: &Path) -> Result<Value> {
    let source = read_json(path, 8 << 20)?;
    let film = Timeline::parse(path, &source)?;
    verify_media(&film)?;
    film.report(&source)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    revision: String,
    shots: Vec<Shot>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    shot: usize,
    at: u32,
    duration: u32,
    track: u32,
}

fn apply_changes(path: &Path, changes: &Path) -> Result<(Timeline, Value, String)> {
    let mut source = read_json(path, 8 << 20)?;
    let film = Timeline::parse(path, &source)?;
    let edits: Changes = serde_json::from_value(read_json(changes, 256 << 10)?)?;
    ensure!(
        edits.revision == film.revision(&source)?,
        "Timeline or checksum list changed. Check the project again"
    );
    let clips = &film.data.clips;
    ensure!(
        (1..=clips.len()).contains(&edits.shots.len()),
        "Choose shots to edit"
    );
    // Resolve every number against the same chronological snapshot. Moves can
    // cross one another and two shots can swap tracks in a single revision.
    let mut order: Vec<_> = (0..clips.len()).collect();
    order.sort_unstable_by_key(|&i| (clips[i].at, clips[i].duration, clips[i].track));
    let mut seen = HashSet::new();
    for edit in edits.shots {
        ensure!(
            (1..=clips.len()).contains(&edit.shot) && seen.insert(edit.shot),
            "Unknown or repeated shot"
        );
        let clip = &mut source["clips"][order[edit.shot - 1]];
        clip["at"] = json!(edit.at);
        clip["duration"] = json!(edit.duration);
        clip["track"] = json!(edit.track);
    }
    let revised = Timeline::parse(path, &source)?;
    ensure!(
        revised.hashes == film.hashes,
        "Checksum list changed. Check the project again"
    );
    Ok((revised, source, edits.revision))
}

pub(super) fn revise(path: &Path, changes: &Path, output: &Path) -> Result<Value> {
    let (revised, source, revision) = apply_changes(path, changes)?;
    let out = destination(output)?;
    ensure!(
        out.parent() == Some(revised.root.as_path())
            && !out.try_exists()?
            && photo::ext(&out) == "json"
            && !out
                .file_name()
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case("media.sha256.json"),
        "Save a new JSON timeline beside the original"
    );
    let bytes = serde_json::to_vec_pretty(&source)?;
    ensure!(bytes.len() <= 8 << 20, "Revised timeline exceeds 8 MiB");
    verify_media(&revised)?;
    ensure!(
        report(path)?["revision"] == revision,
        "Timeline or checksum list changed. Check the project again"
    );
    let stage = stage(&out, &bytes)?;
    let mut result = report(stage.path())?;
    result["film"] = json!("revised");
    result["project"] = json!(out);
    cancelled()?;
    publish_new(stage.into_temp_path(), &out)?;
    Ok(result)
}

fn verify_media(film: &Timeline) -> Result<()> {
    for (i, name) in film.data.media.values().enumerate() {
        cancelled()?;
        film.load(name)?;
        transfer::progress("Verifying film pictures", i + 1, film.data.media.len(), 0);
    }
    Ok(())
}

fn save_png(image: &RgbImage, out: &Path) -> Result<String> {
    let mut temp = tempfile::NamedTempFile::new_in(out.parent().unwrap())?;
    image.write_to(temp.as_file_mut(), ImageFormat::Png)?;
    temp.as_file().sync_all()?;
    cancelled()?;
    let hash = digest(temp.path())?;
    publish_new(temp.into_temp_path(), out)?;
    Ok(hash)
}

pub(super) fn still(path: &Path, out: &Path, at: u32) -> Result<Value> {
    let mut film = Timeline::open(path)?;
    let hash = save_png(&film.frame(at)?, out)?;
    Ok(json!({"film":"still","frame":at,"frames":film.frames,"output":out,"sha256":hash}))
}

pub(super) fn sheet(path: &Path, out: &Path, count: u32) -> Result<Value> {
    let mut film = Timeline::open(path)?;
    let count = count.min(film.frames);
    let [w, h] = film.data.size;
    let edge = w.max(h);
    let tw = (w * 320 / edge).max(1);
    let th = (h * 320 / edge).max(1);
    let cols = count.min(if w > h { 3 } else { 4 });
    let mut grid = RgbImage::new((tw + 4) * cols, (th + 4) * count.div_ceil(cols));
    let mut samples = vec![];
    for i in 0..count {
        cancelled()?;
        let at = i * (film.frames - 1) / (count - 1).max(1);
        let picture = film.frame(at)?;
        let tile = image::imageops::resize(&picture, tw, th, image::imageops::FilterType::Triangle);
        let x = (i % cols) * (tw + 4) + 2;
        let y = (i / cols) * (th + 4) + 2;
        image::imageops::replace(&mut grid, &tile, x.into(), y.into());
        samples.push(at);
        transfer::progress("Sampling film frames", (i + 1) as usize, count as usize, 0);
    }
    let hash = save_png(&grid, out)?;
    Ok(
        json!({"film":"sheet","samples":samples,"cols":cols,"frames":film.frames,"output":out,"sha256":hash}),
    )
}

pub(super) fn stream(
    path: &Path,
    mut from: u32,
    end: u32,
    frames: u32,
    changes: Option<&Path>,
    mut out: impl Write,
) -> Result<()> {
    use kehpt_render::playback::{Picture, EDGE};
    let mut film = if let Some(changes) = changes {
        let (mut draft, _, _) = apply_changes(path, changes)?;
        draft.data.clips.sort_by_key(|c| c.track);
        draft
    } else {
        Timeline::open(path)?
    };
    ensure!(
        frames == film.frames && from < end && end <= frames,
        "Check the project again before playback"
    );
    let [w, h] = film.data.size;
    let edge = w.max(h).max(EDGE);
    let size = [w, h].map(|v| ((v * EDGE + edge / 2) / edge).max(1));
    while from < end {
        cancelled()?;
        let until = film.next_change(from, end);
        Picture {
            size,
            fps: film.fps,
            until,
            rgb: film.frame_at_size(from, size)?.into_raw(),
        }
        .write(&mut out)?;
        from = until;
    }
    Ok(())
}

pub(super) fn movie(
    path: &Path,
    out: &Path,
    codec: Codec,
    from: u32,
    to: Option<u32>,
    audio: Option<PathBuf>,
) -> Result<Value> {
    let mut film = Timeline::open(path)?;
    let end = to.unwrap_or(film.frames);
    ensure!(
        from < end && end <= film.frames,
        "Use a non-empty frame range within the film"
    );
    let [w, h] = film.data.size;
    let tmp = tempfile::Builder::new()
        .suffix(&format!(".{}", codec.extension()))
        .tempfile_in(out.parent().unwrap())?
        .into_temp_path();
    let mut cmd = crate::video::ffmpeg()?;
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-video_size",
        &format!("{w}x{h}"),
        "-framerate",
        &film.data.rate,
        "-i",
        "pipe:0",
    ]);
    if let Some(sound) = audio {
        ensure!(
            sound.is_file() && !sound.is_symlink(),
            "Choose a local audio file"
        );
        // Trim and pad to the frame clock. FFmpeg's -shortest can keep buffered
        // audio packets beyond the last frame on short exports.
        let fps = u64::from(film.fps);
        let samples = (u64::from(end - from) * 48000 + fps / 2) / fps;
        let seek = f64::from(from) / f64::from(film.fps);
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "wav,flac,mp3,aiff",
            "-ss",
            &seek.to_string(),
            "-i",
        ])
        .arg(absolute(&sound)?)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-af",
            &format!("aresample=48000,asetpts=N/SR/TB,apad=whole_len={samples},atrim=end_sample={samples}"),
            "-c:a",
            if matches!(codec, Codec::Prores) {
                "pcm_s16le"
            } else {
                "aac"
            },
        ]);
    } else {
        cmd.arg("-an");
    }
    match codec {
        Codec::H264 => cmd.args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]),
        Codec::Hevc => cmd.args([
            "-c:v",
            "libx265",
            "-tag:v",
            "hvc1",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ]),
        Codec::Prores => cmd.args([
            "-c:v",
            "prores_ks",
            "-profile:v",
            "3",
            "-pix_fmt",
            "yuv422p10le",
        ]),
    };
    let mut child = cmd
        .args(["-map_metadata", "-1", "-threads", "4"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .context("Install FFmpeg or select it in Film")?;
    let job = (|| -> Result<()> {
        let mut pipe = child.stdin.take().context("Missing video input")?;
        let mut at = from;
        while at < end {
            cancelled()?;
            let picture = film.frame(at)?;
            let until = film.next_change(at, end);
            for n in at..until {
                cancelled()?;
                pipe.write_all(picture.as_raw()).context(
                    "FFmpeg stopped. Check audio format, encoder support and disk space",
                )?;
                transfer::progress(
                    "Encoding film",
                    (n - from + 1) as usize,
                    (end - from) as usize,
                    0,
                );
            }
            at = until;
        }
        Ok(())
    })();
    if job.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    job?;
    ensure!(
        status.success() && tmp.metadata()?.len() > 0,
        "FFmpeg failed. Check the codec, recording and free space"
    );
    cancelled()?;
    let hash = digest(&tmp)?;
    publish_new(tmp, out)?;
    Ok(
        json!({"film":"rendered","frames":end-from,"rate":film.data.rate,"size":[w,h],"output":out,"sha256":hash}),
    )
}
