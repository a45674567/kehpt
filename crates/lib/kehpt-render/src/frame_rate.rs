//! Exact film rates shared by project creation, picture playback and audio.
use std::{fmt, io, str::FromStr, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRate {
    pub(crate) numerator: u32,
    pub(crate) denominator: u32,
}

impl FrameRate {
    pub const CINEMA: Self = Self::integer(24);
    pub const OPTIONS: [Self; 10] = [
        Self::fractional(24000),
        Self::CINEMA,
        Self::integer(25),
        Self::fractional(30000),
        Self::integer(30),
        Self::fractional(48000),
        Self::integer(48),
        Self::integer(50),
        Self::fractional(60000),
        Self::integer(60),
    ];

    const fn integer(numerator: u32) -> Self {
        Self {
            numerator,
            denominator: 1,
        }
    }
    const fn fractional(numerator: u32) -> Self {
        Self {
            numerator,
            denominator: 1001,
        }
    }

    pub(crate) fn checked(n: u32, d: u32) -> io::Result<Self> {
        match (n, d) {
            (1..=60, 1) => Ok(Self::integer(n)),
            (24000 | 30000 | 48000 | 60000, 1001) => Ok(Self::fractional(n)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Use 1–60 whole fps, 23.976, 29.97, 47.952 or 59.94 fps",
            )),
        }
    }

    pub fn label(self) -> String {
        match self.numerator {
            24000 => "23.976".into(),
            30000 => "29.97".into(),
            48000 => "47.952".into(),
            60000 => "59.94".into(),
            n => n.to_string(),
        }
    }

    pub fn whole_frames(self, seconds: u32) -> u32 {
        self.frames(seconds, 0)
    }

    /// Round the cumulative time once at each cut to avoid compounding a
    /// fraction of a frame on every shot.
    pub fn nearest_frame(self, seconds: u32) -> u32 {
        self.frames(seconds, self.denominator / 2)
    }

    fn frames(self, seconds: u32, bias: u32) -> u32 {
        let frames = (u64::from(seconds) * u64::from(self.numerator) + u64::from(bias))
            / u64::from(self.denominator);
        u32::try_from(frames).unwrap_or(u32::MAX)
    }

    pub fn limit(self) -> u32 {
        self.whole_frames(3600)
    }

    pub fn frame_at(self, elapsed: Duration) -> u32 {
        let frames = elapsed.as_nanos() * u128::from(self.numerator)
            / (1_000_000_000 * u128::from(self.denominator));
        u32::try_from(frames).unwrap_or(u32::MAX)
    }

    pub fn deadline(self, frame: u32) -> Duration {
        let ns = (u128::from(frame) * u128::from(self.denominator) * 1_000_000_000)
            .div_ceil(u128::from(self.numerator));
        Duration::from_nanos(ns as u64)
    }

    pub(crate) fn sample(self, frame: u32) -> u64 {
        let n = u64::from(self.numerator);
        (u64::from(frame) * 48000 * u64::from(self.denominator) + n / 2) / n
    }
}

impl fmt::Display for FrameRate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.numerator)?;
        if self.denominator != 1 {
            write!(f, "/{}", self.denominator)?;
        }
        Ok(())
    }
}

impl FromStr for FrameRate {
    type Err = io::Error;
    fn from_str(s: &str) -> io::Result<Self> {
        match s {
            "23.976" | "24000/1001" => Ok(Self::fractional(24000)),
            "29.97" | "30000/1001" => Ok(Self::fractional(30000)),
            "47.952" | "48000/1001" => Ok(Self::fractional(48000)),
            "59.94" | "60000/1001" => Ok(Self::fractional(60000)),
            _ => Self::checked(s.parse().unwrap_or(0), 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_rates_keep_exact_frame_and_audio_boundaries() {
        for (label, n) in [
            ("23.976", 24000),
            ("29.97", 30000),
            ("47.952", 48000),
            ("59.94", 60000),
        ] {
            let rate = label.parse::<FrameRate>().unwrap();
            assert_eq!(rate.to_string(), format!("{n}/1001"));
            assert_eq!(rate.to_string().parse::<FrameRate>().unwrap(), rate);
            assert_eq!(rate.label(), label);
            assert!(FrameRate::OPTIONS.contains(&rate));
            assert_eq!(rate.deadline(n), Duration::from_secs(1001));
            assert_eq!(rate.sample(n), 48_048_000);
            let hour = Duration::from_secs(3600);
            assert!(rate.deadline(rate.limit()) <= hour);
            assert!(rate.deadline(rate.limit() + 1) > hour);
            for f in 1..=rate.limit() {
                let t = rate.deadline(f);
                assert_eq!(rate.frame_at(t), f);
                assert_eq!(rate.frame_at(t - Duration::from_nanos(1)), f - 1);
            }
        }
        for invalid in ["0", "61", "29.9", "30/0", "30000/1000", "0/1001", "-1", ""] {
            assert!(invalid.parse::<FrameRate>().is_err());
        }
    }
}
