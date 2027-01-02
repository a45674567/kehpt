//! Point Colour v1. Match repaired sRGB before any layer is applied.
//! The three radii are independent, with hue measured on a circle.
use super::*;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Range {
    version: u8,
    samples: Vec<[u8; 3]>,
    exclude: Vec<[u8; 3]>,
    hue: u8,
    saturation: u8,
    luminance: u8,
    feather: u8,
    shift: [i16; 3],
}

impl Range {
    pub(super) fn valid(&self) -> bool {
        self.version == 1
            && (1..=5).contains(&self.samples.len())
            && self.exclude.len() <= 5
            && (1..=180).contains(&self.hue)
            && (1..=100).contains(&self.saturation)
            && (1..=100).contains(&self.luminance)
            && self.feather <= 100
            && (-180..=180).contains(&self.shift[0])
            && self.shift[1..].iter().all(|s| (-100..=100).contains(s))
            && self
                .samples
                .iter()
                .enumerate()
                .all(|(i, s)| !self.samples[..i].contains(s))
            && self
                .exclude
                .iter()
                .enumerate()
                .all(|(i, s)| !self.samples.contains(s) && !self.exclude[..i].contains(s))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Hsl {
    hue: f32,
    saturation: f32,
    light: f32,
}

pub(super) fn convert(rgb: [u8; 3]) -> Hsl {
    Hsl::new(rgb.map(|c| f32::from(c) / 255.))
}

impl Hsl {
    fn new([r, g, b]: [f32; 3]) -> Self {
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        let chroma = hi - lo;
        let light = (hi + lo) * 0.5;
        if chroma == 0. {
            return Self {
                hue: 0.,
                saturation: 0.,
                light,
            };
        }
        let sector = if hi == r {
            (g - b) / chroma
        } else if hi == g {
            2. + (b - r) / chroma
        } else {
            4. + (r - g) / chroma
        };
        Self {
            hue: sector.rem_euclid(6.) * 60.,
            saturation: (chroma / (1. - (2. * light - 1.).abs())).min(1.),
            light,
        }
    }

    fn rgb(self) -> [f32; 3] {
        let c = (1. - (2. * self.light - 1.).abs()) * self.saturation;
        let sector = self.hue.rem_euclid(360.) / 60.;
        let x = c * (1. - (sector % 2. - 1.).abs());
        let channels = match sector as u8 {
            0 => [c, x, 0.],
            1 => [x, c, 0.],
            2 => [0., c, x],
            3 => [0., x, c],
            4 => [x, 0., c],
            _ => [c, 0., x],
        };
        channels.map(|v| v + (self.light - c * 0.5))
    }
}

pub(super) struct Selection {
    samples: Vec<Hsl>,
    exclude: Vec<Hsl>,
    scale: [f32; 3],
    feather: f32,
    shift: [f32; 3],
}

impl Selection {
    pub(super) fn new(range: &Range) -> Self {
        Self {
            samples: range.samples.iter().copied().map(convert).collect(),
            exclude: range.exclude.iter().copied().map(convert).collect(),
            scale: [
                1. / f32::from(range.hue),
                100. / f32::from(range.saturation),
                100. / f32::from(range.luminance),
            ],
            feather: f32::from(range.feather) / 100.,
            shift: range.shift.map(f32::from),
        }
    }

    fn distance(&self, pixel: Hsl, samples: &[Hsl]) -> f32 {
        let mut best = f32::INFINITY;
        for sample in samples {
            // Greys have no hue. Do not let a red sample select neutral pixels.
            if (pixel.saturation == 0.) != (sample.saturation == 0.) {
                continue;
            }
            let angle = (pixel.hue - sample.hue).abs();
            let h = angle.min(360. - angle) * self.scale[0];
            let s = (pixel.saturation - sample.saturation).abs() * self.scale[1];
            let l = (pixel.light - sample.light).abs() * self.scale[2];
            best = best.min(h.max(s).max(l));
        }
        best
    }

    pub(super) fn weight(&self, pixel: Hsl) -> f32 {
        let d = self.distance(pixel, &self.samples);
        if d > 1. {
            return 0.;
        }
        let edge = if self.feather == 0. {
            1.
        } else {
            smooth((1. - d) / self.feather)
        };
        if self.exclude.is_empty() {
            return edge;
        }
        // Split overlap by relative distance. A close exclusion must not
        // wipe out the original sample even with wide colour limits.
        let away = self.distance(pixel, &self.exclude);
        if away > 1. {
            return edge;
        }
        if self.feather == 0. || d + away == 0. {
            return if d < away { edge } else { 0. };
        }
        let relative = (away - d) / (away + d);
        let keep = smooth(0.5 + 0.5 * relative / self.feather);
        edge * (1. - (1. - keep) * smooth((1. - away) / self.feather))
    }

    pub(super) fn adjust(&self, rgb: [f32; 3], amount: f32) -> [f32; 3] {
        if self.shift == [0.; 3] {
            return rgb;
        }
        // Work on the accumulated local result, retaining over-range
        // highlights for subsequent layers. Blend once in linear light.
        let peak = rgb.into_iter().fold(1., f32::max);
        let mut hsl = Hsl::new(rgb.map(|c| {
            let v = c.max(0.) / peak;
            if v <= 0.0031308 {
                12.92 * v
            } else {
                1.055 * v.powf(1. / 2.4) - 0.055
            }
        }));
        let shift = |v: f32, s: f32| v + (if s > 0. { 1. - v } else { v }) * s / 100.;
        if hsl.saturation > 0. {
            hsl.hue += self.shift[0];
            hsl.saturation = shift(hsl.saturation, self.shift[1]);
        }
        hsl.light = shift(hsl.light, self.shift[2]);
        let target = hsl.rgb().map(|v| {
            let linear = if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            };
            linear * peak
        });
        std::array::from_fn(|i| rgb[i] + (target[i] - rgb[i]) * amount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mask() -> Value {
        json!({"shape":"colour","invert":false,"feather":55,"exposure":0.,"saturation":0,
            "point_colour":{"version":1,"samples":[[255,0,0]],"exclude":[],"hue":30,"saturation":50,
            "luminance":40,"feather":50,"shift":[120,0,0]}})
    }

    #[test]
    fn versioned_samples_round_trip_and_fail_closed() {
        let mut layer = mask();
        layer["point_colour"]["exclude"] = json!([[255, 55, 0]]);
        let row = json!({"gradients":[layer]});
        assert!(read(&row).is_err());
        assert_eq!(json!(portable(&row).unwrap()), row["gradients"]);
        for (field, bad) in [
            ("version", json!(2)),
            ("hue", json!(181)),
            ("hue", json!(0)),
            ("luminance", json!(101)),
            ("saturation", json!(0)),
            ("feather", json!(101)),
            ("samples", json!([])),
            ("samples", json!([[1, 2, 3], [1, 2, 3]])),
            ("exclude", json!([[255, 0, 0]])),
            ("exclude", json!([[1, 2, 3], [1, 2, 3]])),
            (
                "exclude",
                json!((0..6).map(|i| [i, 0, 0]).collect::<Vec<_>>()),
            ),
            ("shift", json!([-181, 0, 0])),
            ("shift", json!([0, 101, 0])),
            ("extra", json!(1)),
        ] {
            let mut invalid = row.clone();
            invalid["gradients"][0]["point_colour"][field] = bad;
            assert!(portable(&invalid).is_err(), "{field}");
        }
        layer["colour"] = json!({"samples":[[255,0,0]],"tolerance":12,"fade":14});
        assert!(portable(&json!({"gradients":[layer]})).is_err());
    }

    #[test]
    fn wrap_and_each_feather_share_the_same_neutral_safe_weights() {
        let mut range: Range = serde_json::from_value(mask()["point_colour"].clone()).unwrap();
        let pick = Selection::new(&range);
        let red = convert([255, 0, 0]);
        for pixel in [
            Hsl { hue: 337.5, ..red },
            Hsl { hue: 22.5, ..red },
            Hsl {
                saturation: 0.625,
                ..red
            },
            Hsl { light: 0.8, ..red },
        ] {
            assert!((pick.weight(pixel) - 0.5).abs() < 1e-5);
        }
        for i in 0..=255 {
            assert_eq!(pick.weight(convert([i; 3])), 0.);
        }
        range.exclude.push([255, 32, 0]);
        range.samples.push([0, 0, 255]);
        let pick = Selection::new(&range);
        assert_eq!(pick.weight(red), 1.);
        assert_eq!(pick.weight(convert([255, 32, 0])), 0.);
        assert_eq!(pick.weight(convert([0, 0, 255])), 1.);
        assert!((pick.weight(convert([255, 16, 0])) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn scopes_and_overlay_match_and_a_spatial_mask_protects_identical_colours() {
        let mut layer = mask();
        layer["shape"] = json!("linear");
        layer["start"] = json!([0.3, 0.5]);
        layer["end"] = json!([0.7, 0.5]);
        let layers = portable(&json!({"gradients":[layer]})).unwrap();
        let input = RgbImage::from_fn(8200, 2, |_, y| {
            image::Rgb(if y == 0 { [255, 0, 0] } else { [255, 255, 255] })
        });
        let mut preview = input.clone();
        let selection = apply_with_selection(&mut preview, &layers, 0).unwrap();
        let mut overlay = input.clone();
        apply(&mut overlay, &layers, Some(0)).unwrap();
        let mut export = input.clone();
        apply(&mut export, &layers, None).unwrap();
        assert!(preview == export);
        assert_eq!(export[(0, 0)].0, [0, 255, 0]);
        assert_eq!(export[(8199, 0)].0, [255, 0, 0]);
        assert!(selection.pixels().any(|p| p[0] > 0 && p[0] < 255));
        for (x, y, w) in selection.enumerate_pixels() {
            assert_eq!(overlay[(x, y)].0, [w[0]; 3]);
            if w[0] == 0 {
                assert_eq!(export[(x, y)], input[(x, y)]);
            }
            if y == 1 {
                assert_eq!(w[0], 0);
            }
        }
    }

    #[test]
    fn colour_shifts_respect_opacity_and_float_precision() {
        let mut layer = mask();
        for (shift, expected) in [
            ([0, 0, 0], [255, 0, 0]),
            ([0, -100, 0], [128, 128, 128]),
            ([0, 0, 100], [255; 3]),
            ([0, 0, -100], [0; 3]),
            ([-120, 0, 0], [0, 0, 255]),
        ] {
            layer["point_colour"]["shift"] = json!(shift);
            let mut rgb = RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
            apply(
                &mut rgb,
                &portable(&json!({"gradients":[layer]})).unwrap(),
                None,
            )
            .unwrap();
            let pixel = rgb[(0, 0)].0;
            if shift[1] == -100 {
                // HSL lightness 0.5 lies halfway between byte values.
                assert!(matches!(pixel, [127, 127, 127] | [128, 128, 128]));
            } else {
                assert_eq!(pixel, expected);
            }
        }
        layer["opacity"] = json!(0);
        let mut rgb = RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]));
        apply(
            &mut rgb,
            &portable(&json!({"gradients":[layer]})).unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(rgb[(0, 0)].0, [255, 0, 0]);
    }
}
