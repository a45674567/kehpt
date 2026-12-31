//! Use the executable in the installer when validating desktop packages.
//! Otherwise run against the build Cargo selected for these tests.
use std::{path::PathBuf, process::Command};

pub fn package() -> Option<PathBuf> {
    std::env::var_os("KEHPT_TEST_PACKAGE").map(|dir| {
        let bin = PathBuf::from(dir);
        assert!(
            bin.is_absolute(),
            "Pass an absolute packaged binary directory"
        );
        let file = bin.join(if cfg!(windows) { "kehpt.exe" } else { "kehpt" });
        assert!(
            file.is_file(),
            "Missing packaged engine at {}",
            file.display()
        );
        file
    })
}

pub fn engine() -> Command {
    let mut command = Command::new(package().unwrap_or_else(|| env!("CARGO_BIN_EXE_kehpt").into()));
    command.env("PATH", "").env("KEHPT_FACE_BACKEND", "haar");
    command
}
