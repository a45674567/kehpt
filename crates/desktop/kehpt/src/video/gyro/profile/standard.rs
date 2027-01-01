//! OpenCV's standard pinhole model in normalised camera coordinates.
//! The optional terms use OpenCV's rational radial and thin-prism ordering.
use anyhow::{ensure, Result};

pub(super) struct Standard {
    numerator: [f64; 3],
    denominator: [f64; 3],
    tangential: [f64; 2],
    prism: [f64; 4],
}

fn polynomial([a, b, c]: [f64; 3], z: f64) -> f64 {
    1. + z * (a + z * (b + z * c))
}

impl Standard {
    pub(super) fn new(coeffs: &[f64]) -> Result<Self> {
        ensure!(matches!(coeffs.len(), 4|5|8|12),
            "OpenCV Standard calibration needs 4, 5, 8 or 12 coefficients. Sensor tilt is unsupported.");
        let mut k = [0.; 12];
        k[..coeffs.len()].copy_from_slice(coeffs);
        let [k1, k2, p1, p2, k3, k4, k5, k6, s1, s2, s3, s4] = k;
        Ok(Self {
            numerator: [k1, k2, k3],
            denominator: [k4, k5, k6],
            tangential: [p1, p2],
            prism: [s1, s2, s3, s4],
        })
    }

    pub(super) fn project(&self, x: f64, y: f64) -> (f64, f64) {
        let [p1, p2] = self.tangential;
        let [s1, s2, s3, s4] = self.prism;
        let z = x * x + y * y;
        let gain = polynomial(self.numerator, z) / polynomial(self.denominator, z);
        let shared = gain + 2. * (p2 * x + p1 * y);
        (
            x * shared + z * (p2 + s1 + z * s2),
            y * shared + z * (p1 + s3 + z * s4),
        )
    }

    // Bound the entire image, including between samples. A denominator
    // pole or a fold inside the image is unsafe even if all corners fit.
    pub(super) fn fits(&self, x: f64, y: f64, limit_x: f64, limit_y: f64) -> bool {
        let [p1, p2] = self.tangential.map(f64::abs);
        let [s1, s2, s3, s4] = self.prism.map(f64::abs);
        const RINGS: usize = 1024;
        let step = (x * x + y * y) / RINGS as f64;
        for i in 0..RINGS {
            let lo = i as f64 * step;
            let hi = (i + 1) as f64 * step;
            let n = Bounds::new(self.numerator, lo, hi);
            let d = Bounds::new(self.denominator, lo, hi);
            if n.min <= 1e-8 || d.min <= 1e-8 {
                return false;
            }
            // For z = r² and gain g(z), the radial Jacobian has eigenvalues
            // g and g + 2zg'. Require both to exceed the maximum stretch
            // of the tangential and thin-prism perturbations on this ring.
            let slope = (n.min_derivative / n.max).min(n.min_derivative / n.min);
            let slope = slope - (d.max_derivative / d.min).max(d.max_derivative / d.max);
            let radial_min = n.min / d.max * (1. + 2. * hi * slope.min(0.));
            let r = hi.sqrt();
            let perturbation =
                6. * r * p1.hypot(p2) + 2. * r * (s1 + 2. * hi * s2).hypot(s3 + 2. * hi * s4);
            if radial_min <= perturbation {
                return false;
            }
            let u = x.min(r);
            let v = y.min(r);
            let shared = n.max / d.min + 2. * (p2 * u + p1 * v);
            if u * shared + hi * (p2 + s1 + hi * s2) > limit_x
                || v * shared + hi * (p1 + s3 + hi * s4) > limit_y
            {
                return false;
            }
        }
        true
    }
}

struct Bounds {
    min: f64,
    max: f64,
    min_derivative: f64,
    max_derivative: f64,
}

impl Bounds {
    // Each power is increasing on this non-negative interval. Bound the
    // positive and negative terms separately, including their derivatives.
    fn new(coeffs: [f64; 3], lo: f64, hi: f64) -> Self {
        let positive = coeffs.map(|k| k.max(0.));
        let negative = coeffs.map(|k| k.min(0.));
        let derivative = |[a, b, c]: [f64; 3], z: f64| a + z * (2. * b + 3. * z * c);
        Self {
            min: polynomial(positive, lo) + polynomial(negative, hi) - 1.,
            max: polynomial(positive, hi) + polynomial(negative, lo) - 1.,
            min_derivative: derivative(positive, lo) + derivative(negative, hi),
            max_derivative: derivative(positive, hi) + derivative(negative, lo),
        }
    }
}
