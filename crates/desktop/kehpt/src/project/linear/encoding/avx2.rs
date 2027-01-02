//! Eight RGB pixels occupy three vectors. Rotate the gains instead of
//! separating the channels or changing the layout of the resident image.
use super::{BLACK, COUNT};
use std::arch::x86_64::*;

#[target_feature(enable = "avx2")]
pub(super) unsafe fn render(
    bins: &[u32; COUNT],
    [r, g, b]: [f32; 3],
    src: &[[[f32; 3]; 8]],
    dst: &mut [[[u8; 3]; 8]],
) {
    let gains = [
        _mm256_setr_ps(r, g, b, r, g, b, r, g),
        _mm256_setr_ps(b, r, g, b, r, g, b, r),
        _mm256_setr_ps(g, b, r, g, b, r, g, b),
    ];
    let floor = _mm256_set1_ps(f32::from_bits(BLACK << 16));
    let first = _mm256_set1_epi32(BLACK as i32);
    for (input, output) in src.iter().zip(dst) {
        let channels = input.as_flattened().as_chunks::<8>().0;
        let bytes = output.as_flattened_mut().as_chunks_mut::<8>().0;
        for i in 0..3 {
            // SAFETY: channels[i] contains exactly eight floats, possibly unaligned.
            let samples = unsafe { _mm256_loadu_ps(channels[i].as_ptr()) };
            let scaled = _mm256_mul_ps(samples, gains[i]);
            // MAXPS returns its second operand for NaN. The floor therefore
            // also handles negative zero, infinities below zero and NaNs.
            let values = _mm256_min_ps(_mm256_max_ps(scaled, floor), _mm256_set1_ps(1.));
            let bits = _mm256_castps_si256(values);
            let index = _mm256_sub_epi32(_mm256_srli_epi32::<16>(bits), first);
            // SAFETY: all lanes are in [2^-13, 1], so their upper words
            // are in BLACK..=WHITE. The scale is one four-byte table entry.
            let bias = unsafe { _mm256_i32gather_epi32::<4>(bins.as_ptr().cast(), index) };
            let low = _mm256_and_si256(bits, _mm256_set1_epi32(0xffff));
            let rounded = _mm256_add_epi32(bias, low);
            // Byte two of each little-endian word is the rounded code.
            // Gather four codes per 128-bit half, then join the low words.
            let codes = _mm256_shuffle_epi8(rounded, _mm256_set1_epi32(0x0e0a0602));
            let pair = _mm_unpacklo_epi32(
                _mm256_castsi256_si128(codes),
                _mm256_extracti128_si256::<1>(codes),
            );
            bytes[i] = _mm_cvtsi128_si64(pair).to_le_bytes();
        }
    }
}
