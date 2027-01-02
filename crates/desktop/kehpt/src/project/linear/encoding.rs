//! Round scene-linear previews to exact sRGB bytes. Each entry stores
//! the lower code in its high half and a rounding bias in its low half.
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
    bins: [u32; COUNT],
}

pub(super) static SRGB: LazyLock<Encoder> = LazyLock::new(|| {
    let next = transitions();
    let bins = std::array::from_fn(|i| {
        let x = f32::from_bits((BLACK + i as u32) << 16);
        let low = edit::srgb(f64::from(x));
        // The low bits of x are zero. Set the bias so that adding the
        // last 16 bits of a sample carries at the first rounding transition.
        // A later transition (including infinity) gives zero bias.
        let distance = next[usize::from(low)].to_bits() - x.to_bits();
        let bias = (1_u32 << 16).saturating_sub(distance);
        (u32::from(low) << 16) + bias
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
        // A positive floor also maps NaN and negative zero to black.
        // The white bin has zero bias, so the low bits cannot affect it.
        let bits = value.max(f32::from_bits(BLACK << 16)).to_bits();
        let index = ((bits >> 16).min(WHITE) - BLACK) as usize;
        ((self.bins[index] + (bits & 0xffff)) >> 16) as u8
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
    for x in [
        -1.,
        -0.,
        0.,
        0.0031308,
        1.,
        100.,
        65535.,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        check(x);
    }
}

#[test]
fn packed_bias_carries_only_at_reference_rounding_edges() {
    // Check the full positive working range in release mode. The reference
    // advances a code at each transition independently of the table layout.
    let cuts = transitions();
    let encoder = &*SRGB;
    let mut expected = 0_u8;
    let stride = if cfg!(debug_assertions) { 997 } else { 1 };
    for bits in ((BLACK << 16)..=(WHITE << 16)).step_by(stride) {
        let value = f32::from_bits(bits);
        while value >= cuts[usize::from(expected)] {
            expected += 1;
        }
        assert_eq!(encoder.encode(value), expected, "{value:?}");
    }
    assert_eq!(expected, 255);
}
