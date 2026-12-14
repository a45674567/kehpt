Kehpt Desktop is a local photography workspace built in Rust. The installer includes the desktop window, the Kehpt engine and LibRaw. No Python installation is required.

### Choose your download

| System | Install |
| --- | --- |
| Apple silicon Mac | Open **Kehpt-macOS-arm64.dmg**, drag Kehpt into Applications and eject the disk image. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** and open Kehpt from Start. The Microsoft Visual C++ x64 runtime and OpenGL graphics drivers are required. |
| Ubuntu 24.04 amd64 | From Downloads run `sudo apt install ./Kehpt-Linux-amd64.deb`. Start Kehpt from the app launcher. Use X11 or XWayland. |

Check the installer against **SHA256SUMS**. This is a preview. The macOS app is ad hoc signed and has no Apple notarization. The Windows installer has no publisher signature. Your operating system may block these builds.

### Try a shoot

1. Select a backed-up shoot in **Cull**, choose a genre and set the target percentage.
2. Choose **Review** to rate frames and edit individual photos. Keep Kehpt open while the local browser session is active. Save your changes before ending the session.
3. Use **Deliver** for JPEGs, a proof gallery or verified originals. Use **Import** for a card and a separate backup, or **Library** to index drives for offline browsing.

Camera support varies. Optional search, speech and landmark models need separate setup. Clean-machine upgrades, real-shoot accuracy and Lightroom Classic and Capture One compatibility still need field validation. Keep the original shoot and database backups.

[Setup, checksums and recovery](https://github.com/a45674567/kehpt/blob/cfb3fcfa759f83c6139fa0936c09acefacf9e339/NATIVE.md) · [Feature coverage](https://github.com/a45674567/kehpt/blob/cfb3fcfa759f83c6139fa0936c09acefacf9e339/GOALS.md)
