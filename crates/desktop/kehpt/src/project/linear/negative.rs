//! Convert a scan using the transmittance of the same roll's unexposed
//! margin. This is a straight-line film model, not a stock-specific profile.
use super::*;
use rayon::prelude::*;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Negative {
    base: [f32; 3],
    #[serde(default = "range")]
    range: f32,
    #[serde(default = "gamma")]
    gamma: f32,
    #[serde(default = "enabled")]
    pub(super) enabled: bool,
}
fn range() -> f32 {
    4.0
}
fn gamma() -> f32 {
    0.65
}
fn enabled() -> bool {
    true
}

impl Negative {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.base.iter().all(|v| (0.002..0.995).contains(v))
                && (1.0..=10.0).contains(&self.range)
                && (0.3..=2.0).contains(&self.gamma),
            "Invalid negative film base, range or gamma"
        );
        Ok(())
    }

    pub(super) fn convert(&self, image: &mut Rgb32FImage) {
        // Relative density in stops = log2(base / scan). Undo film gamma
        // and normalise so the clear margin maps to black and the chosen
        // density range maps to white. Bound zero transmission before powf.
        let inverse = self.gamma.recip();
        let limit = self.range.exp2();
        let white = limit.powf(inverse) - 1.;
        image.as_mut().par_chunks_mut(3 * 4096).for_each(|chunk| {
            for pixel in chunk.as_chunks_mut::<3>().0 {
                for (channel, base) in pixel.iter_mut().zip(self.base) {
                    let ratio = (base / channel.max(base / limit)).clamp(1., limit);
                    *channel = (ratio.powf(inverse) - 1.) / white;
                }
            }
        });
    }
}

// A few dust specks should not determine the colour of the whole roll.
// Require the middle 80 percent of each channel to be even and unclipped.
pub(super) fn sample(image: &Rgb32FImage, x: f32, y: f32) -> Result<[f32; 3]> {
    let patch = |at: f32, size: u32| {
        let centre = ((at * size as f32) as u32).min(size - 1);
        centre.saturating_sub(4)..(centre + 5).min(size)
    };
    let mut channels = [[0_f32; 81]; 3];
    let mut count = 0;
    for row in patch(y, image.height()) {
        for col in patch(x, image.width()) {
            for (values, value) in channels.iter_mut().zip(image[(col, row)].0) {
                values[count] = value;
            }
            count += 1;
        }
    }
    ensure!(count >= 9, "Choose a larger area of unexposed film.");
    let mut base = [0.; 3];
    for (values, value) in channels.iter_mut().zip(&mut base) {
        values[..count].sort_unstable_by(f32::total_cmp);
        let low = values[count / 10];
        let high = values[count - 1 - count / 10];
        ensure!(
            low >= 0.002 && high < 0.995,
            "Film base too dark or clipped. Choose an evenly lit, unexposed border."
        );
        ensure!(
            high <= low * 1.25,
            "Uneven film base. Avoid frame edges, markings and sprocket holes."
        );
        *value = values[count / 2];
    }
    Ok(base)
}
