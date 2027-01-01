//! A rotated rectilinear camera maps a plane to a plane. Four source
//! points per frame define the same transform without rebuilding a
//! spherical projection for each change of yaw, pitch and roll.
use super::Vector;
use anyhow::Result;
use std::{fmt::Write as _, fs::File, io::Write as _, path::Path};

// FFmpeg parses every expression again at every frame. Bound the amount of
// work and the graph size, retaining the command stream for longer clips.
const MAX_FRAMES: usize = 512;

// Expression parsing depends on clip length, while v360's map rebuild
// depends on image area. Lower the cutoff for thumbnail-sized videos.
fn fits_budget(frames: usize, pixels: f64) -> bool {
    frames <= MAX_FRAMES && frames as f64 * 128. <= pixels
}

pub(super) fn available(frames: usize, pixels: f64, stage: &Path) -> Result<bool> {
    if !fits_budget(frames, pixels) {
        return Ok(false);
    }
    // Check the installed binary, including support for reading the graph
    // from disk. Small or older FFmpeg builds may only offer v360.
    File::create_new(stage.join("probe.txt"))?
        .write_all(b"perspective=eval=frame:x0='if(lt(on,2),0,1)'")?;
    let mut cmd = crate::video::ffmpeg()?;
    cmd.current_dir(stage).args([
        "-nostdin",
        "-v",
        "error",
        "-filter_threads",
        "1",
        "-f",
        "lavfi",
        "-i",
        "color=s=16x16",
        "-filter_script:v",
        "probe.txt",
        "-frames:v",
        "2",
        "-f",
        "null",
        "-",
    ]);
    Ok(crate::bounded::output(&mut cmd, 1024, "ffmpeg", "Perspective unavailable").is_ok())
}

type Corners = [f64; 8];

fn corners(m: [Vector; 3], w: f64, h: f64, focal: f64, fit: f64) -> Corners {
    let (cx, cy) = ((w - 1.) / 2., (h - 1.) / 2.);
    let mut points = [0.; 8];
    // FFmpeg specifies the far corners at W and H, but samples pixels at
    // integer coordinates. Centre the optical axis between pixel centres.
    for (point, (x, y)) in
        points
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip([(0., 0.), (w, 0.), (0., h), (w, h)])
    {
        let [u, v, z] = m.map(|[a, b, c]| (a * (x - cx) + b * (y - cy)) * fit + c * focal);
        point[0] = cx + focal * u / z;
        point[1] = cy + focal * v / z;
    }
    points
}

// A balanced decision tree keeps parser depth logarithmic. The first frame
// has on=1. Its pose was sampled at the real presentation time, even for VFR.
fn coordinate(out: &mut String, frames: &[Corners], first: usize, axis: usize) {
    if frames.len() == 1 {
        write!(out, "{:.8}", frames[0][axis]).unwrap();
        return;
    }
    let mid = frames.len() / 2;
    write!(out, "if(lt(on,{}),", first + mid).unwrap();
    coordinate(out, &frames[..mid], first, axis);
    out.push(',');
    coordinate(out, &frames[mid..], first + mid, axis);
    out.push(')');
}

pub(super) fn filter(
    matrices: &[[Vector; 3]],
    w: f64,
    h: f64,
    half_width: f64,
    fit: f64,
) -> String {
    let focal = w / (2. * half_width);
    let frames: Vec<_> = matrices
        .iter()
        .map(|&m| corners(m, w, h, focal, fit))
        .collect();
    let mut out = String::from("perspective=eval=frame:sense=source:interpolation=linear");
    for (axis, key) in ["x0", "y0", "x1", "y1", "x2", "y2", "x3", "y3"]
        .iter()
        .enumerate()
    {
        write!(&mut out, ":{key}='").unwrap();
        coordinate(&mut out, &frames, 1, axis);
        out.push('\'');
    }
    out.push_str(",setsar=1");
    out
}

#[cfg(test)]
mod tests {
    use super::super::Rotation;
    use super::*;

    #[test]
    fn identity_and_crop_use_the_optical_centre() {
        let m = Rotation::IDENTITY.matrix();
        assert_eq!(
            corners(m, 320., 240., 160., 1.),
            [0., 0., 320., 0., 0., 240., 320., 240.]
        );
        assert_eq!(
            corners(m, 321., 241., 160., 0.75),
            [40., 30., 280.75, 30., 40., 210.75, 280.75, 210.75]
        );
        // A clockwise quarter-turn on a square maps (0, 0) to (width - 1, 0).
        let roll = Rotation::from_vector([0., 0., std::f64::consts::FRAC_PI_2]).matrix();
        let points = corners(roll, 640., 640., 320., 1.);
        assert!((points[0] - 639.).abs() < 1e-9 && points[1].abs() < 1e-9);
    }

    #[test]
    fn odd_frame_count_uses_one_based_output_indices() {
        let mut expression = String::new();
        coordinate(&mut expression, &[[1.; 8], [2.; 8], [3.; 8]], 1, 7);
        assert_eq!(
            expression,
            "if(lt(on,2),1.00000000,if(lt(on,3),2.00000000,3.00000000))"
        );
    }

    #[test]
    fn long_clip_skips_the_probe() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(fits_budget(512, 1920. * 1080.));
        assert!(!available(513, 1920. * 1080., tmp.path()).unwrap());
        assert!(fits_budget(48, 96. * 64.));
        assert!(!available(49, 96. * 64., tmp.path()).unwrap());
        assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
    }
}
