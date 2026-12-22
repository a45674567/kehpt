#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    use clap::Parser;
    use std::process::ExitCode;
    #[derive(Parser)]
    #[command(about = "Exchange a local Open Media List package with BagIt or RO-Crate")]
    struct Cli {
        #[command(flatten)]
        options: oml_convert::Options,
    }
    match Cli::parse().options.run() {
        Ok(report) => {
            println!("{report:#}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{}", serde_json::json!({"error":format!("{error:#}")}));
            ExitCode::FAILURE
        }
    }
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() -> std::process::ExitCode {
    eprintln!("This converter requires Linux or macOS.");
    std::process::ExitCode::FAILURE
}
