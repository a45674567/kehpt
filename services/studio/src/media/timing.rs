//! Presentation timestamps are pairs of signed big-endian integers. Look up
//! the last proxy frame at or before a request, preserving rational clocks.
use super::{Asset, text, tools};
use crate::{files, manifest::Package, vault::Vault};
use anyhow::{Context, Result, ensure};
use num_rational::BigRational as Time;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

fn millis(ms: u64) -> Time {
    Time::new(ms.into(), 1000.into())
}

fn unit(clock: &Value, field: &str) -> Result<Time> {
    let n = text(clock, field)?.parse::<Time>()?;
    ensure!(n > Time::from_integer(0.into()), "Invalid video clock");
    Ok(n)
}
pub struct Clock {
    proxy: Time,
    start: Time,
    end: Time,
}
impl Clock {
    pub fn read(info: &Value) -> Result<Self> {
        let clock = &info["timeline"];
        let proxy = unit(clock, "proxyTimeBase")?;
        let first = clock["firstProxyPts"]
            .as_i64()
            .context("Missing initial timestamp")?;
        let start = &proxy * Time::from_integer(first.into());
        let end = text(clock, "proxyEnd")?.parse()?;
        ensure!(end > start, "Empty video timeline");
        Ok(Self { proxy, start, end })
    }
    pub fn contains(&self, start: u64, end: u64) -> bool {
        start < end && self.start <= millis(start) && millis(end) <= self.end
    }
}

fn verified(root: &Path, info: &Value, name: &str) -> Result<File> {
    let mut file = files::regular(root, Path::new(name))?;
    let hash = files::stream(
        file.try_clone()?,
        std::io::sink(),
        file.metadata()?.len(),
        false,
    )?;
    ensure!(
        hash.digest == text(&info["artifacts"], name)?,
        "Proxy or frame map changed. Reindex this revision"
    );
    file.rewind()?;
    Ok(file)
}

fn pair(map: &mut File, index: u64) -> Result<(i64, i64)> {
    map.seek(SeekFrom::Start(index * 16))?;
    let mut stamp = [0; 8];
    map.read_exact(&mut stamp)?;
    let src = i64::from_be_bytes(stamp);
    map.read_exact(&mut stamp)?;
    Ok((src, i64::from_be_bytes(stamp)))
}

pub struct FrameMap {
    map: File,
    frames: u64,
    clock: Clock,
}
impl FrameMap {
    pub fn open(v: &Vault, info: &Value) -> Result<Self> {
        let render = text(info, "render")?;
        ensure!(
            render.len() == 64 && render.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid render key"
        );
        let root = v.root.join("renders").join(render);
        let map = verified(&root, info, "frames.bin")?;
        verified(&root, info, "proxy.mp4")?;
        let frames = info["timeline"]["frames"]
            .as_u64()
            .context("Missing frame count")?;
        ensure!(
            frames > 0 && frames.checked_mul(16) == Some(map.metadata()?.len()),
            "Wrong frame map length"
        );
        Ok(Self {
            map,
            frames,
            clock: Clock::read(info)?,
        })
    }
    fn at(&mut self, ms: u64) -> Result<(u64, i64, i64)> {
        let when = millis(ms);
        ensure!(
            self.clock.start <= when && when < self.clock.end,
            "Outside video frame range"
        );
        let (mut lo, mut hi) = (0, self.frames);
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            let (_, pts) = pair(&mut self.map, mid)?;
            if &self.clock.proxy * Time::from_integer(pts.into()) <= when {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (src, dst) = pair(&mut self.map, lo)?;
        Ok((lo, src, dst))
    }
    pub fn interval(&mut self, start: u64, end: u64) -> Result<()> {
        ensure!(start < end, "Invalid interval");
        self.at(start)?;
        self.at(end - 1)?;
        Ok(())
    }
}

pub fn locate(v: &Vault, rev: &str, fid: &str, ms: u64, png: Option<&Path>) -> Result<Value> {
    let asset = Asset::video(&v.db, rev, fid)?;
    let info = &asset.info;
    let mut map = FrameMap::open(v, info)?;
    let (frame, src, dst) = map.at(ms)?;
    let scale = unit(&info["timeline"], "sourceTimeBase")?;
    let mut result = json!({"file":fid,"revision":rev,"sourceDigest":asset.digest,
        "proxyDigest":info["artifacts"]["proxy.mp4"],"frame":frame,"proxyMs":ms,"proxyPts":dst,
        "proxyTimeBase":map.clock.proxy.to_string(),"sourcePts":src,"sourceTimeBase":scale.to_string(),
        "sourceSeconds":(scale*Time::from_integer(src.into())).to_string()});
    if let Some(output) = png {
        save(v, rev, fid, &asset.digest, frame, output)?;
        result["png"] = json!(output);
    }
    Ok(result)
}

fn save(v: &Vault, rev: &str, fid: &str, digest: &str, frame: u64, output: &Path) -> Result<()> {
    let absolute = std::path::absolute(output)?;
    let parent = absolute
        .parent()
        .context("Missing destination")?
        .canonicalize()?;
    ensure!(
        output
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png"))
            && !parent.starts_with(&v.root)
            && absolute.symlink_metadata().is_err(),
        "Choose a new external PNG"
    );
    v.verify(rev)?;
    let raw = v.stored(rev)?;
    let package = Package::decode(&raw)?;
    let (_, record) = package
        .files()
        .find(|(id, _)| *id == fid)
        .context("Unknown file")?;
    ensure!(digest == record.get("sha256"), "Different source version");
    let source = v.folder(rev)?.join(record.get("path"));
    let raw = tools::run(
        "ffmpeg",
        &[
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            tools::path(&source)?,
            "-map",
            "0:v:0",
            "-map_metadata",
            "-1",
            "-map_metadata:s",
            "-1",
            "-vf",
            &format!("select=eq(n\\,{frame})"),
            "-frames:v",
            "1",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "-",
        ],
    )?;
    ensure!(
        raw.starts_with(b"\x89PNG\r\n\x1a\n"),
        "No frame at that moment"
    );
    files::write_new(
        &parent.join(absolute.file_name().context("Missing PNG name")?),
        &raw,
    )
}
