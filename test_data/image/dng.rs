// A small uncompressed, single-strip Bayer negative. The test creates it in
// memory so release checks need neither a camera sample download nor Python.
pub fn test_negative() -> Vec<u8> {
    framed_negative(1, false)
}

pub fn framed_negative(orientation: u16, inset: bool) -> Vec<u8> {
    bayer::<160, 120>(orientation, inset, |x, y| (64 + x * 18 + y * 5) as u16)
}

pub(super) fn bayer<const WIDTH: u32, const HEIGHT: u32>(
    orientation: u16,
    inset: bool,
    signal: impl Fn(u32, u32) -> u16,
) -> Vec<u8> {
    assert!(!inset || (WIDTH, HEIGHT) == (160, 120));
    const PIXELS: u32 = 1024;
    const MATRIX: u32 = 640;
    const MODEL: u32 = 512;
    // TIFF tag, field type, count, inline value or offset.
    let mut tags: Vec<(u16, u16, u32, u32)> = vec![
        (254, 4, 1, 0),
        (256, 4, 1, WIDTH),
        (257, 4, 1, HEIGHT),
        (258, 3, 1, 16),
        (259, 3, 1, 1),
        (262, 3, 1, 32803),
        (271, 2, 6, MODEL),
        (272, 2, 10, MODEL + 6),
        (273, 4, 1, PIXELS),
        (274, 3, 1, u32::from(orientation)),
        (277, 3, 1, 1),
        (278, 4, 1, HEIGHT),
        (279, 4, 1, WIDTH * HEIGHT * 2),
        (284, 3, 1, 1),
        (33421, 3, 2, 0x0002_0002),
        (33422, 1, 4, 0x0201_0100),
        (50706, 1, 4, 0x0000_0401),
        (50707, 1, 4, 0x0000_0101),
        (50708, 2, 10, MODEL + 6),
        (50714, 3, 1, 0),
        (50717, 4, 1, 4095),
        (50721, 10, 9, MATRIX),
        (50778, 3, 1, 21),
    ];
    if inset {
        // Active area 148 x 112, starting at (6,4). The default frame
        // starts another (8,6) pixels in and measures 128 x 96.
        tags.extend([
            (50719, 3, 2, 8 | (6 << 16)),
            (50720, 3, 2, 128 | (96 << 16)),
            (50829, 4, 4, 448),
        ]);
        tags.sort_by_key(|t| t.0);
    }
    let mut bytes = Vec::with_capacity((PIXELS + WIDTH * HEIGHT * 2) as usize);
    bytes.extend(b"II*\0\x08\0\0\0");
    bytes.extend((tags.len() as u16).to_le_bytes());
    for (tag, ty, count, value) in tags {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(ty.to_le_bytes());
        bytes.extend(count.to_le_bytes());
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(0u32.to_le_bytes());
    if inset {
        bytes.resize(448, 0);
        for edge in [4u32, 6, 116, 154] {
            bytes.extend(edge.to_le_bytes());
        }
    }
    bytes.resize(MODEL as usize, 0);
    bytes.extend(b"Kehpt\0Test body\0");
    bytes.resize(MATRIX as usize, 0);
    for i in 0..9 {
        bytes.extend(i32::from(i % 4 == 0).to_le_bytes());
        bytes.extend(1i32.to_le_bytes());
    }
    bytes.resize(PIXELS as usize, 0);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            // Red sites have half the sensitivity. With no AsShotNeutral,
            // camera WB should recover a neutral ramp via LibRaw's fallback.
            let signal = signal(x, y);
            let level = if x % 2 == 0 && y % 2 == 0 {
                signal / 2
            } else {
                signal
            };
            bytes.extend(level.to_le_bytes());
        }
    }
    bytes
}
