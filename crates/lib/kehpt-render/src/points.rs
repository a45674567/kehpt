//! Shared between the Develop graph and the RGB rendering pipeline.

/// Interpolate a channel with clamped tails and no overshoot.
pub fn interpolate(points: &[[u8; 2]]) -> Option<[u8; 256]> {
    if !(2..=256).contains(&points.len()) || !points.windows(2).all(|p| p[0][0] < p[1][0]) {
        return None;
    }
    let slopes: Vec<f64> = points
        .windows(2)
        .map(|p| (f64::from(p[1][1]) - f64::from(p[0][1])) / f64::from(p[1][0] - p[0][0]))
        .collect();
    let tangent = |i: usize| {
        let l = slopes[i.saturating_sub(1)];
        let r = slopes[i.min(slopes.len() - 1)];
        if l * r <= 0. {
            0.
        } else {
            2. * l * r / (l + r)
        }
    };
    let mut lut = [points[0][1]; 256];
    for (i, segment) in points.windows(2).enumerate() {
        let x = segment[0][0] as usize;
        let end = segment[1][0] as usize;
        let width = (end - x) as f64;
        let (a, b) = (f64::from(segment[0][1]), f64::from(segment[1][1]));
        let (m, n) = (tangent(i) * width, tangent(i + 1) * width);
        for (j, y) in lut[x..end].iter_mut().enumerate() {
            let t = j as f64 / width;
            *y = (a + (b - a) * t * t * (3. - 2. * t) + t * (1. - t) * ((1. - t) * m - t * n))
                .round() as u8;
        }
    }
    let [x, y] = points[points.len() - 1];
    lut[x as usize..].fill(y);
    Some(lut)
}
