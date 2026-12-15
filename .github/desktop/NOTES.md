**Kehpt Desktop RC 5** keeps your shoot in view from the first card to the final delivery. The redesigned workspace uses photos from your folder. Review, Develop and the proof gallery have new layouts, too.

![Cull showing the active shoot, frame previews and estimated shortlist in RC 5](https://raw.githubusercontent.com/a45674567/kehpt/main/docs/workspace.png)

*Shown with a generated sample shoot. The desktop app opens with an empty drop target.*

### What changed since RC 4

- **Import** shows thumbnails before copying, checks for duplicates and reports each stage with file counts, elapsed time and verified data. Choose a date layout and an optional second destination.
- **On Mac**, a menu bar tool offers to import connected camera cards while Kehpt is running. It learns destinations and folder layouts from completed imports. You confirm every copy. Pause offers or forget history in **Import → Card assistant**. The Dock icon now uses standard macOS spacing.
- **Storage** handles unsupported exclusive file moves, including macOS error 45, by creating a new file and checking its contents. Existing files remain protected.
- **Cull and Review** share the active shoot. Estimate the number of keepers, pair RAW and JPEG files, compare a burst and adjust your ratings. Training project preferences now asks for confirmation.
- **Develop** puts the histogram above the adjustments and adds spot repairs, guided subject masks and colour styles learned from example edits. Review and Develop share one local browser tab.
- **Deliver** uses clickable stars and supports offline favourites lists and optional print requests. **Library** shows scanned sources and counts. **Reconnect** guides you through moving a folder or drive.

### Install

Each download includes the Rust desktop app, command-line engine and LibRaw. **Verify your download against SHA256SUMS.** Back up your catalogue and projects, including hidden files, before upgrading.

| System | Install |
| --- | --- |
| Apple silicon Mac | Open **Kehpt-macOS-arm64.dmg**, drag Kehpt to Applications, eject the disk image and open the app. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** as your user. The Microsoft Visual C++ x64 runtime and OpenGL graphics drivers are required. |
| Ubuntu 24.04 amd64 | From Downloads run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |

**This is a prerelease.** The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block these builds. Test on a backed-up copy of a shoot first. Physical card detection, external-drive compatibility and accuracy on representative client shoots still need field testing. Optional search, speech and landmark models require separate setup.

[Getting started](https://github.com/a45674567/kehpt#your-first-shoot) · [Upgrade and rollback](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Feature coverage](https://github.com/a45674567/kehpt/blob/main/GOALS.md) · [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49500349930)
