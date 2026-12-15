"""Install reviewed Markdown only, in this checkout. No account or CLI required."""

import hashlib
from pathlib import Path
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1] / ".agents" / "skills"
SOURCES = {
    "designing-gnome-ui": (
        "https://raw.githubusercontent.com/majiayu000/claude-skill-registry-data/"
        "a21980a5b576646393ed574f158d7dd92fae4c3f/data/designing-gnome-ui/SKILL.md",
        "05e088d7eaff1fe28c45c92e0175fe0e483c4a2b48d5c964142d66cff341a493",
    ),
    "gtk-ui-ux-engineer": (
        "https://raw.githubusercontent.com/gotar/opencode-config/"
        "aa541e7066fcea4d054540410ddbeb44e165556b/skills/gtk-ui-ux-engineer/SKILL.md",
        "9e30731ec810422383c96cd7178b4f29b85bae573274e2377e2cca4b7b1b9d55",
    ),
    "desktop-gtk": (
        "https://raw.githubusercontent.com/j4flmao/agent-skills/"
        "bee4cfce58544ee4cb602cd12a4be61ee8956886/skills/desktop/gtk/SKILL.md",
        "dfa79b6819b9f3cbadd40fcf6ca30461bf3c5303671bb1084e87b882c904e814",
    ),
    "gtk": (
        "https://lobehub.com/skills/iannelsondev-adc-gtk/skill.md",
        "56b8f809856001a7c51972b665828c100568ed36b0e10c0e3e292d45334e57f8",
    ),
}
GTK_HEADER = b"""---
name: gtk
description: GTK4, libadwaita, Blueprint UI, GTK-rs Rust bindings, and Flatpak packaging
author: iannelsondev
version: "1.0.1"
---

"""


def reviewed(name, url, digest):
    with urlopen(url, timeout=30) as response:
        data = response.read(256 * 1024)
    if name == "gtk":
        # Exclude marketplace setup and per-request statistics.
        data = GTK_HEADER + data.partition(b"## Skill Instructions")[2].strip() + b"\n"
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"{name} changed. Read {url} before accepting any new checksum.")
    return data


def main():
    pending = {}
    for name, (url, digest) in SOURCES.items():
        path = ROOT / name / "SKILL.md"
        data = reviewed(name, url, digest)
        if path.exists():
            if path.read_bytes() != data:
                raise FileExistsError(f"Preserving local changes in {path}")
        else:
            pending[path] = data
    for path, data in pending.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as handle:
            handle.write(data)
    print(f"Verified {len(SOURCES)} UI skills in {ROOT}")


if __name__ == "__main__":
    main()
