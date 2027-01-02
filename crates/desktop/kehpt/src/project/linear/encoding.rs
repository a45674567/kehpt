//! Round scene-linear previews to exact sRGB bytes. Each entry stores
//! the lower code in its high half and a rounding bias in its low half.
use crate::edit;
use kehpt_render::linear::Grade;
use std::sync::LazyLock;

#[cfg(target_arch = "x86_64")]
mod avx2;
#[cfg(target_arch = "x86_64")]
use avx2 as simd;

#[cfg(target_arch = "x86_64")]
static USE_SIMD: LazyLock<bool> = LazyLock::new(|| {
    is_x86_feature_detected!("avx2") && std::env::var_os("KEHPT_DISABLE_AVX2_PREVIEW").is_none()
});

#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "aarch64")]
use neon as simd;

#[cfg(target_arch = "aarch64")]
static USE_SIMD: LazyLock<bool> = LazyLock::new(|| {
    std::arch::is_aarch64_feature_detected!("neon")
        && std::env::var("KEHPT_NEON_PREVIEW").as_deref() == Ok("1")
});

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
    // Count only complete pixels that actually passed through a vector kernel.
    pub(super) fn render(&self, grade: Grade, src: &[[f32; 3]], dst: &mut [[u8; 3]]) -> usize {
        debug_assert_eq!(src.len(), dst.len());
        // Highlight compression depends on the peak across all three channels.
        // Only independent channel gains can use the interleaved vector path.
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        if grade.knee == 1. && src.len() >= 8 && *USE_SIMD {
            let (blocks, tail) = src.as_chunks::<8>();
            let (output, rest) = dst.as_chunks_mut::<8>();
            // SAFETY: USE_SIMD checks the compiled backend's CPU feature.
            unsafe { simd::render(&self.bins, grade.gain, blocks, output) };
            self.scalar(grade, tail, rest);
            return blocks.len() * 8;
        }
        self.scalar(grade, src, dst);
        0
    }

    fn scalar(&self, grade: Grade, src: &[[f32; 3]], dst: &mut [[u8; 3]]) {
        for (out, pixel) in dst.iter_mut().zip(src) {
            *out = grade.apply(*pixel).map(|v| self.encode(v));
        }
    }

    #[inline]
    fn encode(&self, value: f32) -> u8 {
        // A positive floor also maps NaN and negative zero to black.
        // The white bin has zero bias, so the low bits cannot affect it.
        let bits = value.max(f32::from_bits(BLACK << 16)).to_bits();
        let index = ((bits >> 16).min(WHITE) - BLACK) as usize;
        ((self.bins[index] + (bits & 0xffff)) >> 16) as u8
    }
}

#[test]
fn interleaved_grades_match_the_scalar_reference_for_every_tail() {
    // Include each transition on both sides and separate the channels so a
    // rotated gain or a permuted byte shows up even with a neutral grade.
    let mut src = vec![
        [-0., f32::NEG_INFINITY, f32::NAN],
        [f32::INFINITY, -1., f32::MAX],
        [0., 0.0031308, 1.],
        [0.13, 0.26, 0.78],
    ];
    src.extend(transitions()[..255].iter().map(|x| {
        let bits = x.to_bits();
        [bits - 1, bits, bits + 1].map(f32::from_bits)
    }));
    src.extend([[0.3, 0.2, 0.1]; 5]);
    for grade in [
        Grade::new(0., [1.; 3], 0, 0, 0),
        Grade::new(-2., [0.5, 1., 2.], -50, 31, 0),
        Grade::new(4., [1.2, 1.5, 1.], 30, -13, 0),
        Grade::new(1., [1.; 3], 0, 0, 50),
    ] {
        let mut expected = vec![[0; 3]; src.len()];
        SRGB.scalar(grade, &src, &mut expected);
        for len in (0..=16).chain(src.len() - 7..=src.len()) {
            let mut actual = vec![[42; 3]; len + 2];
            let vector_pixels = SRGB.render(grade, &src[..len], &mut actual[1..=len]);
            #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
            let vector = grade.knee == 1. && *USE_SIMD;
            #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
            let vector = false;
            assert_eq!(vector_pixels, if vector { len / 8 * 8 } else { 0 });
            assert_eq!(actual[0], [42; 3]);
            assert_eq!(actual[len + 1], [42; 3]);
            assert_eq!(&actual[1..=len], &expected[..len], "{grade:?} {len}");
        }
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
    // An odd batch size exercises both vector groups and the scalar tail.
    const PIXELS: usize = 257;
    let cuts = transitions();
    let encoder = &*SRGB;
    let grade = Grade::new(0., [1.; 3], 0, 0, 0);
    let mut input = [[0.; 3]; PIXELS];
    let mut output = [[0; 3]; PIXELS];
    let mut expected = 0_u8;
    let stride = if cfg!(debug_assertions) { 997 } else { 1 };
    for first in ((BLACK << 16)..=(WHITE << 16)).step_by(3 * PIXELS * stride) {
        for (i, sample) in input.as_flattened_mut().iter_mut().enumerate() {
            *sample = f32::from_bits(first + (i * stride) as u32);
        }
        encoder.render(grade, &input, &mut output);
        for (&value, &actual) in input.as_flattened().iter().zip(output.as_flattened()) {
            while value >= cuts[usize::from(expected)] {
                expected += 1;
            }
            assert_eq!(encoder.encode(value), expected, "{value:?}");
            assert_eq!(actual, expected, "{value:?}");
        }
    }
    assert_eq!(expected, 255);
}
