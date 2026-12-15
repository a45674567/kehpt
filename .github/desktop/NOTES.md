**You decide what stays.**

Kehpt Desktop RC 4 is a local photography workspace for Apple silicon Macs, Windows x64 and Ubuntu 24.04 amd64. Each installer includes the Rust desktop app, the command-line engine and LibRaw. No Python installation is required.

**This is a preview.** The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your operating system may block these builds. Check the installer against **SHA256SUMS** before installing. Back up the full project, including hidden files, and the catalogue before upgrading.

### Choose your download

| System | Install |
| --- | --- |
| Apple silicon Mac | Open **Kehpt-macOS-arm64.dmg**, drag Kehpt to Applications, eject the disk image and open the app. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** as your user and open Kehpt from Start. The Microsoft Visual C++ x64 runtime and OpenGL graphics drivers are required. |
| Ubuntu 24.04 amd64 | From Downloads run `sudo apt install ./Kehpt-Linux-amd64.deb`. Open Kehpt from the desktop launcher or run `kehpt` in a terminal. Use X11 or XWayland. |

### What changed since RC 3

- **Cull and Review** show cached project previews and an uncropped filmstrip. A thin Butter outline marks the current frame. Press **Esc** to return to its place in the grid.
- **Develop** adds side-by-side comparison (**B**), undo and redo, three workspace sizes and RGB, luma and waveform scopes. Press **P** for the inspector or **F** for the filmstrip. Save edits before switching photos.
- **Library and proofs** use the Native edition layout with locally bundled fonts. Clients can mark favourites with a heart and return their saved list for delivery.
- **XMP export** checks destinations before writing and checks for competing edits again before replacing a sidecar. Close other editors before exporting.

![Develop in Kehpt Desktop RC 4 with Salt & Dust sample artwork](https://raw.githubusercontent.com/a45674567/kehpt/0c7556b19a5e62108bb10f51aaebc3bcf2e21276/docs/develop.jpg)

### Start with a copy of a shoot

In **Cull**, choose the folder, genre and target percentage. Open **Review** to rate and develop frames in the local browser. Keep Kehpt open until you save your edits. Choose **Deliver** for JPEGs, proofs or verified originals.

Installer checks cover 48 MP landscape and portrait exports, upgrades from both RC 1 and RC 3, rollback and reinstallation. Camera coverage varies. Optional local search, speech and landmark models require separate setup. Real-shoot accuracy, Lightroom Classic and Capture One interoperability, and interactive Mac and Windows workstation checks remain open.

[Setup and rollback](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Feature coverage](https://github.com/a45674567/kehpt/blob/0c7556b19a5e62108bb10f51aaebc3bcf2e21276/GOALS.md) · [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49447512473)
