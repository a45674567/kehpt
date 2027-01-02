//! The 24 interleaved channels in eight pixels occupy six NEON vectors.
//! NEON has no gather instruction, so load the four table entries in Rust.
use super::{BLACK, COUNT};
use std::arch::aarch64::*;

#[target_feature(enable = "neon")]
pub(super) unsafe fn render(
    bins: &[u32; COUNT],
    [r, g, b]: [f32; 3],
    src: &[[[f32; 3]; 8]],
    dst: &mut [[[u8; 3]; 8]],
) {
    let gains = [[r, g, b, r], [g, b, r, g], [b, r, g, b]].map(|v| {
        // SAFETY: each rotation holds four contiguous f32 values.
        unsafe { vld1q_f32(v.as_ptr()) }
    });
    let black = vdupq_n_u32(BLACK << 16);
    let floor = vreinterpretq_f32_u32(black);
    for (input, output) in src.iter().zip(dst) {
        let channels = input.as_flattened().as_chunks::<4>().0;
        let codes = |i: usize| {
            // SAFETY: each complete chunk contains four samples.
            let values = unsafe { vld1q_f32(channels[i].as_ptr()) };
            let scaled = vmulq_f32(values, gains[i % 3]);
            // Ordered comparison maps NaNs and negative zero to black.
            let bits = vbslq_u32(
                vcgtq_f32(scaled, floor),
                vreinterpretq_u32_f32(scaled),
                black,
            );
            let mut indices = [0u16; 4];
            // SAFETY: the upper half of each difference fits one u16 lane.
            unsafe { vst1_u16(indices.as_mut_ptr(), vsubhn_u32(bits, black)) };
            let entries = indices.map(|n| bins[usize::from(n).min(COUNT - 1)]);
            // SAFETY: the four indices produced four contiguous table words.
            let bias = unsafe { vld1q_u32(entries.as_ptr()) };
            // Keep the carry from the low half, exactly as in Encoder::encode.
            vaddhn_u32(bias, vandq_u32(bits, vdupq_n_u32(0xffff)))
        };
        for (i, bytes) in output
            .as_flattened_mut()
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .enumerate()
        {
            let pair = vcombine_u16(codes(2 * i), codes(2 * i + 1));
            // SAFETY: the destination chunk contains exactly eight bytes.
            unsafe { vst1_u8(bytes.as_mut_ptr(), vmovn_u16(pair)) };
        }
    }
}
