//! Bounded stdout for optional helpers invoked by the local browser.
use anyhow::{bail, ensure, Context, Result};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn output(cmd: &mut Command, limit: u64, tool: &str, failure: &str) -> Result<Vec<u8>> {
    exchange(cmd, None, limit, tool, failure)
}

pub fn exchange(
    cmd: &mut Command,
    input: Option<Vec<u8>>,
    limit: u64,
    tool: &str,
    failure: &str,
) -> Result<Vec<u8>> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Install {tool} and make it available on PATH"))?;
    // Feed the pipe concurrently so a stalled helper still times out.
    let writer = input.map(|bytes| {
        let mut stdin = child.stdin.take().unwrap();
        thread::spawn(move || stdin.write_all(&bytes))
    });
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(limit + 1).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < Duration::from_secs(45) => {
                thread::sleep(Duration::from_millis(15))
            }
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                outcome?;
                bail!("{tool} timed out. Try a shorter or smaller selection.")
            }
        }
    };
    let data = reader
        .join()
        .map_err(|_| anyhow::anyhow!("{tool} read failed"))??;
    ensure!(
        data.len() as u64 <= limit,
        "{tool} response too large. Use a smaller selection."
    );
    ensure!(status.success(), "{failure}");
    if let Some(writer) = writer {
        writer
            .join()
            .map_err(|_| anyhow::anyhow!("{tool} input failed"))??;
    }
    Ok(data)
}
