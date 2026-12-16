//! Display-referred RGB .cube files. Parse one immutable snapshot per session.
use anyhow::{ensure, Context, Result};
use image::RgbImage;
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::PathBuf};

#[derive(clap::Args, Default)]
pub struct LutArgs {
    /// Apply a 3D .cube LUT to sRGB pixels after adjustments
    #[arg(long)]
    lut: Option<PathBuf>,
    /// Blend the LUT at this percentage (default 100)
    #[arg(long, requires="lut", value_parser=clap::value_parser!(u8).range(0..=100))]
    lut_strength: Option<u8>,
}

impl LutArgs {
    pub fn load(&self) -> Result<Option<Cube>> {
        const MAX: u64 = 16 * 1024 * 1024;
        let Some(path) = &self.lut else {
            return Ok(None);
        };
        ensure!(path.is_file(), "Choose a regular LUT file");
        let mut bytes = Vec::new();
        File::open(path)?.take(MAX + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX, "LUT exceeds 16 MiB");
        Cube::parse(
            std::str::from_utf8(&bytes)?,
            self.lut_strength.unwrap_or(100),
        )
        .context("Invalid 3D .cube LUT")
        .map(Some)
    }
}

pub struct Cube {
    pub sha256: String,
    pub strength: u8,
    samples: Vec<[f32; 3]>,
    n: usize,
    // For each input byte, cache the lower corner offset and interpolation weight.
    axes: [[(usize, f32); 256]; 3],
}

fn triple(words: &[&str]) -> Result<[f32; 3]> {
    ensure!(words.len() == 3, "Expected three RGB values");
    let v: [f32; 3] = [words[0].parse()?, words[1].parse()?, words[2].parse()?];
    ensure!(v.iter().all(|x| x.abs() <= 65536.), "Invalid RGB value");
    Ok(v)
}

// One bounded, display-referred grid includes the selected blend and input
// domain. Both the browser and FFmpeg interpolate this same RGB byte table.
pub const VIDEO_SIZE: u32 = 65;
impl Cube {
    // Ignore comments and paths. The interpolation axes encode DOMAIN_MIN/MAX.
    pub fn fingerprint(&self) -> Option<String> {
        if self.strength == 0 {
            return None;
        }
        let mut hash = Sha256::new();
        hash.update([self.strength]);
        for sample in self.samples.iter().flatten() {
            hash.update(sample.to_le_bytes());
        }
        for &(offset, weight) in self.axes.iter().flatten() {
            hash.update((offset as u64).to_le_bytes());
            hash.update(weight.to_le_bytes());
        }
        Some(format!("{:x}", hash.finalize()))
    }

    pub fn video_grid(&self) -> Vec<u8> {
        let n = VIDEO_SIZE;
        let mut image = RgbImage::from_fn(n * n, n, |x, y| {
            image::Rgb([x % n, x / n, y].map(|v| ((v * 255 + (n - 1) / 2) / (n - 1)) as u8))
        });
        self.apply(&mut image);
        image.into_raw()
    }

    fn parse(src: &str, strength: u8) -> Result<Self> {
        let mut size = None;
        let (mut min, mut max) = (None, None);
        let mut samples = Vec::new();
        for (i, line) in src.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split_ascii_whitespace();
            let first = parts.next().context("Missing LUT row")?;
            let rest: Vec<_> = parts.take(4).collect();
            match first {
                "TITLE" if samples.is_empty() && !rest.is_empty() => {}
                "LUT_3D_SIZE" if size.is_none() && rest.len() == 1 => {
                    let n: usize = rest[0].parse()?;
                    ensure!((2..=65).contains(&n), "LUT size must be 2–65");
                    size = Some(n);
                }
                "DOMAIN_MIN" if min.is_none() && samples.is_empty() => min = Some(triple(&rest)?),
                "DOMAIN_MAX" if max.is_none() && samples.is_empty() => max = Some(triple(&rest)?),
                _ => {
                    let n = size.context("Expected LUT_3D_SIZE before RGB samples")?;
                    ensure!(
                        samples.len() < n.pow(3) && rest.len() == 2,
                        "Unexpected LUT row {}",
                        i + 1
                    );
                    samples.push(
                        triple(&[first, rest[0], rest[1]])
                            .with_context(|| format!("Invalid LUT row {}", i + 1))?,
                    );
                }
            }
        }
        let n = size.context("Missing LUT_3D_SIZE")?;
        ensure!(samples.len() == n.pow(3), "Incomplete LUT");
        let lo = min.unwrap_or([0.; 3]);
        let hi = max.unwrap_or([1.; 3]);
        ensure!(
            (0..3).all(|i| hi[i] > lo[i]),
            "Each LUT domain must increase"
        );
        let axes = std::array::from_fn(|i| {
            std::array::from_fn(|v| {
                let x =
                    ((v as f32 / 255. - lo[i]) / (hi[i] - lo[i])).clamp(0., 1.) * (n - 1) as f32;
                let base = (x as usize).min(n - 2);
                (base * n.pow(i as u32), x - base as f32)
            })
        });
        Ok(Self {
            sha256: format!("{:x}", Sha256::digest(src.as_bytes())),
            strength,
            samples,
            n,
            axes,
        })
    }

    pub fn apply(&self, image: &mut RgbImage) {
        if self.strength == 0 {
            return;
        }
        let mix = self.strength as f32 / 100.;
        let n = self.n;
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        image.as_mut().par_chunks_exact_mut(3).for_each(|p| {
            let [(r, x), (g, y), (b, z)] = std::array::from_fn(|i| self.axes[i][p[i] as usize]);
            let base = r + g + b;
            for (ch, v) in p.iter_mut().enumerate() {
                let row = |j: usize| lerp(self.samples[j][ch], self.samples[j + 1][ch], x);
                let plane = |j| lerp(row(j), row(j + n), y);
                let value = lerp(plane(base), plane(base + n * n), z).clamp(0., 1.);
                *v = lerp(*v as f32, value * 255., mix).round() as u8;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    fn pixel(src: &str, strength: u8, rgb: [u8; 3]) -> [u8; 3] {
        let mut im = RgbImage::from_pixel(1, 1, image::Rgb(rgb));
        Cube::parse(src, strength).unwrap().apply(&mut im);
        im[(0, 0)].0
    }
    #[test]
    fn interpolation_domain_and_blend() {
        let rgb = [19, 139, 255];
        assert_eq!(pixel(ID, 100, rgb), rgb);
        let domain = format!(
            "\u{feff}TITLE \"Test\" # comment\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 0.5 2 0.8\n{ID}"
        );
        assert_eq!(pixel(&domain, 100, [50, 100, 250]), [100, 50, 255]);
        let altered = ID.replace("1 1 1", "0 1 0");
        assert_eq!(pixel(&altered, 100, [128, 128, 128]), [96, 128, 96]);
        assert_eq!(pixel(&altered, 50, [128, 128, 128]), [112, 128, 112]);
        assert_eq!(pixel(&altered, 0, rgb), rgb);
    }
    #[test]
    fn malformed_luts_fail_closed() {
        for s in [
            "LUT_1D_SIZE 2",
            "LUT_3D_SIZE 66",
            "LUT_3D_SIZE 1",
            "LUT_3D_SIZE 2\n1 1 1",
            "",
        ] {
            assert!(Cube::parse(s, 100).is_err());
        }
        for s in [
            format!("{ID}0 0 0"),
            format!("DOMAIN_MIN 1 0 0\n{ID}"),
            format!("LUT_3D_SIZE 2\n{ID}"),
            ID.replace("1 1 1", "NaN 1 1"),
            ID.replace("1 1 1", "1 1 inf"),
        ] {
            assert!(Cube::parse(&s, 100).is_err());
        }
    }
}
