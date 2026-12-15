**You decide what stays.**

Kehpt Desktop RC 3 is a local photography workspace for Apple silicon Macs, Windows x64 and Ubuntu 24.04 amd64. Each installer includes the Rust desktop app, the command-line engine and LibRaw. No Python installation is required.

**This is a preview.** The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your operating system may block these builds. Check the installer against **SHA256SUMS** before installing. Back up the full project, including hidden files, and the catalogue before upgrading.

### Choose your download

| System | Install |
| --- | --- |
| Apple silicon Mac | Open **Kehpt-macOS-arm64.dmg**, drag Kehpt to Applications, eject the disk image and open the app. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** as your user and open Kehpt from Start. The Microsoft Visual C++ x64 runtime and OpenGL graphics drivers are required. |
| Ubuntu 24.04 amd64 | From Downloads run `sudo apt install ./Kehpt-Linux-amd64.deb`. Open Kehpt from the desktop launcher or run `kehpt` in a terminal. Use X11 or XWayland. |

### What changed since RC 2

- **Horizon Wide** brings the new Kehpt signature, Butter highlights and matching app icons to all three desktop packages.
- **Cull** puts the shoot folder, genre and shortlist target together. Salt & Dust is generated sample artwork and disappears when you choose a folder.
- **Review and Develop** share the new interface with Library and transcripts. The app bundles Inter and Instrument Serif for offline use.
- **Proof galleries** use a light theme, a clear favourites indicator and embedded fonts. Share the HTML and proof JPEGs together. Your client sends back the saved favourites list.
- **Installation** checks the packaged icon files and retries a temporarily locked Mac disk image during build verification.

![Kehpt desktop with generated Salt & Dust sample artwork](https://raw.githubusercontent.com/a45674567/kehpt/e6b13468364779890a815c894f5a21c8df468b3a/docs/workspace.png)

### Start with a copy of a shoot

In **Cull**, choose the folder, genre and target percentage. Open **Review** to rate and develop frames in the local browser. Keep Kehpt open until you save your edits. Choose **Deliver** for JPEGs, proofs or verified originals.

Installer checks cover upgrading from RC 1, rolling back and reinstalling. Camera coverage varies. Optional local search, speech and landmark models require separate setup. Real-shoot accuracy, Lightroom Classic and Capture One interoperability, and interactive Mac and Windows workstation checks remain open.

[Setup and rollback](https://github.com/a45674567/kehpt/blob/e6b13468364779890a815c894f5a21c8df468b3a/NATIVE.md) · [Feature coverage](https://github.com/a45674567/kehpt/blob/e6b13468364779890a815c894f5a21c8df468b3a/GOALS.md) · [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49434563435)
