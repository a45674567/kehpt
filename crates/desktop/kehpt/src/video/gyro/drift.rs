//! Fit a single rate only if three independently matched windows agree.
use super::sync::{measure, Motion, UNCERTAIN};
use super::{Clock, Track};
use anyhow::{ensure, Context, Result};
use std::path::Path;

const NEED: &str = "Matching clock drift needs a clip spanning at least 12 seconds with clear movement at the start, middle and end. Switch off drift matching or set timing manually.";

fn windows(times: &[f64]) -> Result<[(usize, usize); 3]> {
    let end = *times.last().context(NEED)?;
    ensure!(end >= 12., "{NEED}");
    let mut ranges = [(0, 0); 3];
    for (range, start) in ranges.iter_mut().zip([0., end * 0.5 - 1.5, end - 3.]) {
        let first = times.partition_point(|&t| t < start);
        let stop = times.partition_point(|&t| t <= start + 3. + 1e-6);
        let count = (stop - first).min(121);
        ensure!(count >= 25, "{NEED}");
        let begin = if start == 0. {
            first
        } else if start == end - 3. {
            stop - count
        } else {
            first + (stop - first - count) / 2
        };
        ensure!(times[begin + count - 1] - times[begin] >= 0.95, "{NEED}");
        *range = (begin, count);
    }
    Ok(ranges)
}

pub(super) fn estimate(track: &Track, video: &Path, times: &[f64]) -> Result<(u32, i32, Vec<f64>)> {
    let ranges = windows(times)?;
    let traces = measure(video, times, &ranges)?;
    fit(track, &traces, *times.last().unwrap())
}

fn fit(track: &Track, traces: &[Motion], end: f64) -> Result<(u32, i32, Vec<f64>)> {
    let last = track.angles.last().unwrap().0;
    let limit = (5. * end).min(1000.).floor() as i32;
    let mut anchors = vec![];
    for trace in traces {
        let (start, stop) = trace.span();
        // A slower logger may have accumulated a negative offset by the end.
        let low = ((-start * 1000. - 0.001).ceil() as i32).max(-limit);
        let high = (((last - stop) * 1000. + 0.001).floor() as i32).min(2000 + limit);
        let (ms, _) = trace.best(track, low..=high)?;
        anchors.push(((start + stop) * 0.5 / end, f64::from(ms)));
    }
    let (a, x) = anchors[0];
    let (b, y) = anchors[2];
    let slope = (y - x) / (b - a);
    let origin = x - a * slope;
    let (mid, z) = anchors[1];
    ensure!(
        (origin + mid * slope - z).abs() <= 10.,
        "Gyro timing changes unevenly across this clip. Check the log or split the clip."
    );

    // Local constant offsets approximate the rate over each 3 s interval.
    // Refine the two endpoints together using actual frame times. A joint
    // fit may not rescue a missing or ambiguous independent match.
    let mut best = None;
    let mut quality = f64::NEG_INFINITY;
    for (radius, step) in [(18, 3), (3, 1)] {
        let (left, right) = best.as_ref().map_or(
            (origin.round() as i32, (origin + slope).round() as i32),
            |&(start, finish, _)| (start, finish),
        );
        for start in (left - radius..=left + radius).step_by(step) {
            if !(0..=2000).contains(&start) {
                continue;
            }
            for finish in (right - radius..=right + radius).step_by(step) {
                let Ok(clock) = Clock::new(start as u32, finish - start, end) else {
                    continue;
                };
                if clock.at(end) > last + 1e-6 {
                    continue;
                }
                let Some(scores) = traces
                    .iter()
                    .map(|trace| trace.score(track, &clock))
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                if scores.iter().any(|s| *s < 0.85) {
                    continue;
                }
                let sum = scores.iter().sum::<f64>();
                if sum > quality {
                    quality = sum;
                    best = Some((start, finish, scores));
                }
            }
        }
    }
    let (start, finish, scores) = best.context(UNCERTAIN)?;
    ensure!(
        anchors
            .iter()
            .all(|&(t, ms)| (f64::from(start) + t * f64::from(finish - start) - ms).abs() <= 10.),
        "{UNCERTAIN}"
    );
    Ok((start as u32, finish - start, scores))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic() -> Track {
        Track {
            angles: (0..=10000)
                .map(|n| {
                    let t = f64::from(n) / 500.;
                    (
                        t,
                        0.014 * (14. * t + 0.15 * t * t).sin()
                            + 0.008 * (24. * t + 0.31 * t * t).sin()
                            + 0.005 * (47. * t + (3. * t).sin()).sin(),
                    )
                })
                .collect(),
            poses: Vec::new(),
            orientation: "XYZ".into(),
        }
    }

    fn motion(track: &Track, offset: u32, drift: i32, jump: f64) -> Vec<Motion> {
        let times: Vec<_> = (0..=480)
            .filter(|n| n % 5 != 1)
            .map(|n| f64::from(n) / 30.)
            .collect();
        let clock = Clock::new(offset, drift, 16.).unwrap();
        windows(&times)
            .unwrap()
            .into_iter()
            .enumerate()
            .map(|(i, (start, len))| {
                let log = |t| track.sample(clock.at(t) + if i == 1 { jump } else { 0. });
                Motion::new(
                    times[start..start + len]
                        .windows(2)
                        .map(|w| (w[0], w[1], log(w[1]) - log(w[0])))
                        .collect(),
                )
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn matches_variable_frame_times_in_both_directions_and_rejects_clock_jumps() {
        let track = synthetic();
        for (start, drift) in [(20, -60), (280, 58), (1000, 0)] {
            let traces = motion(&track, start, drift, 0.);
            let (offset, change, scores) = fit(&track, &traces, 16.).unwrap();
            assert_eq!((offset, change), (start, drift));
            assert!(scores.iter().all(|c| *c > 0.99999));
        }
        let jump = motion(&track, 240, 45, 0.080);
        assert!(fit(&track, &jump, 16.)
            .unwrap_err()
            .to_string()
            .contains("unevenly"));
    }

    #[test]
    fn requires_independent_motion_windows_and_bounds_clock_rate() {
        assert!(windows(&[0., 1., 13.]).is_err());
        assert!(windows(&(0..300).map(|n| f64::from(n) / 30.).collect::<Vec<_>>()).is_err());
        assert!(Clock::new(100, -51, 10.).is_err());
        assert!(Clock::new(100, 1001, 300.).is_err());
        let clock = Clock::new(100, -50, 10.).unwrap();
        assert!((clock.at(10.) - 10.05).abs() < 1e-9);
        assert!((clock.at(3.) - 3.085).abs() < 1e-9);
    }
}
