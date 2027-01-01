//! A conservative second pass for candidate duplicates. Use the first frame
//! of a burst as a stable reference even when neighbouring frames drift.
use image::{imageops, RgbImage};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Signature {
    aspect: f64,
    cells: [[u8; 3]; 25],
}

/// The first test that split a candidate from its reference. Values describe
/// the small sRGB previews, never a judgement about the photographer's intent.
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Difference {
    #[serde(rename = "aspect ratio")]
    Aspect {
        reference_ratio: f64,
        candidate_ratio: f64,
    },
    Colour {
        mean_chroma: f64,
    },
    Brightness {
        delta: f64,
    },
    Composition {
        residual: f64,
        changed_cells: usize,
    },
}
impl Difference {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Aspect { .. } => "aspect ratio",
            Self::Colour { .. } => "colour",
            Self::Brightness { .. } => "brightness",
            Self::Composition { .. } => "composition",
        }
    }
}

impl Signature {
    pub fn measure(image: &RgbImage) -> Self {
        let grid = imageops::thumbnail(image, 5, 5);
        Self {
            aspect: f64::from(image.width()) / f64::from(image.height()),
            cells: std::array::from_fn(|i| grid.get_pixel((i % 5) as u32, (i / 5) as u32).0),
        }
    }
    pub fn difference(&self, other: &Self) -> Option<Difference> {
        if self.aspect.max(other.aspect) > self.aspect.min(other.aspect) * 1.06 {
            return Some(Difference::Aspect {
                reference_ratio: self.aspect,
                candidate_ratio: other.aspect,
            });
        }
        let mut luminance = [0.; 25];
        let mut chroma = 0.;
        for ((a, b), delta) in self.cells.iter().zip(&other.cells).zip(&mut luminance) {
            let [r, g, b]: [f64; 3] = std::array::from_fn(|i| f64::from(a[i]) - f64::from(b[i]));
            *delta = 0.299 * r + 0.587 * g + 0.114 * b;
            chroma += (r - g).abs().max((b - g).abs());
        }
        let mean = luminance.iter().sum::<f64>() / 25.;
        // These thresholds describe changes in the sRGB preview. They are
        // deliberately insensitive to mild jitter, noise and small WB shifts.
        if chroma / 25. > 32. {
            return Some(Difference::Colour {
                mean_chroma: chroma / 25.,
            });
        }
        if mean.abs() > 36. {
            return Some(Difference::Brightness { delta: -mean });
        }
        let residuals = luminance.map(|v| (v - mean).abs());
        let residual = residuals.iter().sum::<f64>() / 25.;
        let changed_cells = residuals.iter().filter(|&&d| d > 75.).count();
        if residual > 24. || changed_cells >= 4 {
            return Some(Difference::Composition {
                residual,
                changed_cells,
            });
        }
        None
    }
}

#[test]
fn changes_are_measured_against_the_burst_origin() {
    use image::Rgb;
    let patch = |rgb| Signature::measure(&RgbImage::from_pixel(50, 50, Rgb(rgb)));
    let anchor = patch([110; 3]);
    assert_eq!(anchor.difference(&patch([115, 105, 104])), None);
    assert_eq!(
        anchor.difference(&patch([160; 3])),
        Some(Difference::Brightness { delta: 50. })
    );
    assert_eq!(
        anchor.difference(&patch([90, 100, 155])),
        Some(Difference::Colour { mean_chroma: 55. })
    );
    let crop = Signature::measure(&RgbImage::new(4, 2));
    assert_eq!(
        anchor.difference(&crop),
        Some(Difference::Aspect {
            reference_ratio: 1.,
            candidate_ratio: 2.
        })
    );
    let layout = Signature::measure(&RgbImage::from_fn(100, 100, |x, _| {
        Rgb([if x < 50 { 15 } else { 205 }; 3])
    }));
    assert!(matches!(
        anchor.difference(&layout),
        Some(Difference::Composition {
            changed_cells: 20,
            ..
        })
    ));
}
