//! Exact sRGB bytes for the linear preview. Keep the lower code and the
//! threshold for rounding up together so each channel needs one table read.
use crate::edit;
use std::sync::LazyLock;

// The upper 16 bits of a nonnegative f32 keep its exponent and seven
// significand bits. Each interval spans at most 1/128 of its lower input x.
// In sRGB byte units x * slope is at most 255 * 1.055 / 2.4 on [0, 1],
// so even the widest interval crosses at most one rounding threshold.
// Values below 2^-13 round to black. Inputs above one clip to white.
const BLACK: u32 = (1.0_f32 / 8192.).to_bits() >> 16;
const WHITE: u32 = 1.0_f32.to_bits() >> 16;
const COUNT: usize = (WHITE - BLACK + 1) as usize;

pub(super) struct Encoder {
    bins: [(u8, f32); COUNT],
}

pub(super) static SRGB: LazyLock<Encoder> = LazyLock::new(|| {
    let next = transitions();
    let bins = std::array::from_fn(|i| {
        let x = f32::from_bits((BLACK + i as u32) << 16);
        let low = edit::srgb(f64::from(x));
        (low, next[usize::from(low)])
    });
    Encoder { bins }
});

fn transitions() -> [f32; 256] {
    std::array::from_fn(|code| {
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
    })
}

impl Encoder {
    #[inline]
    pub(super) fn encode(&self, value: f32) -> u8 {
        let prefix = value.max(0.).to_bits() >> 16;
        let (low, next) = self.bins[(prefix.clamp(BLACK, WHITE) - BLACK) as usize];
        low.saturating_add(u8::from(value >= next))
    }
}

#[test]
fn preview_encoding_matches_reference_on_both_sides_of_every_transition() {
    let check = |x: f32| assert_eq!(SRGB.encode(x), edit::srgb(f64::from(x)), "{x:?}");
    for &edge in &transitions()[..255] {
        for bits in edge.to_bits() - 2..=edge.to_bits() + 2 {
            check(f32::from_bits(bits));
        }
    }
    // Both ends of every lookup interval, including clipped intensities.
    for high in 0..=u16::MAX {
        let bits = u32::from(high) << 16;
        check(f32::from_bits(bits));
        check(f32::from_bits(bits | 0xffff));
    }
    for i in 0..=65535 {
        check(i as f32 / 65535.);
    }
    for x in [-1., 0., 0.0031308, 1., 100., 65535.] {
        check(x);
    }
}
