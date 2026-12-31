//! Run an installed engine in an isolated user workspace.
use crate::common;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

pub struct Installation {
    root: PathBuf,
    app: PathBuf,
}
impl Installation {
    pub fn new(t: &Path) -> Self {
        let app = common::package().unwrap_or_else(|| {
            let result = common::engine()
                .current_dir(t)
                .args(["install", "bin"])
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let app: Value = serde_json::from_slice(&result.stdout).unwrap();
            PathBuf::from(app["path"].as_str().unwrap())
        });
        Self {
            root: t.to_path_buf(),
            app,
        }
    }
    pub fn path(&self) -> &Path {
        &self.root
    }
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(&self.app);
        let t = self.path();
        if let Some(engine) = common::package() {
            let dir = engine.parent().unwrap();
            let raw = dir.join(if cfg!(windows) {
                "libraw.dll"
            } else if cfg!(target_os = "macos") {
                "../Frameworks/libraw_r.dylib"
            } else {
                "libraw_r.so"
            });
            assert!(
                raw.is_file(),
                "Missing packaged LibRaw at {}",
                raw.display()
            );
            // Only RC 1 needed its GUI to pass the decoder location. Exercise
            // the candidate directly, with no override from the build host.
            if matches!(
                std::env::var("KEHPT_UPGRADE_PHASE").as_deref(),
                Ok("initial" | "rollback")
            ) && std::env::var("KEHPT_UPGRADE_BASELINE")
                .as_deref()
                .unwrap_or("rc1")
                == "rc1"
            {
                cmd.env("KEHPT_LIBRAW", raw);
            } else {
                cmd.env_remove("KEHPT_LIBRAW");
            }
        }
        cmd.current_dir(t)
            .env("HOME", t)
            .env("USERPROFILE", t)
            .env("PATH", "")
            .env("KEHPT_FACE_BACKEND", "haar")
            .env("KEHPT_CATALOG", t.join("library"))
            .env("KEHPT_CONFIG", t.join("config.json"));
        cmd
    }
    pub fn run(&self, args: &[&str]) -> Value {
        let o = self.command().args(args).output().unwrap();
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        serde_json::from_slice(&o.stdout).unwrap()
    }
    pub fn start(&self, args: &[&str]) -> Server {
        let mut child = self
            .command()
            .args(args)
            .args(["--no-browser", "--port", "0"])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let mut server = Server {
            child,
            host: String::new(),
        };
        let url = line.split_whitespace().nth(1).unwrap();
        server.host = url
            .strip_prefix("http://")
            .unwrap_or_else(|| panic!("{line}"))
            .trim_end_matches('/')
            .into();
        server
    }
}
pub struct Server {
    pub child: Child,
    pub host: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    pub fn request(&self, path: &str, data: Option<&Value>, extra: &str, expected: u16) -> Vec<u8> {
        let mut stream = TcpStream::connect(&self.host).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let method = if data.is_some() { "POST" } else { "GET" };
        let body = data.map(Value::to_string).unwrap_or_default();
        write!(stream,"{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",self.host,body.len()).unwrap();
        let mut response = vec![];
        stream.read_to_end(&mut response).unwrap();
        let idx = response.windows(4).position(|v| v == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&response[..idx]);
        assert!(
            head.starts_with(&format!("HTTP/1.1 {expected} ")),
            "{path} {head}"
        );
        assert!(head.to_lowercase().contains("x-frame-options: deny"));
        response[idx + 4..].to_vec()
    }
    pub fn get(&self, path: &str) -> Vec<u8> {
        self.request(path, None, "", 200)
    }
    pub fn post(&self, path: &str, v: &Value) -> Vec<u8> {
        self.request(path, Some(v), "", 200)
    }
    pub fn state(&self) -> Value {
        self.frame_state(1)
    }
    pub fn frame_state(&self, id: u64) -> Value {
        let html = String::from_utf8(self.get(&format!("/edit/{id}"))).unwrap();
        let data = html
            .split_once("const state=")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        serde_json::from_str(data).unwrap()
    }
}
