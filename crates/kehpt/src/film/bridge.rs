//! Explicit opt-in to an installed Bloodshot CLI. No shell, project-selected
//! executable, auto-install, demo downloads or invocation of a Blood compiler.
use super::*;
use std::{
    io::{Read, Seek},
    process::{Command, Stdio},
    time::Duration,
};

fn command(verb: &str) -> Result<Command> {
    let mut cmd = if let Some(exe) = std::env::var_os("KEHPT_BLOODSHOT") {
        let path = PathBuf::from(exe);
        ensure!(
            path.is_absolute() && path.is_file(),
            "Choose a trusted absolute Bloodshot executable"
        );
        Command::new(path)
    } else {
        Command::new("bloodshot")
    };
    cmd.arg("project").arg(verb).stdin(Stdio::null());
    Ok(cmd)
}

fn capture(mut file: fs::File, limit: u64) -> Result<Vec<u8>> {
    file.rewind()?;
    let mut data = Vec::new();
    file.take(limit).read_to_end(&mut data)?;
    Ok(data)
}

fn invoke(cmd: &mut Command) -> Result<Value> {
    cancelled()?;
    let stdout = tempfile::tempfile()?;
    let stderr = tempfile::tempfile()?;
    let mut child = cmd
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?)
        .spawn()
        .context("Install the Bloodshot CLI or set KEHPT_BLOODSHOT to a trusted executable")?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if let Err(e) = cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let data = capture(stdout, 16 << 20)?;
    let error = capture(stderr, 4096)?;
    let response: Value = serde_json::from_slice(&data).unwrap_or_default();
    if !status.success() || response["ok"] != true {
        let message = serde_json::from_slice::<Value>(&error).unwrap_or_default();
        let detail = response["message"]
            .as_str()
            .or_else(|| message["message"].as_str())
            .unwrap_or_else(|| std::str::from_utf8(&error).unwrap_or_default());
        anyhow::bail!("Bloodshot could not complete the job ({status}). Check the CLI version and media libraries. {}",detail.chars().take(600).collect::<String>());
    }
    Ok(response)
}

fn trusted(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_file() && !path.is_symlink(),
        "Choose a regular local file"
    );
    absolute(path)
}

pub(super) fn check(project: &Path) -> Result<Value> {
    let mut report = invoke(command("validate")?.arg(trusted(project)?).arg("--hash"))?;
    report["film"] = json!("checked");
    Ok(report)
}

pub(super) fn inspect(project: &Path, at: u32) -> Result<Value> {
    let mut result = invoke(
        command("inspect")?
            .arg(trusted(project)?)
            .arg("--at")
            .arg(at.to_string()),
    )?;
    result["film"] = json!("inspected");
    Ok(result)
}

fn project_file(cmd: &mut Command, path: &Path) -> Result<Value> {
    let out = target(path, "json")?;
    // Keep the temporary JSON next to the final project so relative media paths survive.
    let tmp = tempfile::Builder::new()
        .suffix(".json")
        .tempfile_in(out.parent().unwrap())?
        .into_temp_path();
    invoke(cmd.arg("-o").arg(&tmp).arg("--replace"))?;
    let mut report = check(&tmp)?;
    publish_new(tmp, &out)?;
    report["film"] = json!("created");
    report["project"] = json!(out);
    Ok(report)
}

pub(super) fn assemble(project: &Path, inputs: &[PathBuf], timing: Timing) -> Result<Value> {
    timing.dimensions()?;
    let mut cmd = command("init")?;
    for file in inputs {
        cmd.arg(trusted(file)?);
    }
    cmd.arg("--size")
        .arg(timing.size)
        .arg("--rate")
        .arg(timing.fps.to_string())
        .arg("--still-frames")
        .arg((timing.fps * timing.seconds).to_string());
    project_file(&mut cmd, project)
}

pub(super) fn apply(project: &Path, ops: &Path, out: &Path) -> Result<Value> {
    let original = trusted(project)?;
    ensure!(
        original.parent() == destination(out)?.parent(),
        "Save the edit beside the original project"
    );
    let mut cmd = command("apply")?;
    cmd.arg(original).arg("--ops").arg(trusted(ops)?);
    project_file(&mut cmd, out)
}

pub(super) fn output(
    path: &Path,
    out: &Path,
    codec: Option<Codec>,
    from: u32,
    to: Option<u32>,
) -> Result<Value> {
    let info = check(path)?;
    let frames = info["frames"]
        .as_u64()
        .context("Missing Bloodshot frame count")?;
    ensure!(
        u64::from(from) < frames && to.is_none_or(|n| from < n && u64::from(n) <= frames),
        "Frame outside the film"
    );
    let mut cmd = command(if codec.is_some() { "render" } else { "still" })?;
    cmd.arg(trusted(path)?);
    if let Some(codec) = codec {
        cmd.arg("--codec").arg(match codec {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
            Codec::Prores => "prores",
        });
        if from > 0 {
            cmd.arg("--from").arg(from.to_string());
        }
        if let Some(end) = to {
            cmd.arg("--to").arg(end.to_string());
        }
    } else {
        cmd.arg("--at").arg(from.to_string());
    }
    let work = tempfile::tempdir_in(out.parent().unwrap())?;
    let file = work.path().join(format!("output.{}", photo::ext(out)));
    invoke(cmd.arg("-o").arg(&file).arg("--hash"))?;
    ensure!(
        file.is_file() && !file.is_symlink() && file.metadata()?.len() > 0,
        "Bloodshot produced no output"
    );
    let frames = if codec.is_some() {
        to.map(u64::from).unwrap_or(frames) - u64::from(from)
    } else {
        frames
    };
    cancelled()?;
    let hash = digest(&file)?;
    ensure!(copy_verified(&file, out, &hash)?, "Output already exists");
    Ok(
        json!({"film":if codec.is_some(){"rendered"}else{"still"},"output":out,"sha256":hash,"frames":frames,"frame":from,"rate":info["rate"]}),
    )
}
