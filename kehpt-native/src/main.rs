//! Native workspace. All photo and database operations use the bundled Rust engine.
#![cfg_attr(windows, windows_subsystem = "windows")]
use eframe::egui::{self, RichText, Ui};
use std::process::{Command, Stdio};
use workspace::Workspace;
mod assistant;
mod canvas;
mod film;
mod theme;
mod workspace;
use theme::{action, choice, label, note};
mod darkroom;
mod progress;
mod search;
mod selection;
mod strip;
mod studio;
const PAGES: [&str; 6] = [
    "Cull",
    "Review",
    "Deliver",
    "Import",
    "Library",
    "Reconnect",
];

fn engine() -> std::io::Result<Command> {
    let binary =
        std::env::current_exe()?.with_file_name(if cfg!(windows) { "kehpt.exe" } else { "kehpt" });
    let mut command = Command::new(&binary);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    Ok(command)
}

fn main() -> eframe::Result {
    let smoke = std::env::args().any(|a| a == "--test-window");
    if smoke || std::env::args().any(|a| a == "--check-install") {
        let out = engine()
            .and_then(|mut c| c.arg("--version").output())
            .expect("Missing Kehpt engine");
        assert!(
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).trim()
                    == concat!("kehpt ", env!("CARGO_PKG_VERSION"))
        );
        if !smoke {
            return Ok(());
        }
    }
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("kehpt")
        .with_inner_size([1220., 800.])
        .with_min_inner_size([640., 480.]);
    // AppKit reads the padded ICNS from the app bundle.
    #[cfg(not(target_os = "macos"))]
    let viewport = viewport.with_icon(theme::icon());
    eframe::run_native(
        "Kehpt",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Workspace::new(&cc.egui_ctx, smoke)))),
    )
}
