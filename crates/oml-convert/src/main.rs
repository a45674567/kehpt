#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    use clap::Parser;
    use std::{
        io::{self, Write},
        process::ExitCode,
    };
    #[derive(Parser)]
    #[command(about = "Convert Open Media List versions and exchange local archives")]
    struct Cli {
        #[command(flatten)]
        options: oml_convert::Options,
    }
    match Cli::parse().options.run() {
        Ok(report) => {
            if let Err(e) = writeln!(io::stdout().lock(), "{report:#}")
                && e.kind() != io::ErrorKind::BrokenPipe
            {
                return ExitCode::FAILURE;
            }
            ExitCode::from(oml_convert::status(&report))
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
