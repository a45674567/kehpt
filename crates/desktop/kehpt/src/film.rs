//! Bloodshot project v1 interchange. Project creation and frame previews are
//! local Rust operations. Only explicitly requested advanced jobs run Bloodshot.
mod bridge;
mod render;
use crate::{edit, photo, retouch, storage::*, transfer};
use anyhow::{ensure, Context, Result};
use image::{ImageFormat, RgbImage};
use kehpt_render::frame_rate::FrameRate;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(clap::Args)]
pub struct Options {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Develop keepers into a portable photo timeline in a new folder.
    Create(Create),
    /// Package a checked native photo film and its pictures for OML restore.
    Package {
        project: PathBuf,
        output: PathBuf,
        #[command(flatten)]
        approval: crate::oml::Approval,
    },
    /// Use the installed Bloodshot CLI to cut trusted media in argument order.
    Assemble {
        project: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        timing: Timing,
    },
    /// Save shot timing and track changes as a new photo timeline beside the original.
    Revise {
        project: PathBuf,
        changes: PathBuf,
        output: PathBuf,
    },
    /// Apply trusted Bloodshot edit operations to a new sibling project.
    Apply {
        project: PathBuf,
        operations: PathBuf,
        output: PathBuf,
    },
    /// Inspect an advanced project's active layers at a frame with Bloodshot.
    Inspect {
        project: PathBuf,
        #[arg(long, default_value_t = 0)]
        at: u32,
    },
    /// Check a timeline and its sources without writing output.
    Check {
        project: PathBuf,
        /// Delegate a trusted advanced project to the installed Bloodshot CLI.
        #[arg(long)]
        bloodshot: bool,
    },
    /// Render a single zero-based frame to a new PNG.
    Still {
        project: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        at: u32,
        #[arg(long)]
        bloodshot: bool,
    },
    /// Sample the photo film at even intervals into a PNG contact sheet.
    Sheet {
        project: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 12, value_parser=clap::value_parser!(u32).range(1..=24))]
        count: u32,
    },
    #[command(hide = true)]
    Stream {
        project: PathBuf,
        from: u32,
        end: u32,
        frames: u32,
        #[arg(long)]
        changes: Option<PathBuf>,
    },
    /// Encode a movie. The optional end frame is exclusive.
    Render {
        project: PathBuf,
        output: PathBuf,
        #[arg(long, value_enum, default_value = "h264")]
        codec: Codec,
        #[arg(long, default_value_t = 0)]
        from: u32,
        #[arg(long)]
        to: Option<u32>,
        /// A local recording, starting at frame zero of the full timeline.
        #[arg(long, conflicts_with = "bloodshot")]
        audio: Option<PathBuf>,
        #[arg(long)]
        bloodshot: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Codec {
    H264,
    Hevc,
    Prores,
}
impl Codec {
    fn extension(self) -> &'static str {
        match self {
            Self::Prores => "mov",
            _ => "mp4",
        }
    }
}

#[derive(clap::Args)]
struct Timing {
    /// Even width and height, e.g. 1080x1920.
    #[arg(long, default_value = "1920x1080")]
    size: String,
    /// Whole fps (1–60), or 23.976, 29.97, 47.952 or 59.94. Exact /1001 rates also work.
    #[arg(long, default_value = "24")]
    fps: FrameRate,
    #[arg(long, default_value_t = 3, value_parser=clap::value_parser!(u32).range(1..=60))]
    seconds: u32,
}
impl Timing {
    fn boundary(&self, shots: u32) -> u32 {
        self.fps.nearest_frame(self.seconds * shots)
    }
    fn dimensions(&self) -> Result<[u32; 2]> {
        let (w, h) = self.size.split_once('x').context("Use WIDTHxHEIGHT")?;
        dimensions([w.parse()?, h.parse()?])
    }
}

#[derive(clap::Args)]
struct Create {
    shoot: PathBuf,
    destination: PathBuf,
    #[command(flatten)]
    timing: Timing,
    #[arg(long, default_value_t=0, value_parser=clap::value_parser!(u8).range(0..=5))]
    min_stars: u8,
    /// Optional ordered keeper IDs, e.g. --order 8,2,19.
    #[arg(long, value_delimiter = ',')]
    order: Vec<i64>,
    /// Overlap adjacent pictures by this many frames.
    #[arg(long, default_value_t = 0)]
    dissolve: u32,
    /// Animate a centered push-in by this percentage.
    #[arg(long, default_value_t=0, value_parser=clap::value_parser!(u8).range(0..=50))]
    zoom: u8,
    /// Fill the canvas by cropping the edges.
    #[arg(long)]
    cover: bool,
    /// Ignore saved Develop settings.
    #[arg(long)]
    originals: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    version: u32,
    size: [u32; 2],
    rate: String,
    media: BTreeMap<String, String>,
    clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    markers: BTreeMap<String, u32>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    id: String,
    src: String,
    track: u32,
    at: u32,
    #[serde(rename = "in")]
    start: u32,
    duration: u32,
    #[serde(default = "contain")]
    fit: String,
    #[serde(default)]
    transform: BTreeMap<String, Vec<Key>>,
}
fn contain() -> String {
    "contain".into()
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Key {
    at: u32,
    value: f64,
}

fn dimensions(size: [u32; 2]) -> Result<[u32; 2]> {
    ensure!(
        size.iter().all(|d| (16..=4096).contains(d) && d % 2 == 0)
            && size[0] * size[1] <= 4096 * 2160,
        "Use even dimensions between 16 and 4096, up to 4096 × 2160 pixels"
    );
    Ok(size)
}

fn cancelled() -> Result<()> {
    if transfer::stop_token()() {
        return Err(transfer::stopped(
            "Film job stopped. Your originals are unchanged.",
        ));
    }
    Ok(())
}

fn plate(
    dir: &Path,
    db: &rusqlite::Connection,
    id: i64,
    edge: u32,
    originals: bool,
) -> Result<RgbImage> {
    let path = edit::original(dir, db, id)?;
    let hash = digest(&path)?;
    crate::recovery::check(db, id, &path, &hash)?;
    let mut picture = photo::resize(photo::decode(&path)?, edge);
    ensure!(digest(&path)? == hash, "Photo changed during development");
    if !originals {
        let saved = meta(db, &edit::key(id))?;
        if !saved.is_null() {
            ensure!(saved["sha256"] == hash, "Photo {id} changed since editing");
            retouch::apply(&mut picture, &retouch::read(&saved)?);
            retouch::backdrop::apply(&mut picture, retouch::backdrop::read(&saved)?, false)?;
            retouch::gradient::apply(&mut picture, &retouch::gradient::read(&saved)?, None)?;
            edit::render(&mut picture, &saved["settings"], None)?;
        }
    }
    Ok(picture)
}

fn create(args: Create) -> Result<Value> {
    let size = args.timing.dimensions()?;
    ensure!(
        args.dissolve <= args.timing.fps.whole_frames(args.timing.seconds) / 2,
        "Dissolve cannot exceed half a shot"
    );
    let dir = root(&args.shoot)?;
    let out = destination(&args.destination)?;
    ensure!(
        !out.starts_with(&dir) && !out.try_exists()?,
        "Choose a new film folder outside the shoot"
    );
    let db = db(&dir, false, false)?;
    let mut rows = selections(&db)?;
    rows.retain(|r| int(&r["selected"]) != 0 && int(&r["star"]) >= i64::from(args.min_stars));
    rows.sort_by(|a, b| {
        number(&a["capture_ts"])
            .total_cmp(&number(&b["capture_ts"]))
            .then_with(|| int(&a["id"]).cmp(&int(&b["id"])))
    });
    let ids: Vec<_> = rows.iter().map(|r| int(&r["id"])).collect();
    let picks = if args.order.is_empty() {
        ids
    } else {
        let eligible: HashSet<_> = ids.into_iter().collect();
        ensure!(
            args.order.iter().all(|id| eligible.contains(id)),
            "Order contains a missing or ineligible keeper"
        );
        args.order
    };
    ensure!(
        (1..=1000).contains(&picks.len()),
        "Choose 1 to 1,000 eligible keepers"
    );
    let count = picks.len() as u32;
    let length = args.timing.boundary(count) - (count - 1) * args.dissolve;
    let limit = args.timing.fps.limit();
    ensure!(
        length <= limit || args.timing.seconds * count == 3600,
        "Choose fewer pictures or shorter shots to fit within one hour"
    );
    let parent = out.parent().context("Missing destination folder")?;
    fs::create_dir_all(parent)?;
    let job = tempfile::tempdir_in(parent)?;
    let media = job.path().join("media");
    fs::create_dir(&media)?;
    let mut project = Project {
        version: 1,
        size,
        rate: args.timing.fps.to_string(),
        media: BTreeMap::new(),
        clips: vec![],
        markers: BTreeMap::new(),
    };
    let mut hashes = BTreeMap::new();
    for (i, &id) in picks.iter().enumerate() {
        cancelled()?;
        let start = args.timing.boundary(i as u32);
        let at = start - i as u32 * args.dissolve;
        // An exact hour can round one frame beyond the project limit.
        let duration = (args.timing.boundary(i as u32 + 1) - start).min(limit - at);
        let src = format!("photo{}", i + 1);
        let file = format!("media/{src}.png");
        let path = job.path().join(&file);
        let edge = (size[0].max(size[1]) * (100 + u32::from(args.zoom))).div_ceil(100);
        let image = plate(&dir, &db, id, edge, args.originals)?;
        image.save_with_format(&path, ImageFormat::Png)?;
        hashes.insert(file.clone(), digest(&path)?);
        project.media.insert(src.clone(), file);
        let mut transform = BTreeMap::new();
        if args.zoom > 0 && duration > 1 {
            let keys = vec![
                Key { at: 0, value: 1. },
                Key {
                    at: duration - 1,
                    value: 1. + f64::from(args.zoom) / 100.,
                },
            ];
            transform.insert("scale_x".into(), keys.clone());
            transform.insert("scale_y".into(), keys);
        }
        if i > 0 && args.dissolve > 0 {
            transform.insert(
                "opacity".into(),
                vec![
                    Key { at: 0, value: 0. },
                    Key {
                        at: args.dissolve,
                        value: 1.,
                    },
                ],
            );
        }
        project.clips.push(Clip {
            id: format!("clip{}", i + 1),
            src,
            track: if args.dissolve == 0 { 0 } else { i as u32 },
            at,
            start: 0,
            duration,
            fit: if args.cover {
                "cover".into()
            } else {
                contain()
            },
            transform,
        });
        transfer::progress("Developing film stills", i + 1, picks.len(), 0);
    }
    project.frames()?;
    write_json(&job.path().join("film.json"), &json!(project), false)?;
    write_json(&job.path().join("media.sha256.json"), &json!(hashes), false)?;
    let mut report = render::report(&job.path().join("film.json"))?;
    report["film"] = json!("created");
    report["project"] = json!(out.join("film.json"));
    cancelled()?;
    // Reserve the destination exclusively. Publish the timeline last.
    fs::create_dir(&out)?;
    for name in ["media", "media.sha256.json", "film.json"] {
        fs::rename(job.path().join(name), out.join(name))?;
    }
    Ok(report)
}

fn target(path: &Path, ext: &str) -> Result<PathBuf> {
    ensure!(!path.try_exists()?, "Choose a new .{ext} file");
    let out = destination(path)?;
    ensure!(photo::ext(&out) == ext, "Choose a new .{ext} file");
    fs::create_dir_all(out.parent().context("Missing output folder")?)?;
    Ok(out)
}

pub fn run(args: Options) -> Result<Value> {
    match args.action {
        Action::Create(c) => create(c),
        Action::Package {
            project,
            output,
            approval,
        } => render::package(&project, &output, approval),
        Action::Assemble {
            project,
            inputs,
            timing,
        } => bridge::assemble(&project, &inputs, timing),
        Action::Revise {
            project,
            changes,
            output,
        } => render::revise(&project, &changes, &output),
        Action::Apply {
            project,
            operations,
            output,
        } => bridge::apply(&project, &operations, &output),
        Action::Inspect { project, at } => bridge::inspect(&project, at),
        Action::Check { project, bloodshot } => {
            if bloodshot {
                bridge::check(&project)
            } else {
                render::check(&project)
            }
        }
        Action::Still {
            project,
            output,
            at,
            bloodshot,
        } => {
            let out = target(&output, "png")?;
            if bloodshot {
                bridge::output(&project, &out, None, at, None)
            } else {
                render::still(&project, &out, at)
            }
        }
        Action::Sheet {
            project,
            output,
            count,
        } => render::sheet(&project, &target(&output, "png")?, count),
        Action::Stream {
            project,
            from,
            end,
            frames,
            changes,
        } => {
            use std::io::{stdout, IsTerminal};
            ensure!(!stdout().is_terminal(), "Pipe film previews to the desktop");
            render::stream(
                &project,
                from,
                end,
                frames,
                changes.as_deref(),
                stdout().lock(),
            )?;
            Ok(Value::Null)
        }
        Action::Render {
            project,
            output,
            codec,
            from,
            to,
            audio,
            bloodshot,
        } => {
            let out = target(&output, codec.extension())?;
            if bloodshot {
                bridge::output(&project, &out, Some(codec), from, to)
            } else {
                render::movie(&project, &out, codec, from, to, audio)
            }
        }
    }
}
