//! Run decoders without a shell. Spool long timestamp streams to an anonymous
//! file. The caller can consume them in order without retaining a frame array.
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn path(p: &Path) -> Result<&str> {
    p.to_str().context("Expected UTF-8 path")
}

pub fn spool(program: &str, args: &[&str], strict: bool) -> Result<File> {
    let mut stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()
        .with_context(|| format!("Cannot start {program}"))?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < Duration::from_secs(3600) => {
                thread::sleep(Duration::from_millis(5));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                result?;
                anyhow::bail!("{program} timed out");
            }
        }
    };
    ensure!(status.success(), "{program} failed with {status}");
    ensure!(
        !strict || stderr.metadata()?.len() == 0,
        "Decoder reported errors"
    );
    stdout.rewind()?;
    Ok(stdout)
}

pub fn run(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let mut stream = spool(program, args, false)?;
    ensure!(
        stream.metadata()?.len() <= 128 * 1024 * 1024,
        "Oversized {program} output"
    );
    let mut data = Vec::new();
    stream.read_to_end(&mut data)?;
    Ok(data)
}
