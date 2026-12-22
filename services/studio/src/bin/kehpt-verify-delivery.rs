#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use clap::Parser;
    #[derive(Parser)]
    #[command(about = "Verify a Studio handover offline without opening a vault")]
    struct Args {
        directory: std::path::PathBuf,
        /// Digest obtained independently from a trusted sender.
        #[arg(long)]
        receipt_sha256: Option<String>,
    }
    let args = Args::parse();
    match kehpt_studio::verify_delivery(&args.directory, args.receipt_sha256.as_deref()) {
        Ok(result) => {
            println!("{result:#}");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Delivery check failed: {error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Studio delivery verification currently requires Linux.");
    std::process::exit(1);
}
