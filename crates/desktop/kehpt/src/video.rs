//! Local SDR review copies. External tools run in an isolated directory,
//! with fixed filter names and no shell or user-provided filter expressions.
mod gyro;
use crate::{lut, photo::ext, storage::*};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::PathBuf, process::Command};

// A desktop file picker can supply an exact program path for this session
// without adding an arbitrary folder of executables to the search path.
fn tool(key: &str, default: &str) -> Result<Command> {
    let Some(value) = std::env::var_os(key) else {
        return Ok(Command::new(default));
    };
    let path = PathBuf::from(value);
    ensure!(
        path.is_absolute() && path.is_file(),
        "Choose a trusted absolute path for {default}"
    );
    Ok(Command::new(path))
}
pub fn ffmpeg() -> Result<Command> {
    tool("KEHPT_FFMPEG", "ffmpeg")
}
pub fn ffprobe() -> Result<Command> {
    tool("KEHPT_FFPROBE", "ffprobe")
}

#[derive(clap::Args)]
pub struct Video {
    source: PathBuf,
    dest: PathBuf,
    /// Two-pass motion correction using FFmpeg's libvidstab filters
    #[arg(long)]
    stabilize: bool,
    /// Correct roll using a synced Gyroflow GCSV log from this camera
    #[arg(long, conflicts_with = "stabilize")]
    gyro: Option<PathBuf>,
    /// Also correct pitch and yaw. Supply the clip's horizontal field of view in degrees.
    #[arg(long, requires = "gyro", value_parser = gyro::field_of_view)]
    gyro_hfov: Option<f64>,
    /// Rectify and stabilise with a matching Gyroflow OpenCV fisheye or standard profile
    #[arg(long, requires = "gyro", conflicts_with = "gyro_hfov")]
    gyro_lens: Option<PathBuf>,
    /// Elapsed milliseconds in the gyro log at the first video frame
    #[arg(long, requires = "gyro")]
    gyro_offset_ms: Option<u32>,
    /// Match roll in the first frames to the first two seconds of possible log offsets
    #[arg(long, requires = "gyro", conflicts_with = "gyro_offset_ms")]
    gyro_auto_sync: bool,
    /// Match the beginning, middle and end to compensate for linear clock drift
    #[arg(long, requires = "gyro_auto_sync")]
    gyro_auto_drift: bool,
    /// Change in log offset by the last frame, in ms (positive if logger runs fast)
    #[arg(long, requires = "gyro", conflicts_with = "gyro_auto_sync", allow_negative_numbers = true, value_parser = clap::value_parser!(i32).range(-1000..=1000))]
    gyro_drift_ms: Option<i32>,
    #[command(flatten)]
    grade: lut::LutArgs,
}

fn run(command: &mut Command, step: &str) -> Result<Vec<u8>> {
    let result = command
        .output()
        .with_context(|| format!("{step} requires FFmpeg and FFprobe on PATH"))?;
    ensure!(
        result.status.success(),
        "{step} failed. Check FFmpeg codec and filter support. {}",
        String::from_utf8_lossy(&result.stderr)
            .chars()
            .take(600)
            .collect::<String>()
    );
    Ok(result.stdout)
}
const FORMATS: &str = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpeg,mpegts,mxf,dv";
fn inspect(path: &std::path::Path) -> Result<Value> {
    let raw=crate::bounded::output(ffprobe()?.args(["-v","error","-protocol_whitelist","file","-format_whitelist",FORMATS,
        "-show_entries","stream=codec_type,codec_name,width,height,color_transfer,field_order,duration:stream_disposition=attached_pic:format=duration","-of","json"]).arg(path),512*1024,"ffprobe","Cannot inspect this clip. Check the container and codec.")?;
    let data: Value = serde_json::from_slice(&raw)?;
    let streams = data["streams"].as_array().context("No media streams")?;
    let video = streams
        .iter()
        .find(|v| v["codec_type"] == "video" && v["disposition"]["attached_pic"] != 1)
        .context("No video stream")?;
    ensure!(
        !matches!(text(&video["color_transfer"]), "smpte2084" | "arib-std-b67"),
        "Use an SDR source. HDR tone mapping is unsupported."
    );
    let width = int(&video["width"]);
    let height = int(&video["height"]);
    ensure!(
        (2..=8192).contains(&width) && (2..=8192).contains(&height),
        "Unsupported video dimensions"
    );
    let audio = streams.iter().any(|v| v["codec_type"] == "audio");
    // DV can signal field order only on decoded frames. Let bwdif inspect
    // each frame in that case. It passes progressive frames through.
    let interlaced = match text(&video["field_order"]) {
        "tt" | "bb" | "tb" | "bt" => true,
        "progressive" => false,
        _ => video["codec_name"] == "dvvideo",
    };
    Ok(
        json!({"interlaced":interlaced,"width":width,"height":height,"audio":audio,
               "codec":video["codec_name"],"duration":text(&data["format"]["duration"]).parse::<f64>().ok(),
               "picture_duration":text(&video["duration"]).parse::<f64>().ok()}),
    )
}

pub fn supported(ext: &str) -> bool {
    matches!(
        ext,
        "mp4"
            | "webm"
            | "mov"
            | "avi"
            | "mkv"
            | "mxf"
            | "m4v"
            | "mpg"
            | "mpeg"
            | "mts"
            | "m2ts"
            | "m2t"
            | "dv"
    )
}

pub const WINDOW: u64 = 20;

// Keep the source frame cadence. Only enable field processing when the
// decoder flags an interlaced frame, before scaling or motion analysis.
const DEINTERLACE: &str = "bwdif=mode=send_frame:parity=auto:deint=interlaced";
fn video_filter(info: &Value, filter: &str) -> String {
    if info["interlaced"] == true {
        format!("{DEINTERLACE},{filter}")
    } else {
        filter.to_owned()
    }
}

/// Create a short, seekable SDR preview in memory. No permanent proxy or
/// temporary file is written, even when the desktop session ends mid-encode.
pub fn review(asset: &Value, start: u64) -> Result<crate::web::Reply> {
    let path = crate::library::source(asset)?;
    ensure!(supported(&ext(&path)), "Choose a local video file");
    let info = inspect(&path)?;
    // Audio padding can extend beyond the final frame in camera streams.
    let length = info["picture_duration"]
        .as_f64()
        .filter(|d| d.is_finite() && *d > 0.)
        .or_else(|| info["duration"].as_f64())
        .filter(|d| d.is_finite() && *d > 0.)
        .context("The clip duration is unavailable")?;
    ensure!(
        (start as f64) < length,
        "Start time is past the end of the clip"
    );
    let mut cmd = ffmpeg()?;
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        FORMATS,
        "-threads",
        "2",
    ]);
    if matches!(ext(&path).as_str(), "mts" | "m2ts" | "m2t") {
        // Transport streams can start with a nonzero clock. Seek a few
        // seconds early to recover the reference frames, then trim on the
        // original timeline to avoid repeating footage at section joins.
        cmd.args(["-copyts", "-start_at_zero"]);
        if start > 4 {
            cmd.args(["-ss", &(start - 4).to_string()]);
        }
        cmd.arg("-i").arg(&path).args(["-ss", &start.to_string()]);
    } else {
        cmd.args(["-ss", &start.to_string(), "-i"]).arg(&path);
    }
    let scale=video_filter(&info,"scale=w='min(960,iw)':h='min(540,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2");
    let bytes = crate::bounded::output(
        cmd.args([
            "-t",
            &WINDOW.to_string(),
            "-map",
            "0:V:0",
            "-map",
            "0:a:0?",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-filter_threads",
            "2",
            "-vf",
            &scale,
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-preset",
            "veryfast",
            "-crf",
            "23",
            "-maxrate",
            "2M",
            "-bufsize",
            "4M",
            "-fpsmax",
            "30",
            "-g",
            "30",
            "-bf",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-ac",
            "2",
            "-b:a",
            "128k",
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ]),
        12 * 1024 * 1024,
        "ffmpeg",
        "Preview failed. Check the input codec and FFmpeg support for libx264 and AAC.",
    )?;
    ensure!(
        bytes.windows(4).any(|b| b == b"moof"),
        "No playable frames at this position"
    );
    ensure!(
        crate::library::source(asset)? == path,
        "Source changed during preview"
    );
    let mut result = crate::web::reply("video/mp4", bytes);
    result.headers.push(("X-Clip-Duration", length.to_string()));
    Ok(result)
}

pub fn export(args: &Video) -> Result<Value> {
    ensure!(
        !args.source.is_symlink() && args.source.is_file() && supported(&ext(&args.source)),
        "Choose a local video file"
    );
    let src = absolute(&args.source)?;
    let dest = destination(&args.dest)?;
    ensure!(!dest.try_exists()?, "Choose a new video output folder");
    let grade = args.grade.load()?;
    let hash = digest(&src)?;
    let input = inspect(&src)?;
    let parent = dest.parent().context("Choose an output folder")?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".kehpt-video-")
        .tempdir_in(parent)?;
    let render = || -> Result<Command> {
        let mut cmd = ffmpeg()?;
        cmd.current_dir(stage.path())
            .env("OMP_NUM_THREADS", "4")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                FORMATS,
                "-i",
            ])
            .arg(&src)
            .args(["-map", "0:V:0", "-filter_threads", "2"]);
        Ok(cmd)
    };
    let mut filters = Vec::new();
    if input["interlaced"] == true {
        filters.push(DEINTERLACE);
    }
    let motion = args
        .gyro
        .as_ref()
        .map(|path| gyro::Plan::prepare(path, args, &src, &input, stage.path()))
        .transpose()?;
    if let Some(plan) = &motion {
        filters.push(plan.filter.as_str());
    }
    if args.stabilize {
        run(
            render()?.args([
                "-an",
                "-vf",
                &video_filter(
                    &input,
                    "vidstabdetect=shakiness=6:accuracy=15:result=motion.trf",
                ),
                "-f",
                "null",
                "-",
            ]),
            "Analysing motion",
        )?;
        ensure!(
            digest(&src)? == hash,
            "Source changed during motion analysis"
        );
        filters.push("vidstabtransform=input=motion.trf:smoothing=15:optzoom=1:interpol=bicubic");
    }
    if let Some(cube) = &grade {
        let mut file =
            std::io::BufWriter::new(fs::File::create_new(stage.path().join("look.cube"))?);
        writeln!(file, "LUT_3D_SIZE {}", lut::VIDEO_SIZE)?;
        for pixel in cube.video_grid().as_chunks::<3>().0 {
            writeln!(
                file,
                "{:.7} {:.7} {:.7}",
                pixel[0] as f32 / 255.,
                pixel[1] as f32 / 255.,
                pixel[2] as f32 / 255.
            )?;
        }
        file.flush()?;
        filters.push("lut3d=file=look.cube:interp=trilinear");
    }
    filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2");
    let output = tempfile::Builder::new()
        .suffix(".mp4")
        .tempfile_in(stage.path())?
        .into_temp_path();
    let mut render_cmd = render()?;
    if motion.is_some() {
        render_cmd.args(["-fps_mode:v", "passthrough", "-enc_time_base:v", "demux"]);
    }
    let graph = filters.join(",");
    if graph.contains("perspective=") {
        // Keep per-frame motion data off the process list and avoid OS
        // command line limits, particularly on Windows.
        fs::File::create_new(stage.path().join("filters.txt"))?.write_all(graph.as_bytes())?;
        render_cmd.args(["-filter_script:v", "filters.txt"]);
    } else {
        render_cmd.args(["-vf", &graph]);
    }
    run(
        render_cmd
            .args([
                "-map",
                "0:a:0?",
                "-map_metadata",
                "-1",
                "-map_chapters",
                "-1",
                "-c:v",
                "libx264",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                "-y",
            ])
            .arg(&output),
        "Rendering video",
    )?;
    ensure!(digest(&src)? == hash, "Source changed during video export");
    let info = inspect(&output)?;
    if let (Some(plan), Some(log)) = (&motion, &args.gyro) {
        plan.verify(log, args.gyro_lens.as_deref(), &output)?;
        if let (Some(a), Some(b)) = (
            input["picture_duration"].as_f64(),
            info["picture_duration"].as_f64(),
        ) {
            ensure!(
                (a - b).abs() < 0.001,
                "Gyro render changed picture duration"
            );
        }
    }
    ensure!(
        info["codec"] == "h264" && info["audio"] == input["audio"],
        "Incomplete video export"
    );
    if let (Some(a), Some(b)) = (input["duration"].as_f64(), info["duration"].as_f64()) {
        ensure!((a - b).abs() <= 0.5, "Unexpected change in video duration");
    }
    let sha = digest(&output)?;
    let manifest = json!({"completed":true,"file":"video.mp4","source_sha256":hash,"sha256":sha,"stabilized":args.stabilize || motion.is_some(),"gyro":motion.map(|p|p.report),"deinterlaced":input["interlaced"],"source_codec":input["codec"],
        "lut_sha256":grade.as_ref().map(|g|&g.sha256),"lut_strength":grade.as_ref().map(|g|g.strength),"video":info});
    fs::create_dir(&dest)?;
    publish_new(output, &dest.join("video.mp4"))?;
    let path = dest.join("manifest.json");
    write_json(&path, &manifest, false)?;
    let mut result = json!({"rendered":1,"manifest":path});
    if args.gyro_lens.is_some() {
        result["gyro_lens_model"] = manifest["gyro"]["lens"]["model"].clone();
        result["gyro_rectified_hfov"] = manifest["gyro"]["horizontal_fov"].clone();
    }
    if args.gyro_hfov.is_some() || args.gyro_lens.is_some() {
        result["gyro_crop_fraction"] = manifest["gyro"]["crop_fraction"].clone();
        result["gyro_output_hfov"] = manifest["gyro"]["output_horizontal_fov"].clone();
    }
    if args.gyro_auto_sync {
        result["matched_gyro_offset_ms"] = manifest["gyro"]["offset_ms"].clone();
    }
    if args.gyro_auto_drift {
        result["matched_gyro_drift_ms"] = manifest["gyro"]["drift_ms"].clone();
    }
    Ok(result)
}

fn poster(file: &std::path::Path, info: &Value) -> Result<Vec<u8>> {
    // JPEG viewers assume square pixels. Derive the displayed shape first.
    let scale = "scale=w='max(2,min(640,round(640*dar)))':h='max(2,min(640,round(640/dar)))',setsar=1,thumbnail=30";
    let filter = video_filter(info, scale);
    crate::bounded::output(
        ffmpeg()?
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                FORMATS,
                "-i",
            ])
            .arg(file)
            .args([
                "-map",
                "0:V:0",
                "-filter_threads",
                "2",
                "-an",
                "-frames:v",
                "1",
                "-vf",
                &filter,
                "-map_metadata",
                "-1",
                "-c:v",
                "mjpeg",
                "-q:v",
                "3",
                "-f",
                "image2pipe",
                "-",
            ]),
        4 * 1024 * 1024,
        "ffmpeg",
        "Could not extract a video preview",
    )
}

/// Feed the desktop preview strip without opening a project or writing a cache.
pub fn overview(path: &std::path::Path) -> Result<Value> {
    ensure!(
        path.is_file() && !path.is_symlink() && supported(&ext(path)),
        "Choose a local video file"
    );
    let file = absolute(path)?;
    let before = stamp(&file)?;
    let info = inspect(&file)?;
    let codec = text(&info["codec"]).to_ascii_uppercase();
    let mut details = format!("{} × {}   ·   {codec}", info["width"], info["height"]);
    if let Some(seconds) = info["duration"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0.)
    {
        let seconds = seconds.round() as u64;
        details.push_str(&format!("   ·   {}:{:02}", seconds / 60, seconds % 60));
    }
    writeln!(
        std::io::stdout(),
        "{}",
        json!({"files":1,"frames":[],"clip":details})
    )?;
    let jpeg = poster(&file, &info)?;
    ensure!(
        !jpeg.is_empty() && stamp(&file)? == before,
        "Preview unavailable or clip changed"
    );
    Ok(json!({"filename":file_name(&file)?,"image":base64::encode(jpeg)}))
}

/// Index a representative frame from the start of each clip. Never replace
/// an existing preview or read from a source that failed its deep scan hash.
pub fn index(dir: &std::path::Path, conn: &mut rusqlite::Connection, drive: &str) -> Result<Value> {
    use crate::{library, models, photo};
    use rusqlite::params;
    let drive_id: i64 = conn
        .query_row(
            "SELECT id FROM drives WHERE name=? AND depth='deep'",
            [drive],
            |r| r.get(0),
        )
        .context("Deep scan this named drive first")?;
    let files=rows(conn,"SELECT a.*,d.root,d.name source FROM assets a JOIN drives d ON d.id=a.drive WHERE a.present=1 AND a.depth='deep' AND a.drive=? ORDER BY a.id",[drive_id])?;
    let (mut indexed, mut cached) = (0, 0);
    let clips: Vec<_> = files
        .into_iter()
        .filter(|row| supported(&ext(std::path::Path::new(text(&row["path"])))))
        .collect();
    let count = clips.len();
    for (i, row) in clips.into_iter().enumerate() {
        crate::transfer::progress("Indexing video frames", i, count, 0);
        if let Some(name) = row["preview"].as_str() {
            if models::preview(dir, name)?.is_file() {
                cached += 1;
                continue;
            }
        }
        let file = library::source(&row)?;
        let hash = digest(&file)?;
        ensure!(row["digest"] == hash, "Clip changed. Rescan the drive.");
        let name = format!("clip-v2-{hash}.jpg");
        let target = models::preview(dir, &name)?;
        if !target.is_file() {
            let info = inspect(&file)?;
            let jpeg = poster(&file, &info)?;
            ensure!(
                !jpeg.is_empty() && jpeg.len() < 16_000_000 && digest(&file)? == hash,
                "Empty preview or source changed while reading"
            );
            fs::create_dir_all(dir.join("previews"))?;
            atomic(&target, &jpeg, false)?;
        }
        let im = models::cached_image(dir, &name)?;
        let (phash, colour) = photo::signature(&im);
        let id = int(&row["id"]);
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        ensure!(tx.execute("UPDATE assets SET preview=?,phash=?,rgb=? WHERE id=? AND digest=? AND depth='deep' AND present=1",
            params![name,phash,colour,id,hash])?==1,"Catalogue changed. Index the drive again.");
        tx.execute(
            "UPDATE asset_details SET preview=? WHERE asset=?",
            params![name, id],
        )?;
        tx.execute(
            "DELETE FROM photo_vectors WHERE asset=? AND preview<>?",
            params![id, name],
        )?;
        tx.commit()?;
        indexed += 1;
    }
    crate::transfer::progress("Indexing video frames", count, count, 0);
    Ok(json!({"indexed":indexed,"cached":cached}))
}
