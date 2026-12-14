//! Versioned RGB pipe. No filenames, network, dynamic libraries or persistent state.
#![forbid(unsafe_code)]
use kehpt_render::lightcraft;
use std::io::{self, Read, Write};

fn run(args: &[String], mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected rgb8-v1 WIDTH HEIGHT and twelve in-range adjustments",
        )
    };
    if args.len() != 15 || args[0] != "rgb8-v1" {
        return Err(invalid());
    }
    let dimension = |s: &str| {
        s.parse::<usize>()
            .ok()
            .filter(|n| (1..=200_000).contains(n))
            .ok_or_else(invalid)
    };
    let width = dimension(&args[1])?;
    let height = dimension(&args[2])?;
    if width as u64 * height as u64 > 250_000_000 {
        return Err(invalid());
    }
    let mut controls = [0f32; 12];
    for (i, v) in controls.iter_mut().enumerate() {
        *v = args[i + 3].parse().map_err(|_| invalid())?;
        let low = if i <= 4 || i == 7 { -100. } else { 0. };
        if !(low..=100.).contains(v) {
            return Err(invalid());
        }
    }
    let finish = lightcraft::Finish::new(width, height, controls);
    let mut row = vec![0u8; width * 3];
    output.write_all(b"KRGB1")?;
    output.write_all(&finish.lut)?;
    for y in 0..height {
        input.read_exact(&mut row)?;
        finish.row(y, &mut row);
        output.write_all(&row)?;
    }
    if input.read(&mut [0])? != 0 {
        return Err(invalid());
    }
    output.flush()
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("kehpt-render {} rgb8-v1", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    run(
        &args,
        io::stdin().lock(),
        io::BufWriter::new(io::stdout().lock()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pipe_identity_and_rejection() {
        let mut args: Vec<String> = "rgb8-v1 2 1 0 0 0 0 0 50 50 0 0 0 25 50"
            .split_whitespace()
            .map(String::from)
            .collect();
        let mut result = Vec::new();
        let rgb = [9u8, 20, 54, 255, 3, 0];
        run(&args, &rgb[..], &mut result).unwrap();
        assert_eq!(&result[261..], &rgb);
        assert!(run(&args, &rgb[..3], io::sink()).is_err());
        assert!(run(&args, &[0; 7][..], io::sink()).is_err());
        for bad in ["NaN", "101", "-101", "inf"] {
            args[3] = bad.into();
            assert!(run(&args, &rgb[..], io::sink()).is_err());
        }
        assert!(run(&[], &rgb[..], io::sink()).is_err());
    }
}
