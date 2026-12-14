"""Stage the tested native helper and its notices for a GitHub Actions artifact."""

import hashlib
import shutil
import subprocess
from pathlib import Path

from kehpt.native import executable


def main():
    binary = executable()
    if binary is None:
        raise SystemExit("Install the Rust helper before packaging")
    version = subprocess.check_output([binary, "--version"], text=True).strip()
    if not version.endswith(" rgb8-v1"):
        raise SystemExit("Unsupported renderer protocol")
    dest = Path("build/renderer")
    dest.mkdir(parents=True, exist_ok=False)
    for src in [binary, Path("LICENSE"), Path("LICENSES-THIRD-PARTY.md")]:
        shutil.copy2(src, dest / src.name)
    checksum = hashlib.sha256((dest / binary.name).read_bytes()).hexdigest()
    digest = f"{checksum}  {binary.name}\n"
    (dest / "SHA256SUMS").write_text(digest, encoding="utf-8")
    (dest / "INSTALL.txt").write_text(
        f"{version}\n\n"
        "This unsigned test build is the optional local renderer for Kehpt.\n"
        "Use the same revision of the Kehpt application as this build.\n"
        "Check the binary's SHA-256 against the build log before use.\n"
        "Keep the executable and notices in a trusted local directory.\n"
        "Set KEHPT_RENDERER to the absolute path of the executable, then\n"
        "restart Kehpt from that environment. On macOS and Linux, restore\n"
        f"the executable permission after extraction with chmod +x {binary.name}.\n"
        "See README.md in the repository for build and usage instructions.\n",
        encoding="utf-8",
    )
    print(version)
    print(digest)


if __name__ == "__main__":
    main()
