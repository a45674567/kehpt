//! Short-clip rotational correction for aligned Gyroflow GCSV sidecars.
//! No external strings enter the FFmpeg filter graph or command file.
mod axes;
mod drift;
mod profile;
pub(super) use axes::field_of_view;
mod sync;
use super::{ffprobe, FORMATS};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FRAMES: usize = 12_000;

struct Track {
    // Seconds since the logger's first sample, integrated radians.
    angles: Vec<(f64, f64)>,
    orientation: String,
    poses: Vec<axes::Rotation>,
}

fn number(s: &str) -> Result<f64> {
    let x = s
        .trim()
        .parse::<f64>()
        .context("Invalid number in gyro log")?;
    ensure!(x.is_finite(), "Non-finite gyro reading");
    Ok(x)
}

impl Track {
    fn parse(data: &str, three_axes: bool) -> Result<Self> {
        let mut lines = data.trim_start_matches('\u{feff}').lines().map(str::trim);
        ensure!(
            matches!(lines.next(), Some("GYROFLOW IMU LOG" | "CAMERA IMU LOG")),
            "Choose a Gyroflow GCSV log"
        );
        let mut header = std::collections::BTreeMap::new();
        let columns = loop {
            let line = lines.next().context("Missing gyro samples")?;
            ensure!(
                line.len() <= 4096 && header.len() < 128,
                "Invalid gyro header"
            );
            if matches!(
                line,
                "t,gx,gy,gz" | "t,gx,gy,gz,ax,ay,az" | "t,gx,gy,gz,ax,ay,az,mx,my,mz"
            ) {
                break line.split(',').count();
            }
            let (key, value) = line.split_once(',').context("Malformed gyro header")?;
            ensure!(
                header.insert(key.trim(), value.trim()).is_none(),
                "Duplicate gyro header"
            );
        };
        let field = |key: &str| {
            header
                .get(key)
                .copied()
                .with_context(|| format!("Missing {key} in gyro log"))
        };
        ensure!(
            matches!(field("version")?, "1.0" | "1.1" | "1.2" | "1.3"),
            "Unsupported gyro log version"
        );
        let orientation = field("orientation")?;
        let mut axes = orientation.to_ascii_uppercase().into_bytes();
        axes.sort_unstable();
        ensure!(axes == b"XYZ", "Invalid gyro axis order");
        let axis = |i: usize, row: &[f64; 10]| {
            let letter = orientation.as_bytes()[i];
            let value = row[1 + usize::from(letter.to_ascii_uppercase() - b'X')];
            if letter.is_ascii_lowercase() {
                -value
            } else {
                value
            }
        };
        let time_scale = number(field("tscale")?)?;
        let scale = number(field("gscale")?)?;
        ensure!(time_scale > 0. && scale > 0., "Invalid gyro scale");
        let mut origin = None;
        let mut angles = Vec::new();
        let mut previous = [0.; 3];
        let mut poses = Vec::new();
        for line in lines {
            ensure!(
                angles.len() < 1_000_000 && line.len() <= 4096,
                "Gyro log too large"
            );
            let mut row = [0.; 10];
            let mut fields = line.split(',');
            for v in &mut row[..columns] {
                *v = number(fields.next().context("Incomplete gyro sample")?)?;
            }
            ensure!(fields.next().is_none(), "Extra gyro columns");
            let time = (row[0] - *origin.get_or_insert(row[0])) * time_scale;
            let rates = [0, 1, 2].map(|i| axis(i, &row) * scale);
            let speed = rates[2];
            ensure!(speed.abs() <= 100., "Invalid roll speed. Check gyro units.");
            let angle = if let Some(&(last, angle)) = angles.last() {
                let dt = time - last;
                ensure!(
                    dt > 0. && dt <= 0.050001,
                    "Gyro timestamps must increase, with no gaps over 50 ms"
                );
                angle + (speed + previous[2]) * 0.5 * dt
            } else {
                0.
            };
            if three_axes {
                ensure!(
                    rates.iter().all(|r| r.abs() <= 100.),
                    "Invalid gyro speed. Check the log units."
                );
                let pose = if let Some(&(last, _)) = angles.last() {
                    axes::Rotation::step(*poses.last().unwrap(), previous, rates, time - last)?
                } else {
                    axes::Rotation::IDENTITY
                };
                poses.push(pose);
            }
            angles.push((time, angle));
            previous = rates;
        }
        ensure!(angles.len() >= 3, "Too few gyro readings");
        Ok(Self {
            angles,
            poses,
            orientation: orientation.into(),
        })
    }

    fn sample(&self, at: f64) -> f64 {
        let i = self
            .angles
            .partition_point(|s| s.0 < at)
            .clamp(1, self.angles.len() - 1);
        let (a, x) = self.angles[i - 1];
        let (b, y) = self.angles[i];
        x + (y - x) * ((at - a) / (b - a)).clamp(0., 1.)
    }

    fn correction(&self, at: f64) -> Result<f64> {
        let end = self.angles.last().unwrap().0;
        ensure!(
            at >= 0. && at <= end + 0.000001,
            "Gyro log does not cover the clip. Check the start offset."
        );
        // Fit a line to 101 equally spaced samples within ±250 ms. Evaluating
        // it at the frame preserves a steady roll, even at the clip edges.
        let start = (at - 0.25).max(0.);
        let stop = (at + 0.25).min(end);
        let mut sum = 0.;
        let mut slope = 0.;
        let mut squares = 0.;
        for i in -50..=50 {
            let dt = f64::from(i) * (stop - start) / 100.;
            let v = self.sample((start + stop) * 0.5 + dt);
            sum += v;
            slope += v * dt;
            squares += dt * dt;
        }
        let target = sum / 101. + slope / squares * (at - (start + stop) * 0.5);
        Ok(target - self.sample(at))
    }
}

fn timestamps(path: &Path) -> Result<Vec<f64>> {
    let fields = "frame=best_effort_timestamp_time:stream=sample_aspect_ratio:stream_side_data=rotation:format=start_time";
    let raw = crate::bounded::output(
        ffprobe()?
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                FORMATS,
                "-select_streams",
                "V:0",
                "-show_entries",
                fields,
                "-of",
                "json",
            ])
            .arg(path),
        4 * 1024 * 1024,
        "ffprobe",
        "Cannot read video frame times",
    )?;
    let info: Value = serde_json::from_slice(&raw)?;
    let stream = &info["streams"][0];
    ensure!(
        matches!(stream["sample_aspect_ratio"].as_str(), None | Some("1:1"))
            && !stream["side_data_list"]
                .as_array()
                .is_some_and(|rows| rows
                    .iter()
                    .any(|s| s["rotation"].as_i64().unwrap_or_default() != 0)),
        "Gyro correction needs square pixels and no display rotation"
    );
    let frames = info["frames"].as_array().context("Missing video frames")?;
    ensure!(
        (3..=MAX_FRAMES).contains(&frames.len()),
        "Use a clip of 3 to 12,000 frames for gyro correction"
    );
    let mut times = Vec::with_capacity(frames.len());
    let start = info["format"]["start_time"]
        .as_str()
        .context("Missing clip start time")?
        .parse::<f64>()?;
    for frame in frames {
        let t = frame["best_effort_timestamp_time"]
            .as_str()
            .context("Missing frame time")?
            .parse::<f64>()?
            - start;
        ensure!(
            t.is_finite() && times.last().is_none_or(|prev| t - *prev >= 0.001),
            "Unusable video timestamps"
        );
        times.push(t);
    }
    ensure!(
        times[0] == 0.,
        "Use a clip that starts on the first video frame"
    );
    Ok(times)
}

// Map actual video presentation times to the logger clock. Positive drift
// means the logger has counted more elapsed time by the last frame.
struct Clock {
    origin: f64,
    scale: f64,
}

impl Clock {
    fn new(offset_ms: u32, drift_ms: i32, end: f64) -> Result<Self> {
        ensure!(
            end.is_finite()
                && end > 0.
                && drift_ms.unsigned_abs() <= 1000
                && f64::from(drift_ms.abs()) <= 5. * end + 1e-6,
            "Check gyro timing. Drift cannot exceed 5 ms per second or 1,000 ms in total."
        );
        Ok(Self {
            origin: f64::from(offset_ms) * 0.001,
            scale: 1. + f64::from(drift_ms) * 0.001 / end,
        })
    }

    fn at(&self, t: f64) -> f64 {
        self.origin + self.scale * t
    }
}

pub(super) struct Plan {
    pub filter: String,
    pub report: Value,
    times: Vec<f64>,
}

// Halfway between presentation times avoids rounding past the intended frame.
fn trigger(times: &[f64], i: usize) -> f64 {
    if i == 0 {
        0.
    } else {
        (times[i - 1] + times[i]) * 0.5 - times[0]
    }
}

fn roll_filter(
    track: &Track,
    times: &[f64],
    clock: &Clock,
    stage: &Path,
    w: f64,
    h: f64,
) -> Result<(String, Value)> {
    let mut file = BufWriter::new(File::create_new(stage.join("roll.cmd"))?);
    let mut peak = 0.0_f64;
    for (i, &t) in times.iter().enumerate() {
        let angle = track.correction(clock.at(t))?;
        ensure!(
            angle.is_finite() && angle.abs() <= 0.25,
            "Excessive roll. Check gyro units and timing."
        );
        peak = peak.max(angle.abs());
        let trigger = trigger(times, i);
        writeln!(file, "{trigger:.7} rotate angle {angle:.10};")?;
    }
    file.flush()?;
    ensure!(
        peak >= 0.0001,
        "No measurable roll jitter. Check the sensor axis or choose Off."
    );
    // Fit the largest constant, same-aspect rectangle under every rotation.
    let fit = (1. - 4. / w.min(h)) / (peak.cos() + peak.sin() * w.max(h) / w.min(h));
    ensure!(
        fit >= 0.75,
        "Gyro correction would crop more than 25%. Check timing and sensor orientation."
    );
    let crop = |s: f64| (s * fit / 2.).floor() as u32 * 2;
    let (cw, ch) = (crop(w), crop(h));
    // Input already starts at the first frame. A setpts filter here can
    // strip the last frame's duration even with passthrough timing.
    let filter =
        format!("sendcmd=f=roll.cmd,rotate=0,crop={cw}:{ch},scale={w}:{h}:flags=lanczos,setsar=1");
    Ok((
        filter,
        json!({"axis":"roll","peak_degrees":peak.to_degrees(),"crop_width":cw,"crop_height":ch}),
    ))
}

impl Plan {
    pub fn prepare(
        path: &Path,
        args: &super::Video,
        video: &Path,
        info: &Value,
        stage: &Path,
    ) -> Result<Self> {
        ensure!(
            path.is_file() && !path.is_symlink(),
            "Choose a local GCSV log"
        );
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 <= MAX_BYTES,
            "Use a gyro log up to 32 MiB"
        );
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let width = info["width"].as_u64().context("Missing frame width")?;
        let height = info["height"].as_u64().context("Missing frame height")?;
        let lens = args
            .gyro_lens
            .as_deref()
            .map(|file| profile::Lens::load(file, width, height))
            .transpose()?;
        let fov = lens.as_ref().map(|p| p.fov).or(args.gyro_hfov);
        let track = Track::parse(std::str::from_utf8(&bytes)?, fov.is_some())?;
        let times = timestamps(video)?;
        let end = *times.last().unwrap();
        let (offset_ms, drift_ms, correlation) = if args.gyro_auto_drift {
            let (offset, drift, scores) = drift::estimate(&track, video, &times)?;
            (offset, drift, Some(scores))
        } else if args.gyro_auto_sync {
            let (offset, score) = sync::estimate(&track, video, &times)?;
            (offset, 0, Some(vec![score]))
        } else {
            (
                args.gyro_offset_ms.unwrap_or_default(),
                args.gyro_drift_ms.unwrap_or_default(),
                None,
            )
        };
        let clock = Clock::new(offset_ms, drift_ms, end)?;
        ensure!(
            clock.at(end) <= track.angles.last().unwrap().0 + 1e-6,
            "Gyro log does not cover the last frame. Check the offset and drift."
        );
        let (w, h) = (width as f64, height as f64);
        let (mut filter, mut report) = if let Some(fov) = fov {
            axes::filter(&track, &times, &clock, stage, w, h, fov)?
        } else {
            roll_filter(&track, &times, &clock, stage, w, h)?
        };
        if let Some(lens) = lens {
            filter = format!("{},{}", lens.maps(stage)?, filter);
            report["lens"] =
                json!({"model":"opencv_fisheye","sha256":lens.hash,"width":width,"height":height});
        }
        report["source_sha256"] = json!(hash);
        report["orientation"] = json!(track.orientation);
        report["offset_ms"] = json!(offset_ms);
        report["drift_ms"] = json!(drift_ms);
        report["drift_ppm"] = json!(f64::from(drift_ms) * 1000. / end);
        report["sync_correlation"] = json!(correlation
            .as_ref()
            .map(|scores| scores.iter().copied().fold(1., f64::min)));
        report["window_correlations"] = json!(correlation);
        report["samples"] = json!(track.angles.len());
        Ok(Self {
            filter,
            times,
            report,
        })
    }
    pub fn verify(&self, log: &Path, lens: Option<&Path>, output: &Path) -> Result<()> {
        if let Some(path) = lens {
            profile::verify(path, &self.report["lens"]["sha256"])?;
        }
        ensure!(
            super::digest(log)? == self.report["source_sha256"],
            "Gyro log changed during rendering"
        );
        let rendered = timestamps(output)?;
        ensure!(
            rendered.len() == self.times.len()
                && rendered
                    .iter()
                    .zip(&self.times)
                    .all(|(a, b)| (a - b).abs() < 0.001),
            "Gyro render changed video frame timing"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "GYROFLOW IMU LOG\nversion,1.3\nid,test\norientation,YZx\ntscale,0.001\ngscale,0.01\nt,gx,gy,gz\n100,10,4,2\n120,30,4,2\n140,50,4,2\n";

    #[test]
    fn reads_scaled_sensor_clock_and_signed_camera_axis() {
        let track = Track::parse(LOG, false).unwrap();
        assert!((track.sample(0.02) + 0.004).abs() < 1e-10);
        assert!((track.sample(0.03) + 0.008).abs() < 1e-10);
        assert!(track.correction(0.05).is_err());
        let steady = Track::parse(&LOG.replace("YZx", "YxZ"), false).unwrap();
        for t in [0., 0.01, 0.03, 0.04] {
            assert!(steady.correction(t).unwrap().abs() < 1e-10);
        }
    }

    #[test]
    fn rejects_ambiguous_logs_and_missing_samples() {
        for bad in [
            LOG.replace("YZx", "xxZ"),
            LOG.replace("1.3", "99.0"),
            LOG.replace("0.01", "NaN"),
            LOG.replace("120,", "100,"),
            LOG.replace("140,", "200,"),
            LOG.replace("30,4", "inf,4"),
            LOG.replace("tscale", "gscale"),
            LOG.replace("10,4,2", "10,4"),
            LOG.replace("100,10", "100,1000000"),
        ] {
            assert!(Track::parse(&bad, false).is_err());
        }
    }
}
