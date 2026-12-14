//! Haar cascade inference. Classifier data and original notices are in ../assets.
use image::{
    imageops::{self, FilterType},
    GrayImage, RgbImage,
};
use serde::Deserialize;
use std::sync::LazyLock;
#[derive(Deserialize)]
struct Rule(usize, f64, f64, f64);
#[derive(Deserialize)]
struct Rect(usize, usize, usize, usize, i32);
#[derive(Deserialize)]
struct Cascade(usize, usize, Vec<(bool, Vec<Rect>)>, Vec<(f64, Vec<Rule>)>);
static FACE: LazyLock<Cascade> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/face.json")).unwrap());
static EYE: LazyLock<Cascade> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/eye.json")).unwrap());
static SMILE: LazyLock<Cascade> =
    LazyLock::new(|| serde_json::from_str(include_str!("../assets/smile.json")).unwrap());
pub type Box2d = (u32, u32, u32, u32);

fn equalize(im: &mut GrayImage) {
    let mut h = [0u32; 256];
    for v in im.as_raw() {
        h[*v as usize] += 1
    }
    let mut sum = 0;
    for n in &mut h {
        sum += *n;
        *n = sum;
    }
    let min = *h.iter().find(|&&n| n > 0).unwrap_or(&0);
    if min < sum {
        for v in im.as_mut() {
            *v = ((h[*v as usize] - min) * 255 / (sum - min)) as u8;
        }
    }
}
fn integral(im: &GrayImage) -> (Vec<i64>, Vec<i64>) {
    let stride = im.width() as usize + 1;
    let mut a = vec![0; stride * (im.height() as usize + 1)];
    let mut b = a.clone();
    for (y, row) in im.as_raw().chunks(stride - 1).enumerate() {
        let (mut sum, mut sq) = (0, 0);
        for (x, p) in row.iter().enumerate() {
            let n = i64::from(*p);
            sum += n;
            sq += n * n;
            let k = (y + 1) * stride + x + 1;
            a[k] = a[k - stride] + sum;
            b[k] = b[k - stride] + sq;
        }
    }
    (a, b)
}
fn area(a: &[i64], i: usize, s: usize, w: usize, h: usize) -> i64 {
    a[i] + a[i + s * h + w] - a[i + s * h] - a[i + w]
}
impl Cascade {
    fn detect(&self, im: &GrayImage, min: u32, step: f64, required: usize) -> Vec<Box2d> {
        let (w, h) = (self.0, self.1);
        let mut scale = (min as f64 / w as f64).max(1.);
        let mut hits = Vec::new();
        loop {
            let width = (im.width() as f64 / scale).round() as usize;
            let height = (im.height() as f64 / scale).round() as usize;
            if width < w || height < h {
                break;
            }
            let small = imageops::resize(im, width as u32, height as u32, FilterType::Triangle);
            let (a, b) = integral(&small);
            let s = width + 1;
            let n = ((w - 2) * (h - 2)) as f64;
            for y in (0..=height - h).step_by(if scale < 2. { 2 } else { 1 }) {
                'window: for x in (0..=width - w).step_by(if scale < 2. { 2 } else { 1 }) {
                    let i = y * s + x;
                    let total = area(&a, i + s + 1, s, w - 2, h - 2) as f64;
                    let norm =
                        (n * area(&b, i + s + 1, s, w - 2, h - 2) as f64 - total * total).sqrt();
                    if norm < 4. * n {
                        continue;
                    }
                    for (threshold, rules) in &self.3 {
                        let mut score = 0.;
                        for &Rule(index, limit, left, right) in rules {
                            let (tilted, rects) = &self.2[index];
                            let mut val = 0;
                            for &Rect(rx, ry, rw, rh, weight) in rects {
                                let start = i + ry * s + rx;
                                let pixels = if *tilted {
                                    let mut sum = 0;
                                    for u in 0..rw {
                                        for v in 0..rh {
                                            let j = start + u * (s + 1) + v * (s - 1) - 1;
                                            sum += area(&a, j, s, 1, 2);
                                        }
                                    }
                                    sum
                                } else {
                                    area(&a, start, s, rw, rh)
                                };
                                val += pixels * weight as i64;
                            }
                            score += if (val as f64) < limit * norm {
                                left
                            } else {
                                right
                            };
                        }
                        if score < *threshold - 1e-5 {
                            continue 'window;
                        }
                    }
                    hits.push([
                        x as f64 * scale,
                        y as f64 * scale,
                        w as f64 * scale,
                        h as f64 * scale,
                    ]);
                }
            }
            scale *= step;
        }
        let mut clusters: Vec<([f64; 4], usize)> = vec![];
        for hit in hits {
            if let Some((avg, count)) = clusters.iter_mut().find(|(a, _)| {
                let d = 0.25 * a[2].min(hit[2]);
                (0..2).all(|i| {
                    (a[i] - hit[i]).abs() <= d && (a[i] + a[i + 2] - hit[i] - hit[i + 2]).abs() <= d
                })
            }) {
                *count += 1;
                for j in 0..4 {
                    avg[j] += (hit[j] - avg[j]) / (*count as f64);
                }
            } else {
                clusters.push((hit, 1))
            }
        }
        clusters.sort_by_key(|c| std::cmp::Reverse(c.1));
        let mut boxes: Vec<Box2d> = Vec::new();
        for (avg, count) in clusters {
            if count < required {
                break;
            }
            let [x, y, w, h] = avg.map(|z| z.round() as u32);
            if !boxes.iter().any(|&(a, b, c, d)| {
                (a + c / 2).abs_diff(x + w / 2) < w.max(c) / 2
                    && (b + d / 2).abs_diff(y + h / 2) < h.max(d) / 2
            }) {
                boxes.push((x, y, w.min(im.width() - x), h.min(im.height() - y)));
            }
        }
        boxes
    }
}
pub fn detect(im: &RgbImage) -> (Vec<Box2d>, bool, f64) {
    let mut gray = imageops::grayscale(im);
    equalize(&mut gray);
    let boxes = FACE.detect(&gray, (gray.width() / 20).max(20), 1.1, 5);
    let mut blink = false;
    let mut smiles = 0;
    for &(x, y, w, h) in &boxes {
        let upper = imageops::crop_imm(&gray, x, y, w, h * 3 / 5).to_image();
        let lower = imageops::crop_imm(&gray, x, y + h / 2, w, h / 2).to_image();
        if EYE.detect(&upper, (w / 10).max(10), 1.1, 3).len() < 2 {
            blink = true
        }
        if !SMILE.detect(&lower, (w / 5).max(15), 1.7, 10).is_empty() {
            smiles += 1;
        }
    }
    let expression = smiles as f64 / boxes.len().max(1) as f64;
    (boxes, blink, expression)
}
