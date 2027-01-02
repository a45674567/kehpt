//! Timing experiment exclusively for fixture.rs --64mp. See the release
//! checklist for the exact input checksum. This is not a DNG reader.
//! Assume a fixed 16-bit little-endian RGGB strip, black 0, white 4095,
//! red gain 2, no crop, orientation 1 and no camera colour transform.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::time::Instant;

const STRIDE: usize = 8000 * 2;
const EDGE: usize = 800;
const OFFSET: u64 = 1024;

// Reduce each 10 × 10 sensor cell directly into a single RGB pixel.
// The fast variant reads just the central pair of scanlines in each band
// and visits the central RGGB quartet. The other averages all 25 quartets.
fn render(file: &mut File, sparse: bool, lut: &[u8; 4096], buf: &mut [u8], out: &mut [u8]) {
    file.seek(SeekFrom::Start(OFFSET)).unwrap();
    for (y, dst) in out.chunks_exact_mut(3 * EDGE).enumerate() {
        let n = if sparse { 2 } else { 10 };
        if sparse {
            file.seek(SeekFrom::Start(OFFSET + ((y * 10 + 4) * STRIDE) as u64))
                .unwrap();
        }
        file.read_exact(&mut buf[..n * STRIDE]).unwrap();
        for (x, px) in dst.chunks_exact_mut(3).enumerate() {
            let mut sums = [0u32; 3];
            let center = if sparse { 4 } else { 0 };
            for dy in (0..n).step_by(2) {
                for dx in (center..center + n).step_by(2) {
                    let k = dy * STRIDE + x * 20 + dx * 2;
                    let sample = |i: usize| u16::from_le_bytes([buf[i], buf[i + 1]]) as u32;
                    sums[0] += sample(k) * 2;
                    sums[1] += sample(k + 2) + sample(k + STRIDE);
                    sums[2] += sample(k + STRIDE + 2);
                }
            }
            let count = (n * n / 4) as u32;
            for (ch, c) in px.iter_mut().enumerate() {
                let d = if ch == 1 { count * 2 } else { count };
                *c = lut[((sums[ch] + d / 2) / d).min(4095) as usize];
            }
        }
    }
}

fn trial(file: &mut File, sparse: bool, lut: &[u8; 4096]) -> Vec<u8> {
    let mut times = Vec::new();
    let mut buf = vec![0; STRIDE * 10];
    let mut out = vec![0; EDGE * EDGE * 3];
    for _ in 0..21 {
        let start = Instant::now();
        render(file, sparse, lut, &mut buf, &mut out);
        std::hint::black_box(&out);
        times.push(start.elapsed().as_secs_f64() * 1000.);
    }
    let first = times.remove(0);
    times.sort_by(f64::total_cmp);
    let mode = if sparse { "Centre" } else { "Average" };
    println!(
        "{mode} first={first:.2} median={:.2} p95={:.2} max={:.2} ms",
        (times[9] + times[10]) / 2.,
        times[18],
        times[19]
    );
    out
}

fn main() {
    let mut file = File::open(
        std::env::args_os()
            .nth(1)
            .expect("Pass the generated --64mp fixture"),
    )
    .unwrap();
    assert_eq!(
        file.metadata().unwrap().len(),
        OFFSET + 8000 * STRIDE as u64
    );
    let lut = std::array::from_fn(|i| {
        let x = i as f32 / 4095.;
        (255.
            * if x <= 0.0031308 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            })
        .round() as u8
    });
    let centre = trial(&mut file, true, &lut);
    let mean = trial(&mut file, false, &lut);
    // Probe cells crossing two 64-pixel steps, including a wrap to black.
    for (x, y) in [
        (0, 0),
        (10, 6),
        (432, 120),
        (77, 690),
        (795, 177),
        (512, 240),
        (799, 799),
    ] {
        let mut sums = [0; 3];
        for j in y * 10..y * 10 + 10 {
            for i in x * 10..x * 10 + 10 {
                let signal = 80 + 9 * ((i / 64 + j / 64) % 120);
                let channel = i % 2 + j % 2;
                sums[channel] += if channel == 0 { signal / 2 * 2 } else { signal };
            }
        }
        let expected = [
            (sums[0] + 12) / 25,
            (sums[1] + 25) / 50,
            (sums[2] + 12) / 25,
        ];
        let pos = (y * EDGE + x) * 3;
        assert_eq!(mean[pos..pos + 3], expected.map(|v| lut[v]));
    }
    let max = centre
        .iter()
        .zip(mean)
        .map(|(a, b)| a.abs_diff(b))
        .max()
        .unwrap();
    println!("Largest channel difference between the two previews: {max}/255");
}
