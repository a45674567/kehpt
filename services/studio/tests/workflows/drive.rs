use super::{REV, call, path, reference, sample, string};
use anyhow::{Context, Result, ensure};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

const VIDEO: &str = "data/Sequence.mp4";
const BLOCK: usize = 65536;
const BIN: &str = env!("CARGO_BIN_EXE_kehpt-studio");
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

struct Fixture {
    _tmp: tempfile::TempDir,
    vault: PathBuf,
    map: PathBuf,
    config: PathBuf,
    job: PathBuf,
    seal: String,
    quota: &'static str,
}
impl Fixture {
    fn new() -> Result<Self> {
        let tmp = tempfile::tempdir()?;
        let vault = tmp.path().join("vault");
        let config = tmp.path().join("rclone.conf");
        let map = tmp.path().join("map.json");
        let job = tmp.path().join("job");
        fs::create_dir_all(job.join("data"))?;
        for name in ["Project.ml", super::KEY, VIDEO] {
            fs::copy(sample().join(name), job.join(name))?;
        }
        fs::write(
            &config,
            format!(
                "[testdrive]\ntype = alias\nremote = {}\n",
                tmp.path().display()
            ),
        )?;
        let receipt = call(
            &vault,
            &[
                "drive-map",
                path(&job.join("Project.ml")),
                path(&map),
                "--block-bytes",
                "65536",
            ],
            0,
        )?;
        let seal = string(&receipt, "mapSha256").to_owned();
        assert_eq!(receipt["blocks"], 5);
        assert_eq!(seal, sha(&fs::read(&map)?));
        Ok(Self {
            _tmp: tmp,
            vault,
            map,
            config,
            job,
            seal,
            quota: "131072",
        })
    }
    fn origin(&self) -> [&str; 7] {
        [
            "testdrive",
            "job",
            path(&self.map),
            "--expect",
            &self.seal,
            "--cache-bytes",
            self.quota,
        ]
    }
    fn warm(&self, extra: &[&str], code: i32) -> Result<Value> {
        call(
            &self.vault,
            &[
                &["drive-warm"][..],
                &self.origin(),
                &[VIDEO, "--offline"],
                extra,
            ]
            .concat(),
            code,
        )
    }
    fn command(&self, action: &str) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.arg("--vault")
            .arg(&self.vault)
            .arg(action)
            .args(self.origin())
            .env("RCLONE_CONFIG", &self.config);
        cmd
    }
    fn server(&self, extra: &[&str]) -> Result<Server> {
        let mut cmd = self.command("drive");
        if extra.contains(&"--offline") {
            cmd.env_clear().env("PATH", "");
        }
        let child = cmd.args(extra).stdout(Stdio::piped()).spawn()?;
        let mut server = Server {
            child,
            url: String::new(),
        };
        let mut intro = String::new();
        BufReader::new(server.child.stdout.as_mut().context("Missing stdout")?)
            .read_line(&mut intro)?;
        let hello: Value = serde_json::from_str(&intro)?;
        assert_eq!(hello["revision"], REV);
        assert_eq!(hello["files"], json!([super::KEY, VIDEO]));
        server.url = string(&hello, "url").into();
        ensure!(
            server.url.starts_with("http://127.0.0.1:"),
            "Expected loopback"
        );
        Ok(server)
    }
    fn pin(&self) -> Result<()> {
        call(
            &self.vault,
            &["publish", path(&self.job.join("Project.ml"))],
            0,
        )?;
        Ok(())
    }
    fn cache(&self) -> PathBuf {
        self.vault
            .join("renders")
            .join(format!("drive-{}", sha(b"testdrive:job")))
    }
    fn entry(&self, n: usize) -> PathBuf {
        self.cache()
            .join(sha(format!("{}:{VIDEO}:{n}", self.seal).as_bytes()))
    }
}

struct Server {
    child: Child,
    url: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn stop(mut self) -> Result<Value> {
        let pid = Pid::from_raw(i32::try_from(self.child.id())?).context("Invalid process")?;
        kill_process(pid, Signal::INT)?;
        let mut data = Vec::new();
        self.child
            .stdout
            .take()
            .context("Missing statistics")?
            .read_to_end(&mut data)?;
        ensure!(self.child.wait()?.success(), "Bridge shutdown failed");
        Ok(serde_json::from_slice(&data)?)
    }
    fn request(&self, method: &str, file: &str, headers: &str) -> Result<(String, Vec<u8>)> {
        let (addr, base) = self
            .url
            .trim_start_matches("http://")
            .split_once('/')
            .context("No address")?;
        let mut socket = TcpStream::connect(addr)?;
        socket.set_read_timeout(Some(Duration::from_secs(12)))?;
        let prefix = if file.starts_with('/') {
            String::new()
        } else {
            format!("/{base}")
        };
        write!(
            socket,
            "{method} {prefix}{file} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n{headers}\r\n"
        )?;
        let mut raw = Vec::new();
        socket.read_to_end(&mut raw)?;
        let i = raw
            .windows(4)
            .position(|p| p == b"\r\n\r\n")
            .context("Missing response")?;
        let body = raw.split_off(i + 4);
        Ok((String::from_utf8(raw)?.to_ascii_lowercase(), body))
    }
    fn get(&self, range: &str, expected: u16) -> Result<Vec<u8>> {
        let (head, data) = self.request("GET", VIDEO, &format!("Range: bytes={range}\r\n"))?;
        ensure!(
            head.starts_with(&format!("http/1.1 {expected} ")),
            "Unexpected status {}",
            head.lines().next().unwrap_or_default()
        );
        Ok(data)
    }
}

#[test]
fn block_maps_lock_and_offline_pin_integrity() -> Result<()> {
    let f = Fixture::new()?;
    let raw = fs::read(&f.map)?;
    let mut map: Value = serde_json::from_slice(&raw)?;
    let movie = fs::read(f.job.join(VIDEO))?;
    assert_eq!(
        map["hashes"][VIDEO],
        json!(movie.chunks(BLOCK).map(sha).collect::<Vec<_>>())
    );
    let manifest = f.job.join("Project.ml");
    call(&f.vault, &["drive-map", path(&manifest), path(&f.map)], 1)?;
    assert_eq!(fs::read(&f.map)?, raw);
    f.warm(&[], 1)?;
    f.pin()?;
    let ready = f.warm(&[], 0)?;
    assert_eq!(ready["pinReads"], 4);
    assert_eq!(ready["cacheBytes"], 0);
    let server = f.server(&["--offline"])?;
    assert!(
        f.warm(&[], 1)?
            .as_str()
            .context("no message")?
            .contains("already has this drive open")
    );
    let folder = f.vault.join("packages").join(sha(&fs::read(&manifest)?));
    fs::write(folder.join(VIDEO), vec![1; movie.len()])?;
    server.get("0-1", 503)?;
    assert_eq!(server.stop()?["remoteReads"], 0);
    map["hashes"][VIDEO].as_array_mut().context("map")?.pop();
    let altered = serde_json::to_vec(&map)?;
    fs::write(&f.map, &altered)?;
    f.warm(&[], 1)?;
    let mut f = f;
    f.seal = sha(&altered);
    let err = f.warm(&[], 1)?;
    assert!(
        err.as_str()
            .context("message")?
            .contains("Invalid block map")
    );
    Ok(())
}

#[test]
fn loopback_validates_ranges_paths_and_headers() -> Result<()> {
    let f = Fixture::new()?;
    f.pin()?;
    let server = f.server(&["--offline"])?;
    let bytes = fs::read(f.job.join(VIDEO))?;
    let (head, empty) = server.request("HEAD", VIDEO, "")?;
    assert!(head.contains(&format!("content-length: {}", bytes.len())) && empty.is_empty());
    assert!(head.contains("cache-control: private, no-store"));
    for invalid in [
        "-0",
        "10-3",
        "0-5,6-9",
        "999999-",
        "-",
        "1- 3",
        "000000000000000000001-",
    ] {
        server.get(invalid, 416)?;
    }
    let (duplicate, _) = server.request("GET", VIDEO, "Range: bytes=0-2\r\nRange: bytes=-4\r\n")?;
    assert!(duplicate.contains("416") && duplicate.contains("content-range: bytes */223993"));
    for name in [
        "/data/Sequence.mp4",
        "../Project.ml",
        "%2e%2e/private",
        "data/unknown.mp4",
        "Project.ml?x",
    ] {
        assert!(
            server
                .request("GET", name, "")?
                .0
                .starts_with("http/1.1 404")
        );
    }
    assert!(
        server
            .request("PUT", VIDEO, "")?
            .0
            .starts_with("http/1.1 501")
    );
    assert_eq!(
        server.request("GET", "Project.ml", "")?.1,
        fs::read(f.job.join("Project.ml"))?
    );
    assert_eq!(server.get("65530-65574", 206)?, bytes[65530..65575]);
    assert_eq!(server.get("-10", 206)?, bytes[bytes.len() - 10..]);
    assert_eq!(server.get("65536-", 206)?, bytes[BLOCK..]);
    assert_eq!(server.request("GET", VIDEO, "")?.1, bytes);
    let stats = server.stop()?;
    assert_eq!(stats["remoteReads"], 0);
    assert_eq!(stats["pinReads"], 10);
    Ok(())
}

#[test]
fn plan_mount_without_executing_or_leaking_a_url() -> Result<()> {
    let f = Fixture::new()?;
    let dest = f.job.join("mount");
    fs::create_dir(&dest)?;
    let plan = [&["drive"][..], &f.origin(), &["--mountpoint", path(&dest)]].concat();
    let output = call(&f.vault, &plan, 0)?;
    assert_eq!(output["command"][4], "--read-only");
    assert_eq!(output["command"][6], "off");
    assert!(!output.to_string().contains("127.0.0.1"));
    fs::write(dest.join("existing"), b"file")?;
    call(&f.vault, &plan, 1)?;
    Ok(())
}

#[test]
#[ignore = "requires the reference environment and rclone with a local alias"]
fn compatible_maps_and_offline_reopen_in_both_directions() -> Result<()> {
    let f = Fixture::new()?;
    let prior = f.job.join("python.json");
    let receipt = reference(
        &f.vault,
        &[
            "drive-map",
            path(&f.job.join("Project.ml")),
            path(&prior),
            "--block-bytes",
            "65536",
        ],
        true,
    )?;
    assert_eq!(receipt["mapSha256"], f.seal);
    assert_eq!(fs::read(prior)?, fs::read(&f.map)?);
    let part = ["--offset", "65535", "--length", "2"];
    let out = f.command("drive-warm").arg(VIDEO).args(part).output()?;
    ensure!(out.status.success(), "rclone preload failed");
    let ready: Value = serde_json::from_slice(&out.stdout)?;
    assert_eq!(ready["readyBytes"], 131_072);
    let args = [
        &["drive-warm"][..],
        &f.origin(),
        &[VIDEO, "--offline"],
        &part,
    ]
    .concat();
    let reopened = reference(&f.vault, &args, true)?;
    assert_eq!(reopened["hits"], 2);
    // A coarse filesystem clock can tie two hits. Give the first block an
    // unambiguous older timestamp before checking cross-process eviction.
    fs::File::open(f.entry(0))?.set_modified(std::time::UNIX_EPOCH)?;
    let output = Command::new("python3")
        .arg("-B")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("studio.py"))
        .arg("--vault")
        .arg(&f.vault)
        .arg("drive-warm")
        .args(f.origin())
        .arg(VIDEO)
        .args(["--offset", "131072", "--length", "2"])
        .env("RCLONE_CONFIG", &f.config)
        .output()?;
    ensure!(output.status.success(), "Reference preload failed");
    assert_eq!(
        f.warm(&["--offset", "131072", "--length", "2"], 0)?["hits"],
        1
    );
    assert!(!f.entry(0).exists());
    assert_eq!(call(&f.vault, &["pin-status", REV], 2)?["pinned"], false);
    Ok(())
}

#[test]
#[ignore = "requires rclone with a local alias"]
fn interruption_and_corruption_never_supply_wrong_bytes() -> Result<()> {
    let f = Fixture::new()?;
    let video = f.job.join(VIDEO);
    let original = fs::read(&video)?;
    let server = f.server(&[])?;
    assert_eq!(server.get("0-2", 206)?, &original[..3]);
    let mut altered = original.clone();
    altered[BLOCK..].fill(0);
    fs::write(&video, &altered)?;
    let (headers, body) = server.request("GET", VIDEO, "")?;
    assert!(headers.contains("content-length: 223993"));
    assert_eq!(body, original[..BLOCK]);
    assert_eq!(server.get("65536-", 503)?, Vec::<u8>::new());
    assert!(!f.entry(1).exists());
    fs::write(&video, &original)?;
    assert_eq!(server.request("GET", VIDEO, "")?.1, original);
    fs::write(f.entry(3), b"bad")?;
    let removed = f.job.with_file_name("offline");
    fs::rename(&f.job, &removed)?;
    server.get("-20", 503)?;
    assert!(!f.entry(3).exists());
    fs::rename(removed, &f.job)?;
    assert_eq!(server.get("-20", 206)?, original[original.len() - 20..]);
    let stats = server.stop()?;
    assert_eq!(stats["corrupt"], 1);
    assert_eq!(stats["failures"], 3);
    assert!(stats["cacheBytes"].as_u64().context("size")? <= 131_072);
    assert_eq!(call(&f.vault, &["pin-status", REV], 2)?["pinned"], false);
    Ok(())
}

#[test]
#[ignore = "requires rclone with a local alias"]
fn client_reads_and_parallel_misses_share_verified_blocks() -> Result<()> {
    let f = Fixture::new()?;
    let server = f.server(&[])?;
    fs::write(f.job.join("secret.txt"), b"unlisted")?;
    let rclone = |args: &[&str]| -> Result<Vec<u8>> {
        let out = Command::new("rclone")
            .args(args)
            .env("RCLONE_CONFIG", &f.config)
            .env("RCLONE_HTTP_URL", &server.url)
            .env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1")
            .output()?;
        ensure!(out.status.success(), "rclone bridge client failed");
        Ok(out.stdout)
    };
    let mut names = String::from_utf8(rclone(&["lsf", ":http:", "-R", "--files-only"])?)?
        .lines()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["Project.ml", super::KEY, VIDEO]);
    assert!(!f.entry(0).exists());
    let movie = fs::read(f.job.join(VIDEO))?;
    std::thread::scope(|scope| -> Result<()> {
        let reads = (0..8)
            .map(|_| scope.spawn(|| server.get("10-24", 206)))
            .collect::<Vec<_>>();
        for handle in reads {
            assert_eq!(handle.join().expect("range worker")?, movie[10..25]);
        }
        Ok(())
    })?;
    assert_eq!(
        rclone(&[
            "cat",
            ":http:data/Sequence.mp4",
            "--offset",
            "65530",
            "--count",
            "45"
        ])?,
        movie[65530..65575]
    );
    let stats = server.stop()?;
    assert_eq!(stats["remoteReads"], 2);
    assert_eq!(stats["remoteBytes"], 131_072);
    assert!(stats["hits"].as_u64().context("hits")? >= 8);
    Ok(())
}

#[test]
#[ignore = "requires rclone with a local alias"]
fn prefetch_never_evicts_or_bypasses_reservations() -> Result<()> {
    let f = Fixture::new()?;
    let card = f.job.join("rates.json");
    let configure = |limit: &str| -> Result<()> {
        fs::write(
            &card,
            json!({"storageUsdPerGBMonth":"0","egressUsdPerGB":"0",
            "readUsdPer1000":"1","monthlyPullLimitUsd":limit})
            .to_string(),
        )?;
        call(&f.vault, &["costs", "set", path(&card)], 0)?;
        Ok(())
    };
    configure("0.001")?;
    let server = f.server(&["--read-ahead"])?;
    server.get("0-7", 206)?;
    let stats = server.stop()?;
    assert_eq!(stats["remoteReads"], 1);
    assert_eq!(stats["prefetched"], 0);
    assert_eq!(
        call(&f.vault, &["costs", "status"], 0)?["usage"][0]["operations"],
        1
    );
    configure("1")?;
    let server = f.server(&["--read-ahead"])?;
    server.get("0-7", 206)?;
    for _ in 0..100 {
        if f.entry(1).exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(f.entry(1).exists());
    server.get("65536-65537", 206)?;
    let stats = server.stop()?;
    assert_eq!(stats["prefetched"], 1);
    assert_eq!(stats["evictions"], 0);
    assert_eq!(stats["remoteReads"], 1);
    assert_eq!(
        call(&f.vault, &["costs", "status"], 0)?["usage"][0]["operations"],
        2
    );
    Ok(())
}

#[test]
fn cache_identity_and_crash_cleanup() -> Result<()> {
    let mut f = Fixture::new()?;
    let cache = f.cache();
    fs::create_dir(&cache)?;
    let data = fs::read(f.job.join(VIDEO))?;
    let part = ["--offset", "1", "--length", "8"];
    fs::write(f.entry(0), &data[..BLOCK])?;
    fs::write(cache.join(".incoming-incomplete"), b"discard")?;
    assert_eq!(f.warm(&part, 0)?["hits"], 1);
    assert!(!cache.join(".incoming-incomplete").exists());
    let mut changed = fs::read(&f.map)?;
    changed.push(b'\n');
    fs::write(&f.map, &changed)?;
    f.seal = sha(&changed);
    f.warm(&part, 1)?;
    let target = f.job.join("outside");
    fs::write(&target, b"untouched")?;
    std::os::unix::fs::symlink(&target, f.entry(0))?;
    let err = f.warm(&part, 1)?;
    assert!(
        err.as_str()
            .context("error message")?
            .contains("Unsafe cache entry")
    );
    assert_eq!(fs::read(target)?, b"untouched");
    Ok(())
}

// Match the reference playback experiment without calling its Python driver.
// Compare decoded streams because container timestamps and identifiers can vary.
fn render(source: &str, output: &Path) -> Result<(String, String)> {
    let mut edit = Command::new("melt");
    edit.args(["-profile", "atsc_720p_24"]);
    for first in [72, 12, 100] {
        edit.args([
            source,
            &format!("in={first}"),
            &format!("out={}", first + 23),
        ]);
    }
    let render = edit
        .args([
            "-consumer",
            &format!("avformat:{}", output.display()),
            "vcodec=ffv1",
            "acodec=pcm_s16le",
            "ar=48000",
            "real_time=-1",
        ])
        .env("NO_PROXY", "127.0.0.1")
        .output()?;
    ensure!(render.status.success(), "MLT render failed");
    let decode = |args: &[&str]| -> Result<Vec<u8>> {
        let run = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(output)
            .args(args)
            .arg("-")
            .output()?;
        ensure!(run.status.success(), "Cannot decode timeline");
        Ok(run.stdout)
    };
    let video = String::from_utf8(decode(&["-map", "0:v:0", "-f", "framehash"])?)?;
    let frames = video
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect::<Vec<_>>();
    assert_eq!(frames.len(), 72);
    let audio = decode(&["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "s16le"])?;
    assert_eq!(audio.len(), 144_000 * 4);
    Ok((sha(frames.join("\n").as_bytes()), sha(&audio)))
}

#[test]
#[ignore = "requires MLT (melt), FFmpeg and rclone"]
fn edit_timeline_matches_after_disconnect() -> Result<()> {
    let mut f = Fixture::new()?;
    f.quota = "262144";
    let root = f.job.parent().context("Missing fixture root")?;
    let local = render(path(&f.job.join(VIDEO)), &root.join("local.mkv"))?;
    let cold = f.server(&[])?;
    assert_eq!(
        render(&(cold.url.clone() + VIDEO), &root.join("cold.mkv"))?,
        local
    );
    assert_eq!(
        cold.stop()?["remoteBytes"],
        fs::metadata(f.job.join(VIDEO))?.len()
    );
    fs::rename(&f.job, root.join("disconnected"))?;
    let warm = f.server(&["--offline"])?;
    assert_eq!(
        render(&(warm.url.clone() + VIDEO), &root.join("offline.mkv"))?,
        local
    );
    assert_eq!(warm.stop()?["remoteReads"], 0);
    Ok(())
}
