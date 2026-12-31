//! Bounded stdout for optional helpers invoked by the local browser.
use anyhow::{bail, ensure, Context, Result};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn output(cmd: &mut Command, limit: u64, tool: &str, failure: &str) -> Result<Vec<u8>> {
    exchange(cmd, Worker::External, limit, tool, failure)
}

enum Worker {
    External,
    Mask(Vec<u8>),
}

/// The model runs in Kehpt's own read-only child, never as a command on PATH.
pub(crate) fn mask(
    cmd: &mut Command,
    input: Vec<u8>,
    limit: u64,
    model: &str,
    failure: &str,
) -> Result<Vec<u8>> {
    exchange(cmd, Worker::Mask(input), limit, model, failure)
}

fn exchange(
    cmd: &mut Command,
    worker: Worker,
    limit: u64,
    tool: &str,
    failure: &str,
) -> Result<Vec<u8>> {
    let (input, timeout) = match worker {
        Worker::External => (None, Duration::from_secs(45)),
        Worker::Mask(data) => (Some(data), Duration::from_secs(180)),
    };
    let masking = input.is_some();
    let stop = crate::transfer::stop_token();
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| if masking {
            format!("Kehpt could not start its {tool} worker. Restart Kehpt and try again. Your edits are unchanged.")
        }else{format!("Install {tool} and make it available on PATH")})?;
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
            Ok(None) if masking && stop() => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::transfer::stopped(
                    "Mask stopped. Your edits are unchanged.",
                ));
            }
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(15)),
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                outcome?;
                if masking {
                    bail!("{tool} timed out. Close other applications and try again. Your edits are unchanged.");
                }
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

#[test]
fn mask_worker_launch_failure_does_not_suggest_installing_a_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(dir.path().join("missing-engine"));
    let err = mask(&mut cmd, vec![], 1, "ViTMatte", "failed")
        .unwrap_err()
        .to_string();
    assert!(err.contains("Restart Kehpt") && !err.contains("PATH"));
}
