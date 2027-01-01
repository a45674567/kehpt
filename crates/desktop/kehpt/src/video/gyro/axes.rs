//! Rectilinear camera model. Map each output ray back into the original
//! camera frame, using one constant focal length for the entire review copy.
use super::*;

mod perspective;

pub(in crate::video) fn field_of_view(s: &str) -> std::result::Result<f64, String> {
    s.parse::<f64>()
        .ok()
        .filter(|v| (15.0..=120.0).contains(v))
        .ok_or_else(|| "Enter a horizontal field of view from 15 to 120 degrees".into())
}

type Vector = [f64; 3];
fn norm([x, y, z]: Vector) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

#[derive(Clone, Copy)]
pub(super) struct Rotation(f64, f64, f64, f64);
impl Rotation {
    pub(super) const IDENTITY: Self = Self(1., 0., 0., 0.);

    fn inverse(self) -> Self {
        Self(self.0, -self.1, -self.2, -self.3)
    }

    fn compose(self, other: Self) -> Self {
        let Self(a, b, c, d) = self;
        let Self(w, x, y, z) = other;
        Self(
            a * w - b * x - c * y - d * z,
            a * x + b * w + c * z - d * y,
            a * y - b * z + c * w + d * x,
            a * z + b * y - c * x + d * w,
        )
    }

    fn from_vector(v: Vector) -> Self {
        let angle = norm(v);
        if angle < 1e-14 {
            return Self::IDENTITY;
        }
        let (s, c) = (angle * 0.5).sin_cos();
        let [x, y, z] = v.map(|n| n * s / angle);
        Self(c, x, y, z)
    }

    // Shortest rotation in the tangent space of a reference pose.
    fn vector(self) -> Vector {
        let Self(w, x, y, z) = self;
        let n = norm([x, y, z]);
        if n < 1e-14 {
            return [0.; 3];
        }
        let scale = 2. * n.atan2(w.abs()) * w.signum() / n;
        [x * scale, y * scale, z * scale]
    }

    pub(super) fn step(self, previous: Vector, current: Vector, dt: f64) -> Result<Self> {
        // GCSV uses right, up, back. The projection uses right, down, forward.
        let delta = [0, 1, 2]
            .map(|i| (previous[i] + current[i]) * 0.5 * dt * if i == 0 { 1. } else { -1. });
        ensure!(
            norm(delta) <= 0.5,
            "Gyro motion is too fast for the sample rate"
        );
        let Self(w, x, y, z) = self.compose(Self::from_vector(delta));
        let length = (w * w + x * x + y * y + z * z).sqrt();
        Ok(Self(w / length, x / length, y / length, z / length))
    }

    fn matrix(self) -> [Vector; 3] {
        let Self(w, x, y, z) = self;
        [
            [
                1. - 2. * (y * y + z * z),
                2. * (x * y - w * z),
                2. * (x * z + w * y),
            ],
            [
                2. * (x * y + w * z),
                1. - 2. * (x * x + z * z),
                2. * (y * z - w * x),
            ],
            [
                2. * (x * z - w * y),
                2. * (y * z + w * x),
                1. - 2. * (x * x + y * y),
            ],
        ]
    }
}

impl Track {
    fn pose(&self, at: f64) -> Rotation {
        let i = self
            .angles
            .partition_point(|s| s.0 < at)
            .clamp(1, self.angles.len() - 1);
        let start = self.angles[i - 1].0;
        let u = ((at - start) / (self.angles[i].0 - start)).clamp(0., 1.);
        let a = self.poses[i - 1];
        let delta = a.inverse().compose(self.poses[i]).vector();
        a.compose(Rotation::from_vector(delta.map(|v| v * u)))
    }

    fn smooth_pose(&self, at: f64) -> Result<Vector> {
        let reference = self.pose(at).inverse();
        let start = (at - 0.25).max(0.);
        let stop = (at + 0.25).min(self.angles.last().unwrap().0);
        let mid = (start + stop) * 0.5;
        // Local linear regression preserves a constant pan, even when the
        // smoothing window is truncated at either end of the recording.
        let mut result = [0.; 3];
        let position = (at - mid) * 100. / (stop - start);
        for i in -50..=50 {
            let k = f64::from(i);
            let delta = reference
                .compose(self.pose(mid + k * (stop - start) / 100.))
                .vector();
            ensure!(
                norm(delta) < 2.1,
                "Too much camera rotation to smooth safely"
            );
            // Sum of squared sample indices from -50 to 50 is 85,850.
            let weight = 1. / 101. + position * k / 85850.;
            for j in 0..3 {
                result[j] += weight * delta[j];
            }
        }
        Ok(result)
    }
}

struct Lens {
    half_width: f64,
    half_height: f64,
    limit_x: f64,
    limit_y: f64,
}
impl Lens {
    fn new(w: f64, h: f64, fov: f64) -> Self {
        let x = (fov.to_radians() / 2.).tan();
        let y = x * h / w;
        Self {
            half_width: x,
            half_height: y,
            limit_x: x * (1. - 4. / w),
            limit_y: y * (1. - 4. / h),
        }
    }

    // A projective transform with all corners in front of the camera
    // maps straight edges to straight edges. Leave a two-pixel inset.
    fn contains(&self, m: &[Vector; 3], scale: f64) -> bool {
        for x in [-self.half_width, self.half_width] {
            for y in [-self.half_height, self.half_height] {
                let [u, v, z] = m.map(|[a, b, c]| (a * x + b * y) * scale + c);
                if z <= 0. || u.abs() > self.limit_x * z || v.abs() > self.limit_y * z {
                    return false;
                }
            }
        }
        true
    }

    fn fit(&self, m: &[Vector; 3], current: f64) -> Result<f64> {
        if self.contains(m, current) {
            return Ok(current);
        }
        let mut low = 0.75;
        let mut high = current;
        ensure!(self.contains(m,low),"Gyro correction would crop more than 25%. Check field of view, orientation and timing.");
        for _ in 0..22 {
            let mid = (low + high) * 0.5;
            if self.contains(m, mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
        Ok(low)
    }
}

pub(super) fn filter(
    track: &Track,
    times: &[f64],
    clock: &Clock,
    stage: &Path,
    w: f64,
    h: f64,
    fov: f64,
) -> Result<(String, Value)> {
    let lens = Lens::new(w, h, fov);
    let mut matrices = Vec::with_capacity(times.len());
    let mut fit = 1.;
    let mut peak = 0.0_f64;
    let mut peaks = [0.0_f64; 3];
    for &t in times {
        let delta = track.smooth_pose(clock.at(t))?;
        peak = peak.max(norm(delta));
        ensure!(
            peak <= 0.25,
            "Excessive gyro correction. Check timing and sensor units."
        );
        let m = Rotation::from_vector(delta).matrix();
        fit = lens.fit(&m, fit)?;
        matrices.push(m);
        for (peak, degrees) in peaks.iter_mut().zip(euler(m)) {
            *peak = peak.max(degrees.abs());
        }
    }
    ensure!(
        peak >= 0.0001,
        "No measurable gyro jitter. Check the sensor axes or choose Off."
    );
    let angle = |t: f64| 2. * t.atan().to_degrees();
    let vfov = angle(lens.half_height);
    let out_h = angle(lens.half_width * fit);
    let out_v = angle(lens.half_height * fit);
    let (renderer, filter) = if perspective::available(times.len(), w * h, stage)? {
        (
            "perspective",
            perspective::filter(&matrices, w, h, lens.half_width, fit),
        )
    } else {
        write_commands(stage, times, &matrices)?;
        ("v360", format!("sendcmd=f=axes.cmd,v360=input=rectilinear:output=rectilinear:w={w}:h={h}:ih_fov={fov:.9}:iv_fov={vfov:.9}:h_fov={out_h:.9}:v_fov={out_v:.9}:rorder=ypr:reset_rot=1:interp=line,setsar=1"))
    };
    Ok((
        filter,
        json!({"renderer":renderer,"axis":"three-axis","projection":"rectilinear","horizontal_fov":fov,
        "output_horizontal_fov":out_h,"peak_degrees":peak.to_degrees(),
        "peak_yaw_degrees":peaks[0],"peak_pitch_degrees":peaks[1],"peak_roll_degrees":peaks[2],
        "crop_fraction":1.-fit,"crop_width":(w*fit).floor() as u32,"crop_height":(h*fit).floor() as u32}),
    ))
}

fn euler(m: [Vector; 3]) -> Vector {
    // v360 uses Y-X-Z composition with rorder=ypr. reset_rot=1 makes
    // commands absolute, so holding an axis never integrates it again.
    [
        m[0][2].atan2(m[2][2]),
        (-m[1][2]).asin(),
        m[1][0].atan2(m[1][1]),
    ]
    .map(f64::to_degrees)
}

fn write_commands(stage: &Path, times: &[f64], matrices: &[[Vector; 3]]) -> Result<()> {
    let mut file = BufWriter::new(File::create_new(stage.join("axes.cmd"))?);
    let mut previous = [0.0_f64; 3];
    for (i, &m) in matrices.iter().enumerate() {
        let degrees = euler(m);
        let mut first = true;
        for (j, axis) in ["yaw", "pitch", "roll"].iter().enumerate() {
            if (degrees[j] - previous[j]).abs() < 1e-7 {
                continue;
            }
            if first {
                write!(file, "{:.7} ", trigger(times, i))?;
            } else {
                write!(file, ", ")?;
            }
            first = false;
            write!(file, "v360 {axis} {:.9}", degrees[j])?;
            previous[j] = degrees[j];
        }
        if !first {
            writeln!(file, ";")?;
        }
    }
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn log(rate: &str) -> String {
        let mut data=String::from("GYROFLOW IMU LOG\nversion,1.3\norientation,Yzx\ntscale,0.001\ngscale,0.1\nt,gx,gy,gz\n");
        for ms in (0..=1500).step_by(10) {
            data.push_str(&format!("{ms},{rate}\n"));
        }
        data
    }
    #[test]
    fn signed_camera_axes_integrate_and_leave_a_smooth_pan_alone() {
        let track = Track::parse(&log("3,5,-8"), true).unwrap();
        let delta = track.pose(0.555).vector();
        for (got, want) in delta.into_iter().zip([0.5, -0.8, 0.3]) {
            assert!((got - 0.555 * want).abs() < 1e-10);
        }
        for t in [0., 0.001, 0.17, 0.6, 1.33, 1.5] {
            assert!(norm(track.smooth_pose(t).unwrap()) < 1e-10);
        }
        assert!(Track::parse(&log("0,1001,0"), true).is_err());
        assert!(Track::parse(&log("0,1001,0"), false)
            .unwrap()
            .poses
            .is_empty());
        assert!(Track::parse(&log("0,700,0"), true).is_err());
    }

    #[test]
    fn successive_rotations_follow_camera_axes() {
        let right = Rotation::from_vector([0., std::f64::consts::FRAC_PI_2, 0.]);
        let down = Rotation::from_vector([-std::f64::consts::FRAC_PI_2, 0., 0.]);
        assert!((right.compose(down).matrix()[1][2] - 1.).abs() < 1e-10);
        assert!((down.compose(right).matrix()[0][2] - 1.).abs() < 1e-10);
        assert!(norm(right.inverse().compose(right).vector()) < 1e-10);
    }

    #[test]
    fn crop_bounds_every_corner_across_portrait_landscape_and_lens_limits() {
        for fov in ["0", "14.99", "120.1", "NaN", "inf", "75:roll=3"] {
            assert!(field_of_view(fov).is_err());
        }
        assert_eq!(field_of_view("83.75").unwrap(), 83.75);
        for fov in [15., 90., 120.] {
            for (w, h) in [(1920., 1080.), (1080., 1920.)] {
                let lens = Lens::new(w, h, fov);
                for v in [[0.008, -0.007, 0.02], [-0.01, 0.01, -0.01]] {
                    let m = Rotation::from_vector(v).matrix();
                    let fit = lens.fit(&m, 1.).unwrap();
                    assert!(lens.contains(&m, fit));
                    assert!(!lens.contains(&m, fit + 0.00001));
                    assert_eq!(lens.fit(&m, fit).unwrap(), fit);
                }
            }
        }
        let m = Rotation::from_vector([0.1, 0., 0.]).matrix();
        assert!(Lens::new(1920., 1080., 25.).fit(&m, 1.).is_err());
    }
}
