//! Interpret static OpenCV fisheye and standard calibrations in Gyroflow lens JSON.
//! Neither filenames nor untrusted profile strings reach FFmpeg expressions.
use super::*;
use serde::Deserialize;

mod standard;
use standard::Standard;

const MAX_SIZE: u64 = 1024 * 1024;

#[derive(Deserialize, PartialEq)]
struct Size {
    w: u64,
    h: u64,
}

#[derive(Deserialize)]
struct Profile {
    calib_dimension: Size,
    orig_dimension: Option<Size>,
    fisheye_params: Option<Value>,
    calib_params: Option<Value>,
    distortion_model: Option<String>,
    use_opencv_fisheye: Option<bool>,
    use_opencv_standard: Option<bool>,
    is_superview: Option<bool>,
    input_horizontal_stretch: Option<f64>,
    input_vertical_stretch: Option<f64>,
    crop: Option<f64>,
    #[serde(default)]
    asymmetrical: bool,
    digital_lens: Option<Value>,
    digital_lens_params: Option<Value>,
    interpolations: Option<Value>,
}

#[derive(Deserialize)]
struct Parameters {
    camera_matrix: [[f64; 3]; 3],
    distortion_coeffs: Vec<f64>,
    radial_distortion_limit: Option<f64>,
}

enum Distortion {
    Fisheye([f64; 4]),
    Standard(Standard),
}

struct Intrinsics {
    camera_matrix: [[f64; 3]; 3],
    distortion: Distortion,
    radial_distortion_limit: Option<f64>,
}

pub(super) struct Lens {
    pub fov: f64,
    model: Intrinsics,
    size: Size,
    pub hash: String,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        !path.is_symlink() && path.is_file(),
        "Choose a local Gyroflow lens profile"
    );
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_SIZE + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_SIZE,
        "Choose a lens profile up to 1 MiB"
    );
    Ok(data)
}

pub(super) fn verify(path: &Path, hash: &Value) -> Result<()> {
    ensure!(
        format!("{:x}", Sha256::digest(read(path)?)) == *hash,
        "The lens profile changed during rendering"
    );
    Ok(())
}

impl Profile {
    fn intrinsics(self) -> Result<Intrinsics> {
        // Current Gyroflow stores both models in fisheye_params. Older
        // profiles used separate flags and a second block for standard lenses.
        let standard = match self.distortion_model.as_deref() {
            None => self.use_opencv_standard == Some(true),
            Some("opencv_fisheye") => false,
            Some("opencv_standard") => true,
            _ => anyhow::bail!("Choose an OpenCV fisheye or standard lens profile"),
        };
        ensure!(
            self.use_opencv_fisheye != Some(standard)
                && self.use_opencv_standard != Some(!standard),
            "Lens model and calibration flags disagree"
        );
        let block = if standard && self.distortion_model.is_none() {
            self.calib_params
        } else {
            self.fisheye_params
        };
        let params: Parameters = serde_json::from_value(block.context("Missing lens calibration")?)
            .context("Check the lens camera matrix and distortion coefficients")?;
        ensure!(
            params.distortion_coeffs.iter().all(|k| k.abs() <= 100.),
            "Invalid lens distortion coefficients"
        );
        let distortion = if standard {
            Distortion::Standard(Standard::new(&params.distortion_coeffs)?)
        } else {
            Distortion::Fisheye(
                params
                    .distortion_coeffs
                    .try_into()
                    .map_err(|_| anyhow::anyhow!("Fisheye calibration needs four coefficients"))?,
            )
        };
        Ok(Intrinsics {
            camera_matrix: params.camera_matrix,
            distortion,
            radial_distortion_limit: params.radial_distortion_limit,
        })
    }
}

impl Lens {
    pub(super) fn name(&self) -> &'static str {
        match self.model.distortion {
            Distortion::Fisheye(_) => "opencv_fisheye",
            Distortion::Standard(_) => "opencv_standard",
        }
    }

    pub(super) fn load(path: &Path, width: u64, height: u64) -> Result<Self> {
        let data = read(path)?;
        let profile: Profile = serde_json::from_slice(&data).context(
            "Choose a Gyroflow profile with a camera matrix and distortion coefficients",
        )?;
        let size = Size {
            w: width,
            h: height,
        };
        ensure!(
            profile.calib_dimension == size
                && profile.orig_dimension.as_ref().is_none_or(|s| s == &size),
            "Lens profile dimensions do not match this {width} × {height} clip. Choose the profile for this recording mode."
        );
        let scales = [
            profile.input_horizontal_stretch,
            profile.input_vertical_stretch,
            profile.crop,
        ];
        ensure!(
            profile.is_superview != Some(true)
                && !profile.asymmetrical
                && profile.digital_lens.is_none()
                && profile.digital_lens_params.is_none()
                && profile.interpolations.is_none()
                && scales.into_iter().flatten().all(|v| v == 1.),
            "Choose a fixed OpenCV profile without asymmetry, digital lens, stretching, cropping or interpolation"
        );
        let model = profile.intrinsics()?;
        let (w, h) = (width as f64, height as f64);
        model.validate(w, h)?;
        let fov = model.field(w, h)?;
        Ok(Self {
            fov,
            model,
            size,
            hash: format!("{:x}", Sha256::digest(&data)),
        })
    }
}

impl Intrinsics {
    fn validate(&self, w: f64, h: f64) -> Result<()> {
        let [[fx, skew, cx], [cross, fy, cy], last] = self.camera_matrix;
        ensure!(
            skew == 0. && cross == 0. && last == [0., 0., 1.]
                && (0.05 * w..=5. * w).contains(&fx)
                && (0.05 * w..=5. * w).contains(&fy)
                && (0.2 * w..=0.8 * w).contains(&cx)
                && (0.2 * h..=0.8 * h).contains(&cy)
                && self.radial_distortion_limit.is_none_or(|r| r > 0.),
            "Invalid or unsupported lens calibration. Check focal lengths, centre and distortion coefficients."
        );
        Ok(())
    }

    // The distorted image of a rectangle can bow out along an edge. Bound
    // the whole ray cone in concentric rings, not only the four corners.
    fn fits(&self, w: f64, h: f64, fov: f64) -> bool {
        let [[fx, _, cx], [_, fy, cy], _] = self.camera_matrix;
        let limit_x = (cx.min(w - 1. - cx) - 2.) / fx;
        let limit_y = (cy.min(h - 1. - cy) - 2.) / fy;
        let x = (fov.to_radians() * 0.5).tan();
        let y = x * h / w;
        let edge = x.hypot(y);
        if self.radial_distortion_limit.is_some_and(|r| edge > r) {
            return false;
        }
        let coeffs = match &self.distortion {
            Distortion::Standard(model) => return model.fits(x, y, limit_x, limit_y),
            Distortion::Fisheye(coeffs) => coeffs,
        };
        let max = edge.atan();
        const STEPS: usize = 1024;
        let mut lower = 0.0_f64;
        for i in 1..=STEPS {
            let upper = max * i as f64 / STEPS as f64;
            let mut slope = 1.;
            let mut ratio = 1.;
            let mut power = upper * upper;
            let mut floor = lower * lower;
            for (j, k) in coeffs.iter().enumerate() {
                // Lower bound on the derivative of the radial polynomial.
                slope += (3 + 2 * j) as f64 * k * if *k < 0. { power } else { floor };
                ratio += k * power;
                power *= upper * upper;
                floor *= lower * lower;
            }
            if slope <= 0. {
                return false;
            }
            let radius = upper * ratio;
            let inner = lower.tan().max(f64::EPSILON);
            if radius * (x / inner).min(1.) > limit_x || radius * (y / inner).min(1.) > limit_y {
                return false;
            }
            lower = upper;
        }
        true
    }

    fn field(&self, w: f64, h: f64) -> Result<f64> {
        let (mut low, mut high) = (15., 120.);
        ensure!(
            self.fits(w, h, low),
            "No usable rectilinear view for this profile"
        );
        if self.fits(w, h, high) {
            return Ok(high);
        }
        for _ in 0..20 {
            let mid = (low + high) * 0.5;
            if self.fits(w, h, mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
        Ok(low)
    }

    // Inverse map from a rectilinear ray into the calibrated sensor plane.
    fn project(&self, x: f64, y: f64) -> (f64, f64) {
        let [[fx, _, cx], [_, fy, cy], _] = self.camera_matrix;
        let [a, b, c, d] = match &self.distortion {
            Distortion::Standard(model) => {
                let (u, v) = model.project(x, y);
                return (cx + fx * u, cy + fy * v);
            }
            Distortion::Fisheye(coeffs) => *coeffs,
        };
        let radius = x.hypot(y);
        if radius == 0. {
            return (cx, cy);
        }
        let theta = radius.atan();
        let z = theta * theta;
        let gain = theta / radius * (1. + z * (a + z * (b + z * (c + z * d))));
        (cx + fx * x * gain, cy + fy * y * gain)
    }
}

impl Lens {
    // FFmpeg remap takes integer pixel coordinates. Sample a bicubic enlargement
    // for subpixel precision while limiting the intermediate size on long edges.
    // Each static plane is read once and retained for the full clip.
    pub(super) fn maps(&self, stage: &Path) -> Result<String> {
        let Size { w, h } = self.size;
        let factor = if w * h <= 2_100_000 {
            3
        } else if w * h <= 9_000_000 {
            2
        } else {
            1
        };
        let open = |name: &str| -> Result<_> {
            let mut file = BufWriter::new(File::create_new(stage.join(name))?);
            writeln!(file, "P5\n{w} {h}\n65535")?;
            Ok(file)
        };
        let mut xs = open("lens-x.pgm")?;
        let mut ys = open("lens-y.pgm")?;
        let step = 2. * (self.fov.to_radians() * 0.5).tan() / w as f64;
        let encode = |p: f64| (((p + 0.5) * f64::from(factor) - 0.5).round() as u16).to_be_bytes();
        for j in 0..h {
            let y = (j as f64 + 0.5 - h as f64 / 2.) * step;
            for i in 0..w {
                let x = (i as f64 + 0.5 - w as f64 / 2.) * step;
                let (u, v) = self.model.project(x, y);
                ensure!(
                    (0.0..w as f64).contains(&u) && (0.0..h as f64).contains(&v),
                    "Lens calibration mapped outside the image"
                );
                xs.write_all(&encode(u))?;
                ys.write_all(&encode(v))?;
            }
        }
        xs.flush()?;
        ys.flush()?;
        // Both stills have only one timestamp (zero). A whole-second time base
        // avoids framesync rescaling variable-rate video durations to 25 fps.
        let endian = if cfg!(target_endian = "little") {
            "le"
        } else {
            "be"
        };
        Ok(format!(
            concat!(
                "scale=iw*{n}:ih*{n}:flags=bicubic,format=yuv444p[full];",
                "movie=lens-x.pgm:f=pgm_pipe:dec_threads=1,format=gray16{endian},settb=expr=1[lx];",
                "movie=lens-y.pgm:f=pgm_pipe:dec_threads=1,format=gray16{endian},settb=expr=1[ly];",
                "[full][lx][ly]remap,setsar=1"
            ),
            n = factor,
            endian = endian
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Value {
        json!({"name":"do not use in a filter:movie=/tmp/test",
            "calib_dimension":{"w":640,"h":360},
            "orig_dimension":{"w":640,"h":360},
            "distortion_model":null,
            "fisheye_params":{"camera_matrix":[[290,0,324],[0,292,186],[0,0,1]],
                "distortion_coeffs":[-0.03,0.008,-0.002,0.001]}})
    }
    fn put(path: &Path, doc: &Value) {
        std::fs::write(path, serde_json::to_vec(doc).unwrap()).unwrap();
    }
    #[test]
    fn full_cone_fits_an_off_centre_lens_including_curved_edges() {
        let profile: Profile = serde_json::from_value(data()).unwrap();
        let model = profile.intrinsics().unwrap();
        let fov = model.field(640., 360.).unwrap();
        assert!((80.0..110.0).contains(&fov));
        assert!(!model.fits(640., 360., fov + 0.01));
        let step = (fov.to_radians() / 2.).tan() / 320.;
        for y in 0..360 {
            for x in 0..640 {
                let u = (x as f64 - 319.5) * step;
                let v = (y as f64 - 179.5) * step;
                let r = u.hypot(v);
                let t = r.atan();
                let gain = (t - 0.03 * t.powi(3) + 0.008 * t.powi(5) - 0.002 * t.powi(7)
                    + 0.001 * t.powi(9))
                    / r;
                assert!((2.0..=637.0).contains(&(324. + 290. * u * gain)));
                assert!((2.0..=357.0).contains(&(186. + 292. * v * gain)));
            }
        }
    }

    #[test]
    fn standard_projection_matches_opencv_and_keeps_every_pixel_inside() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("standard.json");
        let k = [
            -0.18, 0.065, 0.007, -0.012, 0.008, 0.024, 0.01, -0.002, 0.004, -0.003, -0.005, 0.002,
        ];
        // OpenCV 4.10 cv::projectPoints for two off-axis rays with
        // identity pose and each supported prefix of the same calibration.
        for (count, a, b) in [
            (
                4,
                (169.5111430744, 22.08205353185),
                (34.50615360512, 112.109017344512),
            ),
            (
                5,
                (169.7364553862221, 21.95663812931792),
                (34.39551713616528, 112.1967362591832),
            ),
            (
                8,
                (168.2051561048319, 22.80900395974928),
                (35.44127953055489, 111.36759607506),
            ),
            (
                12,
                (168.3540933688319, 22.52903998174928),
                (35.5886584847949, 111.11730709458),
            ),
        ] {
            put(
                &p,
                &json!({"distortion_model":"opencv_standard",
                "calib_dimension":{"w":192,"h":128},
                "fisheye_params":{"camera_matrix":[[112,0,98.3],[0,111,61.7],[0,0,1]],
                "distortion_coeffs":&k[..count]}}),
            );
            let lens = Lens::load(&p, 192, 128).unwrap();
            assert_eq!(lens.name(), "opencv_standard");
            assert!((65.0..95.0).contains(&lens.fov));
            for (x, y, expected) in [(0., 0., (98.3, 61.7)), (0.73, -0.41, a), (-0.6, 0.48, b)] {
                let (u, v) = lens.model.project(x, y);
                assert!((u - expected.0).abs() < 1e-10 && (v - expected.1).abs() < 1e-10);
            }
            let step = (lens.fov.to_radians() * 0.5).tan() / 96.;
            for j in 0..128 {
                for i in 0..192 {
                    let (u, v) = lens
                        .model
                        .project((i as f64 - 95.5) * step, (j as f64 - 63.5) * step);
                    assert!((2.0..=189.0).contains(&u) && (2.0..=125.0).contains(&v));
                }
            }
        }
    }

    #[test]
    fn standard_requires_consistent_model_and_complete_coefficients() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("legacy.json");
        let mut doc = data();
        doc["use_opencv_fisheye"] = json!(false);
        doc["use_opencv_standard"] = json!(true);
        put(&p, &doc);
        assert!(Lens::load(&p, 640, 360).is_err());
        doc["calib_params"] = doc["fisheye_params"].take();
        put(&p, &doc);
        let lens = Lens::load(&p, 640, 360).unwrap();
        assert_eq!(lens.name(), "opencv_standard");
        for (field, invalid) in [
            ("use_opencv_fisheye", json!(true)),
            ("distortion_model", json!("opencv_fisheye")),
            ("is_superview", json!(true)),
        ] {
            let mut bad = doc.clone();
            bad[field] = invalid;
            put(&p, &bad);
            assert!(Lens::load(&p, 640, 360).is_err());
        }
        for n in [0, 1, 2, 3, 6, 7, 9, 10, 11, 13, 14] {
            doc["calib_params"]["distortion_coeffs"] = json!(vec![0.; n]);
            put(&p, &doc);
            assert!(Lens::load(&p, 640, 360).is_err(), "{n}");
        }
    }

    #[test]
    fn standard_rejects_poles_folds_and_unsupported_radii() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("fold.json");
        let mut doc = data();
        doc["distortion_model"] = json!("opencv_standard");
        for coeffs in [
            json!([-40., 0., 0., 0.]),
            json!([0., 0., 0., 0., 0., -60., 0., 0.]),
            json!([0., 0., 4., 0.]),
            json!([0., 0., 0., 0., 0., 0., 0., 0., 0., 0., 8., 0.]),
        ] {
            doc["fisheye_params"]["distortion_coeffs"] = coeffs;
            put(&p, &doc);
            assert!(Lens::load(&p, 640, 360).is_err());
        }
        doc["fisheye_params"]["distortion_coeffs"] = json!([0., 0., 0., 0.]);
        doc["fisheye_params"]["radial_distortion_limit"] = json!(0.12);
        put(&p, &doc);
        assert!(Lens::load(&p, 640, 360).is_err());
    }

    #[test]
    fn profile_strings_never_reach_filter_and_changes_invalidate_export() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("take.json");
        put(&p, &data());
        let lens = Lens::load(&p, 640, 360).unwrap();
        let filter = lens.maps(dir.path()).unwrap();
        assert!(!filter.contains("/tmp/test") && !filter.contains("take"));
        assert!(lens.maps(dir.path()).is_err());
        let hash = json!(lens.hash);
        verify(&p, &hash).unwrap();
        let mut edited = data();
        edited["name"] = json!("New");
        put(&p, &edited);
        assert!(verify(&p, &hash).is_err());
        std::fs::write(&p, vec![b'x'; MAX_SIZE as usize + 1]).unwrap();
        assert!(Lens::load(&p, 640, 360).is_err());
        #[cfg(unix)]
        {
            put(&p, &data());
            let link = dir.path().join("link.json");
            std::os::unix::fs::symlink(p, &link).unwrap();
            assert!(Lens::load(&link, 640, 360).is_err());
            assert!(verify(&link, &hash).is_err());
        }
    }

    #[test]
    fn mismatched_dynamic_and_degenerate_profiles_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("take.json");
        for (key, value) in [
            ("/orig_dimension/w", json!(800)),
            ("/calib_dimension/h", json!(400)),
            ("/distortion_model", json!("unknown")),
            ("/fisheye_params/camera_matrix/0/0", json!(0)),
            ("/fisheye_params/camera_matrix/1/2", json!(900)),
            ("/fisheye_params/camera_matrix/0/1", json!(0.2)),
            ("/fisheye_params/distortion_coeffs", json!([1, 2, 3])),
            ("/fisheye_params/distortion_coeffs/0", json!(-70)),
        ] {
            let mut doc = data();
            *doc.pointer_mut(key).unwrap() = value;
            put(&p, &doc);
            assert!(Lens::load(&p, 640, 360).is_err(), "{key}");
        }
        for (key, value) in [
            ("crop", json!(0.9)),
            ("input_vertical_stretch", json!(2.)),
            ("digital_lens", json!("warp")),
            ("interpolations", json!({"10":1})),
            ("asymmetrical", json!(true)),
        ] {
            let mut doc = data();
            doc[key] = value;
            put(&p, &doc);
            assert!(Lens::load(&p, 640, 360).is_err(), "{key}");
        }
    }
}
