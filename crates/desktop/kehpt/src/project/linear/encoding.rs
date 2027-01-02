//! Exact byte encoding for a resident linear preview. Each of 4,096
//! intervals covers less than one sRGB code (maximum slope 12.92 * 255).
//! A single comparison corrects the lower endpoint at the rounding boundary.
use crate::edit;
use std::sync::LazyLock;

pub(super) struct Encoder {
    low: [u8; 4096],
    next: [f32; 256],
}

pub(super) static SRGB: LazyLock<Encoder> = LazyLock::new(|| Encoder {
    low: std::array::from_fn(|i| edit::srgb(i as f64 / 4096.)),
    next: std::array::from_fn(|code| {
        if code == 255 {
            return f32::INFINITY;
        }
        // Find the first representable input which the reference rounds up.
        let (mut a, mut b) = (0, 1f32.to_bits());
        while a + 1 < b {
            let mid = a + (b - a) / 2;
            if edit::srgb(f64::from(f32::from_bits(mid))) > code as u8 {
                b = mid;
            } else {
                a = mid;
            }
        }
        f32::from_bits(b)
    }),
});

impl Encoder {
    #[inline]
    pub(super) fn encode(&self, value: f32) -> u8 {
        let index = ((value * 4096.) as usize).min(4095);
        let low = self.low[index];
        low.saturating_add(u8::from(value >= self.next[low as usize]))
    }
}

#[test]
fn preview_encoding_matches_reference_on_both_sides_of_every_transition() {
    let check = |x: f32| assert_eq!(SRGB.encode(x), edit::srgb(f64::from(x)), "{x:?}");
    for &edge in &SRGB.next[..255] {
        for bits in edge.to_bits() - 2..=edge.to_bits() + 2 {
            check(f32::from_bits(bits));
        }
    }
    for i in 0..=65535 {
        check(i as f32 / 65535.);
    }
    for x in [-1., 0., 0.0031308, 1., 100., 65535.] {
        check(x);
    }
}
