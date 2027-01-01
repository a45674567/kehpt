//! Project previews use the same separable Lanczos3 filter as photo::resize.
//! Accumulate contiguous RGB scanlines, then finish each row immediately.
//! Keep the vertical pass in floating point, including overshoot at edges.
use image::RgbImage;
use std::f32::consts::PI;

fn sinc(x: f32) -> f32 {
    if x == 0.0 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

struct Span {
    first: usize,
    weights: Vec<f32>,
}

// Both axes shrink or stay the same. Centre the footprint between pixel
// boundaries and normalise only the taps that land inside the photograph.
fn spans(input: u32, output: u32) -> impl Iterator<Item = Span> {
    let scale = input as f32 / output as f32;
    (0..output).map(move |i| {
        let centre = (i as f32 + 0.5) * scale;
        let first = (centre - 3. * scale).floor() as usize;
        let end = ((centre + 3. * scale).ceil() as usize).min(input as usize);
        let mut weights: Vec<_> = (first..end)
            .map(|j| {
                let x = (j as f32 - (centre - 0.5)) / scale;
                if x.abs() < 3. {
                    sinc(x) * sinc(x / 3.)
                } else {
                    0.
                }
            })
            .collect();
        let sum: f32 = weights.iter().sum();
        for w in &mut weights {
            *w /= sum;
        }
        Span { first, weights }
    })
}

pub(super) fn resize(source: RgbImage, edge: u32) -> RgbImage {
    let Some((w, h)) = super::reduced_size(&source, edge) else {
        return source;
    };
    // Bound the table even for unusually long, narrow scans.
    if source.width().min(source.height()) == 0 || source.width().max(source.height()) > 100_000 {
        return super::resize(source, edge);
    }
    let columns: Vec<_> = spans(source.width(), w).collect();
    let stride = source.width() as usize * 3;
    let mut line = vec![0_f32; stride];
    let mut result = RgbImage::new(w, h);
    result
        .set_color_space(source.color_space())
        .expect("same RGB layout");
    let out = result.as_mut().chunks_exact_mut(w as usize * 3);
    for (row, vertical) in out.zip(spans(source.height(), h)) {
        line.fill(0.);
        let rows = source.as_raw()[vertical.first * stride..].chunks_exact(stride);
        for (src, weight) in rows.zip(vertical.weights) {
            for (dst, &channel) in line.iter_mut().zip(src) {
                *dst += f32::from(channel) * weight;
            }
        }
        for (dst, span) in row.as_chunks_mut::<3>().0.iter_mut().zip(&columns) {
            let mut rgb = [0_f32; 3];
            let samples = line[3 * span.first..].as_chunks::<3>().0;
            for (sample, &weight) in samples.iter().zip(&span.weights) {
                rgb[0] += sample[0] * weight;
                rgb[1] += sample[1] * weight;
                rgb[2] += sample[2] * weight;
            }
            *dst = rgb.map(|v| v.round() as u8);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::photo;

    fn pattern(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([x as u8, (x ^ y) as u8, (17 * x + 3 * y) as u8])
        })
    }

    #[test]
    fn preview_pixels_match_reference_including_thin_and_odd_frames() {
        for (w, h) in [
            (1, 513),
            (541, 1),
            (27, 27),
            (67, 193),
            (433, 207),
            (771, 113),
        ] {
            let source = pattern(w, h);
            for edge in [1, 7, 64, 112, 160, 224, 300, w.max(h) - 1, 800] {
                let expected = photo::resize(source.clone(), edge);
                let actual = resize(source.clone(), edge);
                assert_eq!(actual.dimensions(), expected.dimensions());
                assert_eq!(actual.color_space(), expected.color_space());
                assert!(actual == expected, "{w}x{h} to {edge}");
            }
        }
    }

    #[test]
    fn project_previews_match_reference_and_can_reuse_legacy_jpegs() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let original = temp.path().join("portrait.jpg");
        let project = temp.path().join("project");
        let reference = temp.path().join("reference");
        pattern(195, 301).save(&original)?;
        let bytes = std::fs::read(&original)?;
        for edge in [80, 224, 300, 1600] {
            let a = photo::project_cache::render(&original, edge, Some(&project))?;
            let b = photo::thumbnail(&original, &reference.join("darkroom"), edge, None)?;
            assert_eq!(a, std::fs::read(&b)?);
            assert_eq!(
                photo::project_cache::render(&original, edge, Some(&reference))?,
                a
            );
            assert!(!b.with_extension("khp").exists());
        }
        assert_eq!(std::fs::read(original)?, bytes);
        Ok(())
    }

    #[test]
    #[ignore = "24 MP timing comparison, run with --release --ignored --nocapture"]
    fn preview_profile() {
        use std::time::Instant;
        for (w, h) in [(6000, 4000), (4000, 6000)] {
            let input = pattern(w, h);
            for edge in [300, 1600] {
                let mut times = [Vec::with_capacity(5), Vec::with_capacity(5)];
                let mut reference = None;
                let paths = [photo::resize, resize];
                for i in 0..5 {
                    for j in [i % 2, 1 - i % 2] {
                        let src = input.clone();
                        let start = Instant::now();
                        let actual = paths[j](src, edge);
                        times[j].push(start.elapsed().as_micros());
                        assert!(&actual == reference.get_or_insert_with(|| actual.clone()));
                    }
                }
                let [old, new] = times.map(|mut t| {
                    t.sort_unstable();
                    t[2]
                });
                eprintln!("{w}x{h} edge={edge} reference={old}us project={new}us");
            }
        }
    }
}
