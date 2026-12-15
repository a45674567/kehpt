// Embed the multi-resolution Start menu icon in the Windows executable too.
fn main() {
    if !std::env::var("TARGET").unwrap().ends_with("windows-msvc") {
        return;
    }
    let icon = std::path::Path::new("../../tools/desktop/icons/kehpt.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let script = out.join("kehpt.rc");
    let res = out.join("kehpt.res");
    std::fs::write(&script, format!("1 ICON \"{}\"\n", icon.display())).unwrap();
    let sdk = std::env::var_os("ProgramFiles(x86)")
        .map(std::path::PathBuf::from)
        .and_then(|root| std::fs::read_dir(root.join("Windows Kits/10/bin")).ok())
        .and_then(|dirs| {
            dirs.flatten()
                .map(|dir| dir.path().join("x64/rc.exe"))
                .filter(|p| p.exists())
                .max()
        });
    let result = std::process::Command::new(sdk.unwrap_or_else(|| "rc.exe".into()))
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg(&script)
        .status()
        .expect("Windows SDK resource compiler");
    assert!(result.success(), "Failed to embed Kehpt icon");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
