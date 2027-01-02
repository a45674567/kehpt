// Share the desktop upgrade suite's generated camera image.
mod dng;

fn main() -> std::io::Result<()> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let (output, large) = match args.as_slice() {
        [output] if output != "--64mp" => (output, false),
        [output, size] if size == "--64mp" => (output, true),
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "usage: fixture OUTPUT.dng [--64mp]",
            ))
        }
    };
    let negative = if large {
        // Repeating steps keep midtones visible throughout the exposure sweep.
        // This is an uncompressed Bayer fixture, not a camera noise model.
        dng::bayer::<8000, 8000>(1, false, |x, y| (80 + 9 * ((x / 64 + y / 64) % 120)) as u16)
    } else {
        dng::test_negative()
    };
    std::fs::write(output, negative)
}
