//! Estimate a constant offset within each requested measurement window.
//! Ambiguous matches must be resolved by the operator, never by guessing.
use super::{Clock, Track, FORMATS};
use anyhow::{ensure, Context, Result};
use std::path::Path;

const SIDE: usize = 128;
const FRAME: usize = SIDE * SIDE;
pub(super) const UNCERTAIN:&str="Cannot match the gyro log confidently. Check the clip and axes, then set the first frame time manually.";

// Linearised brightness constancy. Fit translation in x and y and one
// clockwise rotation jointly, so panning alone is not interpreted as roll.
fn rotation(a: &[u8; FRAME], b: &[u8; FRAME]) -> Option<f64> {
    let avg = |i: usize| (f64::from(a[i]) + f64::from(b[i])) * 0.5;
    let mut xx = 0.;
    let mut xy = 0.;
    let mut yy = 0.;
    let mut xr = 0.;
    let mut yr = 0.;
    let mut rr = 0.;
    let mut xd = 0.;
    let mut yd = 0.;
    let mut rd = 0.;
    for y in 4..SIDE - 4 {
        for x in 4..SIDE - 4 {
            let i = y * SIDE + x;
            let dx = (avg(i + 1) - avg(i - 1)) * 0.5;
            let dy = (avg(i + SIDE) - avg(i - SIDE)) * 0.5;
            let r = dy * (x as f64 - 63.5) - dx * (y as f64 - 63.5);
            let d = f64::from(a[i]) - f64::from(b[i]);
            xx += dx * dx;
            xy += dx * dy;
            yy += dy * dy;
            xr += dx * r;
            yr += dy * r;
            rr += r * r;
            xd += dx * d;
            yd += dy * d;
            rd += r * d;
        }
    }
    // Subtract the component of the rotation column explained by translation.
    let det = xx * yy - xy * xy;
    if det <= 1e-6 * xx * yy {
        return None;
    }
    let x = (yy * xr - xy * yr) / det;
    let y = (xx * yr - xy * xr) / det;
    let independent = rr - x * xr - y * yr;
    if independent < 1e-3 * rr || independent < 1. {
        return None;
    }
    let roll = (rd - x * xd - y * yd) / independent;
    (roll.abs() < 0.10).then_some(roll)
}

pub(super) struct Motion {
    samples: Vec<(f64, f64, f64)>,
    centre: f64,
    variance: f64,
}

impl Motion {
    pub(super) fn new(samples: Vec<(f64, f64, f64)>) -> Result<Self> {
        let n = samples.len() as f64;
        ensure!(n >= 24., "{UNCERTAIN}");
        let centre = samples.iter().map(|p| p.2).sum::<f64>() / n;
        let variance = samples.iter().map(|p| (p.2 - centre).powi(2)).sum::<f64>();
        ensure!(variance / n > 1e-6, "{UNCERTAIN}");
        Ok(Self {
            samples,
            centre,
            variance,
        })
    }

    pub(super) fn span(&self) -> (f64, f64) {
        (self.samples[0].0, self.samples.last().unwrap().1)
    }

    pub(super) fn score(&self, track: &Track, clock: &Clock) -> Option<f64> {
        let mut sum = 0.;
        let mut sum2 = 0.;
        let mut cross = 0.;
        for &(from, to, roll) in &self.samples {
            let predicted = track.sample(clock.at(to)) - track.sample(clock.at(from));
            sum += predicted;
            sum2 += predicted * predicted;
            cross += (roll - self.centre) * predicted;
        }
        let energy = sum2 - sum * sum / self.samples.len() as f64;
        // Reject coincidental waves of substantially different amplitudes.
        (energy > 0.16 * self.variance && energy < 6.25 * self.variance)
            .then(|| (cross / (energy * self.variance).sqrt()).clamp(-1., 1.))
    }

    pub(super) fn best(
        &self,
        track: &Track,
        range: std::ops::RangeInclusive<i32>,
    ) -> Result<(i32, f64)> {
        let scores: Vec<_> = range
            .filter_map(|ms| {
                let clock = Clock {
                    origin: f64::from(ms) / 1000.,
                    scale: 1.,
                };
                self.score(track, &clock).map(|score| (ms, score))
            })
            .collect();
        let &(ms, score) = scores
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .context(UNCERTAIN)?;
        ensure!(
            score >= 0.85
                && !scores
                    .iter()
                    .any(|&(other, c)| other.abs_diff(ms) >= 50 && score - c < 0.10),
            "{UNCERTAIN}"
        );
        Ok((ms, score))
    }
}

pub(super) fn estimate(track: &Track, video: &Path, times: &[f64]) -> Result<(u32, f64)> {
    let count = times.len().min(181);
    ensure!(count>=25 && times[count-1]>=1.0,"Automatic gyro timing needs at least 25 frames and one second of movement. Set timing manually.");
    let available = track.angles.last().unwrap().0 - times.last().unwrap();
    ensure!(
        available >= -0.000001,
        "Gyro log ends before the last frame."
    );
    let limit = ((available * 1000. + 0.001).floor() as i32).min(2000);
    let observations = measure(video, times, &[(0, count)])?;
    let (ms, score) = observations[0].best(track, 0..=limit)?;
    Ok((ms as u32, score))
}

pub(super) fn measure(
    video: &Path,
    times: &[f64],
    ranges: &[(usize, usize)],
) -> Result<Vec<Motion>> {
    // Select by decoded frame index, before scaling, to retain the exact
    // correspondence with FFprobe timestamps even for variable-rate input.
    let count: usize = ranges.iter().map(|r| r.1).sum();
    let select = ranges
        .iter()
        .map(|&(start, len)| format!("between(n,{start},{})", start + len - 1))
        .collect::<Vec<_>>()
        .join("+");
    let filter =
        format!("select='{select}',crop=min(iw\\,ih):min(iw\\,ih),scale=128:128:flags=area");
    let data = crate::bounded::output(
        crate::video::ffmpeg()?
            .args([
                "-v",
                "error",
                "-nostdin",
                "-xerror",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                FORMATS,
                "-i",
            ])
            .arg(video)
            .args([
                "-map",
                "0:V:0",
                "-an",
                "-filter_threads",
                "2",
                "-frames:v",
                &count.to_string(),
                "-vf",
                &filter,
                "-fps_mode:v",
                "passthrough",
                "-pix_fmt",
                "gray",
                "-f",
                "rawvideo",
                "-",
            ]),
        (count * FRAME) as u64,
        "ffmpeg",
        "Cannot read video motion. Set gyro timing manually.",
    )?;
    ensure!(
        data.len() == count * FRAME,
        "Missing video frames for gyro timing"
    );
    let mut frames = data.as_chunks::<FRAME>().0;
    let mut traces = Vec::new();
    for &(start, len) in ranges {
        let (window, rest) = frames.split_at(len);
        frames = rest;
        let observations: Vec<_> = window
            .windows(2)
            .zip(times[start..start + len].windows(2))
            .filter_map(|(f, t)| rotation(&f[0], &f[1]).map(|r| (t[0], t[1], r)))
            .collect();
        ensure!(observations.len() * 4 >= (len - 1) * 3, "{UNCERTAIN}");
        traces.push(Motion::new(observations)?);
    }
    Ok(traces)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_featureless_frames_and_repeated_motion() {
        assert_eq!(rotation(&[45; FRAME], &[46; FRAME]), None);
        let angles = (0..=4000)
            .map(|i| {
                let t = f64::from(i) / 1000.;
                (t, 0.03 * (std::f64::consts::TAU * t * 3.).sin())
            })
            .collect();
        let track = Track {
            angles,
            poses: Vec::new(),
            orientation: "XYZ".into(),
        };
        let trace: Vec<_> = (0..50)
            .map(|i| {
                let t = f64::from(i) / 25.;
                (t, t + 0.04, track.sample(t + 0.04) - track.sample(t))
            })
            .collect();
        assert!(Motion::new(trace).unwrap().best(&track, 0..=2000).is_err());
        assert!(Motion::new(vec![(0., 0.04, 0.); 50]).is_err());
    }
}
