//! Pair decoded frames in presentation order, spooling ffprobe output to disk.
//! Reject an encode if it changes cadence, the origin or audio alignment.
use super::{
    text,
    tools::{self, path},
};
use anyhow::{Context, Result, ensure};
use num_rational::BigRational as Time;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    path::Path,
};

pub fn inspect(input: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&tools::run(
        "ffprobe",
        &[
            "-v",
            "error",
            "-of",
            "json",
            "-show_streams",
            "-show_format",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            path(input)?,
        ],
    )?)?)
}
pub fn stream<'a>(probe: &'a Value, kind: &str) -> Option<&'a Value> {
    probe["streams"]
        .as_array()?
        .iter()
        .find(|s| s["codec_type"] == kind)
}

fn stamps(source: &Path) -> Result<impl Iterator<Item = Result<i64>>> {
    let result = tools::spool(
        "ffprobe",
        &[
            "-v",
            "error",
            "-err_detect",
            "explode",
            "-select_streams",
            "v:0",
            "-show_entries",
            "frame=best_effort_timestamp",
            "-of",
            "default=nk=1:nw=1",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            path(source)?,
        ],
        true,
    )?;
    Ok(BufReader::new(result)
        .lines()
        .filter(|line| !matches!(line,Ok(s) if s.trim().is_empty()))
        .map(|line| Ok(line?.trim().parse()?)))
}

fn integer(n: i64) -> Time {
    Time::from_integer(n.into())
}
fn abs(t: Time) -> Time {
    if t < integer(0) { -t } else { t }
}

fn decimal(s: &str) -> Result<Time> {
    if let Some((whole, frac)) = s.split_once('.') {
        ensure!(
            frac.len() <= 18 && frac.bytes().all(|b| b.is_ascii_digit()),
            "Invalid time"
        );
        return Ok(format!("{whole}{frac}/1{}", "0".repeat(frac.len())).parse()?);
    }
    Ok(s.parse()?)
}

fn audio(input: &Value, output: &Value, src: &Time, dst: &Time) -> Result<Value> {
    match (stream(input, "audio"), stream(output, "audio")) {
        (None, None) => Ok(Value::Null),
        (Some(a), Some(b)) => {
            let before = decimal(text(a, "start_time")?)? - src;
            let after = decimal(text(b, "start_time")?)? - dst;
            let rate = text(b, "sample_rate")?.parse::<i64>()?;
            ensure!(rate > 0, "Invalid audio rate");
            let tolerance = Time::new(1024.into(), rate.into()) + Time::new(2.into(), 1000.into());
            ensure!(
                abs(&before - &after) <= tolerance,
                "Audio offset changed beyond one AAC frame plus 2 ms"
            );
            Ok(
                json!({"sourceOffset":before.to_string(),"proxyOffset":after.to_string(),"tolerance":tolerance.to_string()}),
            )
        }
        _ => anyhow::bail!("Audio track changed"),
    }
}

struct Frames {
    count: u64,
    first: (i64, i64),
    last: i64,
    drift: Time,
}
fn pairs(
    source: &Path,
    proxy: &Path,
    output: &Path,
    src_unit: &Time,
    dst_unit: &Time,
) -> Result<Frames> {
    let mut before = stamps(source)?;
    let mut after = stamps(proxy)?;
    let mut map = BufWriter::new(File::create_new(output)?);
    let mut count = 0;
    let mut drift = integer(0);
    let mut first = (0, 0);
    let mut last = (0, 0);
    loop {
        let (src, dst) = match (before.next(), after.next()) {
            (None, None) => break,
            (Some(a), Some(b)) => (a?, b?),
            _ => anyhow::bail!("Frame count changed during encode"),
        };
        if count == 0 {
            first = (src, dst);
        } else {
            ensure!(
                src > last.0 && dst > last.1,
                "Non-increasing presentation timestamp"
            );
        }
        let elapsed_src =
            integer(src.checked_sub(first.0).context("Timestamp overflow")?) * src_unit;
        let elapsed_dst =
            integer(dst.checked_sub(first.1).context("Timestamp overflow")?) * dst_unit;
        drift = drift.max(abs(elapsed_src - elapsed_dst));
        ensure!(
            drift <= *dst_unit,
            "Proxy drift exceeds one proxy clock tick"
        );
        map.write_all(&src.to_be_bytes())?;
        map.write_all(&dst.to_be_bytes())?;
        count += 1;
        last = (src, dst);
    }
    ensure!(count > 0, "No decodable frames");
    map.flush()?;
    Ok(Frames {
        count,
        first,
        last: last.1,
        drift,
    })
}

pub fn build(source: &Path, original: &Value, stage: &Path) -> Result<Value> {
    let proxy = stage.join("proxy.mp4");
    let rendered = inspect(&proxy)?;
    let before = stream(original, "video").context("Missing original video")?;
    let after = stream(&rendered, "video").context("Missing proxy video")?;
    let src_unit = text(before, "time_base")?.parse::<Time>()?;
    let dst_unit = text(after, "time_base")?.parse::<Time>()?;
    ensure!(
        src_unit > integer(0) && dst_unit > integer(0),
        "Invalid video clock"
    );
    let frames = pairs(
        source,
        &proxy,
        &stage.join("frames.bin"),
        &src_unit,
        &dst_unit,
    )?;
    let src = integer(frames.first.0) * &src_unit;
    let dst = integer(frames.first.1) * &dst_unit;
    let origin = decimal(original["format"]["start_time"].as_str().unwrap_or("0"))?;
    ensure!(
        abs(&src - origin - &dst) <= Time::new(1.into(), 1000.into()).max(dst_unit.clone()),
        "Proxy start differs from source timeline"
    );
    let end =
        integer(after["duration_ts"].as_i64().context("No proxy duration")?) * &dst_unit + &dst;
    ensure!(
        end > integer(frames.last) * &dst_unit,
        "Invalid final frame duration"
    );
    Ok(
        json!({"frames":frames.count,"sourceTimeBase":src_unit.to_string(),"proxyTimeBase":dst_unit.to_string(),
        "firstSourcePts":frames.first.0,"firstProxyPts":frames.first.1,"proxyEnd":end.to_string(),
        "maxDrift":frames.drift.to_string(),"audio":audio(original,&rendered,&src,&dst)?,
        "duration":text(&rendered["format"],"duration")?}),
    )
}
