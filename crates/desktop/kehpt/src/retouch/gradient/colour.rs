//! Evaluate each source pixel once in Lab, then compare with the closest
//! sampled swatch. The saved values are ordinary, portable sRGB triples.
use super::*;
use crate::photo::lab;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Range {
    samples: Vec<[u8; 3]>,
    tolerance: u8,
    fade: u8,
}

impl Range {
    pub(super) fn valid(&self) -> bool {
        (1..=5).contains(&self.samples.len())
            && self.tolerance <= 100
            && self.fade <= 100
            && self
                .samples
                .iter()
                .enumerate()
                .all(|(i, s)| !self.samples[..i].contains(s))
    }
}

pub(super) struct Selection {
    samples: Vec<[f32; 3]>,
    radius: f32,
    fade: f32,
}

pub(super) fn convert(rgb: [u8; 3]) -> [f32; 3] {
    lab(rgb).map(|v| v as f32)
}

impl Selection {
    pub(super) fn new(range: &Range) -> Self {
        Self {
            samples: range.samples.iter().copied().map(convert).collect(),
            radius: range.tolerance as f32,
            fade: range.fade as f32,
        }
    }

    pub(super) fn weight(&self, [l, a, b]: [f32; 3]) -> f32 {
        let mut nearest = f32::INFINITY;
        for &[sl, sa, sb] in &self.samples {
            let d = (sl - l).powi(2) + (sa - a).powi(2) + (sb - b).powi(2);
            if d <= self.radius * self.radius {
                return 1.;
            }
            nearest = nearest.min(d);
        }
        if self.fade == 0. || nearest >= (self.radius + self.fade).powi(2) {
            0.
        } else {
            smooth(1. - (nearest.sqrt() - self.radius) / self.fade)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mask() -> Value {
        json!({"shape":"colour","colour":{"samples":[[150,50,30],[0,32,190]],"tolerance":2,"fade":4},
            "invert":false,"feather":55,"exposure":1.,"saturation":0})
    }

    #[test]
    fn only_portable_valid_distinct_swatches_are_accepted() {
        let mut g = mask();
        let row = json!({"gradients":[g]});
        assert!(read(&row).is_err());
        assert_eq!(json!(portable(&row).unwrap()), row["gradients"]);
        for samples in [
            json!([]),
            json!([[256, 0, 0]]),
            json!([[1, 2]]),
            json!([[1, 2, 3], [1, 2, 3]]),
            json!((0..6).map(|i| [i, 0, 0]).collect::<Vec<_>>()),
        ] {
            g["colour"]["samples"] = samples;
            assert!(portable(&json!({"gradients":[g]})).is_err());
        }
        for key in ["tolerance", "fade"] {
            let mut bad = mask();
            bad["colour"][key] = json!(101);
            assert!(portable(&json!({"gradients":[bad]})).is_err());
        }
        g["colour"] = Value::Null;
        assert!(portable(&json!({"gradients":[g]})).is_err());
    }

    #[test]
    fn nearest_swatch_has_full_weight_and_a_smooth_transition() {
        let mut pick = Selection {
            samples: vec![[40., 0., 0.], [65., 1., 1.]],
            radius: 2.,
            fade: 4.,
        };
        assert_eq!(pick.weight([40., 0., 0.]), 1.);
        assert_eq!(pick.weight([65., 1., 3.]), 1.);
        assert_eq!(pick.weight([65., 1., 5.]), 0.5);
        assert_eq!(pick.weight([40., 6., 0.]), 0.);
        pick.fade = 0.;
        assert_eq!(pick.weight([40., 2., 0.]), 1.);
        assert_eq!(pick.weight([40., 2.1, 0.]), 0.);
    }

    #[test]
    fn sampled_and_limited_selections_use_the_same_ungraded_pixels() {
        let input = RgbImage::from_fn(8195, 1, |x, _| {
            image::Rgb(match x % 3 {
                0 => [150, 50, 30],
                1 => [0, 32, 190],
                _ => [60, 150, 60],
            })
        });
        let inspect = |g: &Value| {
            let mut im = input.clone();
            apply(
                &mut im,
                &portable(&json!({"gradients":[g]})).unwrap(),
                Some(0),
            )
            .unwrap();
            im
        };
        let mut g = mask();
        let full = inspect(&g);
        for (i, p) in full.pixels().enumerate() {
            assert_eq!(p[0], if i % 3 == 2 { 0 } else { 255 });
        }
        g["luminance"] = json!({"low":30,"high":100,"fade":0});
        let limited = inspect(&g);
        assert_eq!(limited[(0, 0)][0], 255);
        assert_eq!(limited[(1, 0)][0], 0);
        g["shape"] = json!("linear");
        g["start"] = json!([0.25, 0.5]);
        g["end"] = json!([0.75, 0.5]);
        g["invert"] = json!(true);
        let intersect = inspect(&g);
        assert_eq!(intersect[(0, 0)][0], 0);
        assert_eq!(intersect[(8190, 0)][0], 255);
        assert_eq!(intersect[(8191, 0)][0], 0);
        assert_eq!(intersect[(8192, 0)][0], 0);
        let mut im = input.clone();
        let mut inverse = mask();
        inverse["exposure"] = json!(-1.);
        apply(
            &mut im,
            &portable(&json!({"gradients":[mask(),inverse]})).unwrap(),
            None,
        )
        .unwrap();
        assert!(im == input);
    }
}
