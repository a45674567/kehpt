Kehpt Desktop RC 2 is a local photography workspace for Apple silicon Macs, Windows x64 and Ubuntu 24.04 amd64. Each installer includes the Rust desktop app, the command-line engine and LibRaw. No Python installation is required.

**This is a preview.** The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your operating system may block these builds. Check the installer against **SHA256SUMS** before installing. Back up the full project, including hidden files, and the catalogue before upgrading.

### Choose your download

| System | Install |
| --- | --- |
| Apple silicon Mac | Open **Kehpt-macOS-arm64.dmg**, drag Kehpt to Applications, eject the disk image and open the app. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** as your user and open Kehpt from Start. The Microsoft Visual C++ x64 runtime and OpenGL graphics drivers are required. |
| Ubuntu 24.04 amd64 | From Downloads run `sudo apt install ./Kehpt-Linux-amd64.deb`. Open Kehpt from the desktop launcher or run `kehpt` in a terminal. Use X11 or XWayland. |

### Changes since RC 1

- **Import** checks planned filenames, repeat photos and library duplicates before copying. A scan plan, running copy log and summary help you recover from interrupted imports.
- **Recovery** verifies original files and reconnects moved shoots or deep-scanned drives. Verify older projects before moving them. Keep their folder structure intact.
- **Deliver** lets you title and preview proof galleries locally. Choose **Save list** before closing the browser session. Use the downloaded favourites file to export the selected images.
- **RAW development** uses the bundled decoder from the desktop and command line. Camera white balance now handles files with missing multipliers. Recheck prior RAW edits before delivery because colour can change.

### Start with a copy of a shoot

In **Cull**, choose the folder, genre and target percentage. Open **Review** to rate and develop frames in the local browser. Keep Kehpt open until you save your edits. Choose **Deliver** for JPEGs, proofs or verified originals.

Installer checks cover upgrading from RC 1, rolling back and reinstalling. Camera coverage varies. Optional local search, speech and landmark models require separate setup. Real-shoot accuracy, Lightroom Classic and Capture One interoperability, and interactive Mac and Windows workstation checks remain open.

[Setup and rollback](https://github.com/a45674567/kehpt/blob/a6bfa44d69b0163ef6b06eaac679e00139c57aed/NATIVE.md) · [Feature coverage](https://github.com/a45674567/kehpt/blob/a6bfa44d69b0163ef6b06eaac679e00139c57aed/GOALS.md) · [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49428364285)
