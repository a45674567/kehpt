//! Private engine → desktop draft frames. One RGB picture covers a half-open
//! run of identical frames. Validate the fixed-size header before allocating.
use std::io::{self, Read, Write};

pub const EDGE: u32 = 640;

/// Seek a local recording and normalize its duration to the same 48 kHz
/// sample boundaries for movie export and the desktop sound preview.
pub fn recording(
    command: &mut std::process::Command,
    path: &std::path::Path,
    from: u32,
    end: u32,
    fps: u32,
) -> io::Result<String> {
    if !path.is_absolute() || path.is_symlink() || !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a local audio file",
        ));
    }
    if !(1..=60).contains(&fps) || end <= from || end > fps * 3600 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid recording range",
        ));
    }
    let seek = f64::from(from) / f64::from(fps);
    let rate = u64::from(fps);
    let samples = (u64::from(end - from) * 48000 + rate / 2) / rate;
    command
        .args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "wav,flac,mp3,aiff",
            "-ss",
            &seek.to_string(),
            "-i",
        ])
        .arg(path);
    Ok(format!(
        "aresample=48000,asetpts=N/SR/TB,apad=whole_len={samples},atrim=end_sample={samples}"
    ))
}

#[derive(Debug, PartialEq)]
pub struct Picture {
    pub size: [u32; 2],
    pub fps: u32,
    pub until: u32,
    pub rgb: Vec<u8>,
}

impl Picture {
    pub fn write(&self, mut out: impl Write) -> io::Result<()> {
        out.write_all(b"KFP1")?;
        for value in [self.size[0], self.size[1], self.fps, self.until] {
            out.write_all(&value.to_le_bytes())?;
        }
        out.write_all(&self.rgb)?;
        out.flush()
    }

    pub fn read(mut input: impl Read, frame: u32, end: u32) -> io::Result<Self> {
        let mut header = [0; 20];
        input.read_exact(&mut header)?;
        let number = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap());
        let size = [number(4), number(8)];
        let fps = number(12);
        let until = number(16);
        if &header[..4] != b"KFP1"
            || !size.iter().all(|v| (1..=EDGE).contains(v))
            || !(1..=60).contains(&fps)
            || until <= frame
            || until > end
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid film preview",
            ));
        }
        let mut rgb = vec![0; (size[0] * size[1] * 3) as usize];
        input.read_exact(&mut rgb)?;
        Ok(Self {
            size,
            fps,
            until,
            rgb,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_lengths_and_truncated_pictures() {
        let pic = Picture {
            size: [2, 1],
            fps: 60,
            until: 9,
            rgb: vec![42; 6],
        };
        let mut buf = Vec::new();
        pic.write(&mut buf).unwrap();
        assert_eq!(Picture::read(&buf[..], 8, 9).unwrap(), pic);
        assert!(Picture::read(&buf[..], 9, 10).is_err());
        assert!(Picture::read(&buf[..], 7, 8).is_err());
        assert!(Picture::read(&buf[..25], 8, 9).is_err());
        for offset in [0, 4, 8, 12, 16] {
            let mut bad = buf.clone();
            bad[offset..offset + 4].fill(255);
            assert_eq!(
                Picture::read(&bad[..], 8, 9).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}
