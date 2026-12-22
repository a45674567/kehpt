#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Studio vaults currently require Linux.");
    std::process::exit(1);
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    match kehpt_studio::run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
