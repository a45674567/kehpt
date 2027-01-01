//! Display-only mask views. None of these options belong to a photo recipe.
use super::*;
use image::{GrayImage, RgbImage};
use rayon::prelude::*;
use std::sync::LazyLock;

#[derive(clap::Args)]
pub(super) struct Options {
    #[arg(long)]
    overlay: Option<usize>,
    #[arg(long, value_enum, requires = "overlay")]
    mask_view: Option<Mode>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Mode {
    Tint,
    Mask,
    Black,
    White,
}

#[derive(Clone, Copy)]
pub(super) struct View {
    pub index: usize,
    mode: Mode,
}

impl Options {
    pub fn view(self) -> Option<View> {
        self.overlay.map(|index| View {
            index,
            mode: self.mask_view.unwrap_or(Mode::Tint),
        })
    }
}

// Precompute the linear-light blend for each 8-bit channel and coverage.
// Keep tinted preview arithmetic identical to existing projects.
fn blend_table(background: f64) -> Vec<[u8; 256]> {
    (0..=255)
        .map(|n| {
            let a = f64::from(n) / 255.;
            std::array::from_fn(|c| edit::srgb(edit::linear(c as u8) * a + background * (1. - a)))
        })
        .collect()
}

static BLACK: LazyLock<Vec<[u8; 256]>> = LazyLock::new(|| blend_table(0.));
static WHITE: LazyLock<Vec<[u8; 256]>> = LazyLock::new(|| blend_table(1.));

impl View {
    pub fn render(
        self,
        photo: &mut RgbImage,
        layers: &[gradient::Gradient],
        global: &Value,
    ) -> Result<()> {
        if matches!(self.mode, Mode::Mask) {
            // No need to grade or composite the image for a pure coverage view.
            return gradient::apply(photo, &layers[self.index..=self.index], Some(0));
        }
        let selection = gradient::apply_with_selection(photo, layers, self.index)?;
        edit::render(photo, global, None)?;
        self.composite(photo, &selection);
        Ok(())
    }

    fn composite(self, photo: &mut RgbImage, selection: &GrayImage) {
        let table = match self.mode {
            Mode::Black => Some(&*BLACK),
            Mode::White => Some(&*WHITE),
            Mode::Tint => None,
            Mode::Mask => unreachable!(),
        };
        photo
            .as_mut()
            .par_chunks_exact_mut(3)
            .zip_eq(selection.as_raw().par_iter())
            .for_each(|(pixel, &amount)| {
                if let Some(lut) = table {
                    let channel = &lut[amount as usize];
                    for c in pixel {
                        *c = channel[*c as usize];
                    }
                } else {
                    let alpha = f32::from(amount) / 255. * 0.55;
                    for (c, tint) in pixel.iter_mut().zip([255., 44., 92.]) {
                        *c = (f32::from(*c) * (1. - alpha) + tint * alpha).round() as u8;
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn composite_uses_linear_light_and_preserves_extremes() {
        let input = RgbImage::from_pixel(3, 1, Rgb([0, 128, 255]));
        let coverage = GrayImage::from_raw(3, 1, vec![0, 128, 255]).unwrap();
        for (mode, bg, middle) in [
            (Mode::Black, [0; 3], [0, 93, 188]),
            (Mode::White, [255; 3], [187, 204, 255]),
        ] {
            let mut image = input.clone();
            View { index: 0, mode }.composite(&mut image, &coverage);
            assert_eq!(image[(0, 0)].0, bg);
            assert_eq!(image[(1, 0)].0, middle);
            assert_eq!(image[(2, 0)], input[(2, 0)]);
        }
    }

    #[test]
    fn combined_pass_matches_separate_inspection_for_overlaps_across_strips() -> Result<()> {
        let input = RgbImage::from_fn(8221, 5, |x, y| Rgb([(x % 256) as u8, (y * 55) as u8, 123]));
        let masks = gradient::portable(&json!({"gradients":[
            {"shape":"linear","start":[0.25,0.5],"end":[0.88,0.5],"invert":false,"feather":100,"exposure":1.2,"saturation":32},
            {"shape":"luminance","luminance":{"low":30,"high":65,"fade":12},"invert":true,"feather":55,"exposure":-1.0,"saturation":0,"opacity":0},
            {"shape":"radial","start":[0.5,0.5],"end":[0.95,0.5],"invert":false,"feather":70,"exposure":-1.,"opacity":50,"saturation":-24}
        ]}))?;
        let mut normal = input.clone();
        gradient::apply(&mut normal, &masks, None)?;
        for index in 0..masks.len() {
            let mut mask = input.clone();
            gradient::apply(&mut mask, &masks[index..=index], Some(0))?;
            let mut image = input.clone();
            let selection = gradient::apply_with_selection(&mut image, &masks, index)?;
            assert!(normal == image);
            assert!(selection
                .pixels()
                .zip(mask.pixels())
                .all(|(a, m)| a[0] == m[0]));
            assert!(selection.pixels().any(|a| (1..255).contains(&a[0])));
        }
        Ok(())
    }
}
