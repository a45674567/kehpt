// Share the desktop upgrade suite's generated camera image.
mod dng;

fn main() -> std::io::Result<()> {
    std::fs::write(std::env::args_os().nth(1).unwrap(), dng::test_negative())
}
