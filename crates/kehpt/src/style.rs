//! Global histogram transfer with opt-in adaptation to source tones.
mod evaluate;
use crate::{photo::decode, storage::write_json};
use anyhow::{ensure, Result};
pub use evaluate::evaluate;
use image::{imageops, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

type Curves = Vec<Vec<u8>>;
#[derive(Serialize, Deserialize)]
struct Example {
    tones: [u8; 9],
    curves: Curves,
}

#[derive(Deserialize)]
pub struct Profile {
    version: u8,
    curves: Curves,
    #[serde(default)]
    examples: Vec<Example>,
    #[serde(skip)]
    pub sha256: String,
}

fn thumbnail(im: &RgbImage) -> RgbImage {
    imageops::resize(im, 256, 256, imageops::FilterType::CatmullRom)
}

fn sorted(im: &RgbImage) -> [Vec<u8>; 3] {
    std::array::from_fn(|channel| {
        let mut channel: Vec<_> = im.pixels().map(|p| p[channel]).collect();
        channel.sort_unstable();
        channel
    })
}
fn tones(channels: &[Vec<u8>; 3]) -> [u8; 9] {
    std::array::from_fn(|i| channels[i / 3][[6553, 32767, 58982][i % 3]])
}

impl Profile {
    pub fn load(path: &Path) -> Result<Self> {
        const MAX: u64 = 2 * 1024 * 1024;
        ensure!(
            path.is_file() && !path.is_symlink(),
            "Choose a regular style profile"
        );
        let mut bytes = Vec::new();
        File::open(path)?.take(MAX + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX, "Style profile exceeds 2 MiB");
        let mut s: Self = serde_json::from_slice(&bytes)?;
        let valid = |c: &Curves| {
            c.len() == 3
                && c.iter()
                    .all(|v| v.len() == 256 && v.windows(2).all(|p| p[0] <= p[1]))
        };
        ensure!(
            valid(&s.curves)
                && match s.version {
                    1 => s.examples.is_empty(),
                    2 =>
                        (2..=64).contains(&s.examples.len())
                            && s.examples.iter().all(|e| valid(&e.curves)
                                && e.tones.as_chunks::<3>().0.iter().all(|t| t.is_sorted())),
                    _ => false,
                },
            "Invalid style profile"
        );
        s.sha256 = format!("{:x}", Sha256::digest(&bytes));
        Ok(s)
    }

    pub fn resolve(&self, im: &RgbImage) -> Curves {
        if self.examples.is_empty() {
            return self.curves.clone();
        }
        let input = tones(&sorted(&thumbnail(im)));
        // Positive weights preserve monotonicity. A fixed prior on the median
        // curve makes unfamiliar lighting fall back to the global style.
        let weights: Vec<_> = self
            .examples
            .iter()
            .map(|e| {
                let mse = e
                    .tones
                    .iter()
                    .zip(input)
                    .map(|(&a, b)| (f64::from(a) - f64::from(b)).powi(2))
                    .sum::<f64>()
                    / 9.;
                (-mse / (2. * 24. * 24.)).exp()
            })
            .collect();
        let prior = 0.15;
        let total = prior + weights.iter().sum::<f64>();
        let mut out = self.curves.clone();
        for (ch, table) in out.iter_mut().enumerate() {
            for (i, value) in table.iter_mut().enumerate() {
                let sum = self
                    .examples
                    .iter()
                    .zip(&weights)
                    .fold(prior * f64::from(*value), |acc, (e, w)| {
                        acc + w * f64::from(e.curves[ch][i])
                    });
                *value = (sum / total).round_ties_even() as u8;
            }
        }
        out
    }
}
pub fn learn(out: &Path, pairs: &[PathBuf], adaptive: bool) -> Result<Value> {
    ensure!(
        !pairs.is_empty() && pairs.len().is_multiple_of(2),
        "Supply before/after pairs"
    );
    ensure!(
        !adaptive || (4..=128).contains(&pairs.len()),
        "Adaptive profiles need 2–64 before/after pairs"
    );
    let mut examples = Vec::new();
    let mut curves = vec![vec![vec![]; 256]; 3];
    for pair in pairs.as_chunks::<2>().0 {
        let before = sorted(&thumbnail(&decode(&pair[0])?));
        let after = sorted(&thumbnail(&decode(&pair[1])?));
        let mut example = Example {
            tones: tones(&before),
            curves: vec![vec![0; 256]; 3],
        };
        for (channel, table) in curves.iter_mut().enumerate() {
            let x = &before[channel];
            let y = &after[channel];
            ensure!(
                x[65535] - x[0] >= 16,
                "Use examples with a wider range of tones"
            );
            let mut knots = vec![(-1., 0.)];
            for i in 0..=50 {
                let j = i * 65535 / 50;
                if knots.last().unwrap().0 < x[j] as f64 {
                    knots.push((x[j] as f64, y[j] as f64));
                }
            }
            knots.push((256., 255.));
            for (j, samples) in table.iter_mut().enumerate() {
                let pos = knots.partition_point(|p| p.0 < j as f64);
                let (a, b) = knots[pos - 1];
                let (c, d) = knots[pos];
                let v = b + (j as f64 - a) * (d - b) / (c - a);
                samples.push(v);
                if adaptive {
                    example.curves[channel][j] = v.round_ties_even() as u8;
                }
            }
        }
        if adaptive {
            examples.push(example);
        }
    }
    let tables: Vec<Vec<u8>> = curves
        .into_iter()
        .map(|table| {
            table
                .into_iter()
                .map(|mut samples| {
                    samples.sort_by(f64::total_cmp);
                    let n = samples.len();
                    ((samples[(n - 1) / 2] + samples[n / 2]) / 2.).round_ties_even() as u8
                })
                .collect()
        })
        .collect();
    let mut profile = json!({"version":1,"samples":pairs.len()/2,"curves":tables});
    if adaptive {
        profile["version"] = json!(2);
        profile["examples"] = json!(examples);
    }
    write_json(out, &profile, false)?;
    Ok(json!({"profile":out,"samples":pairs.len()/2}))
}
