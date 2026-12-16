**Kehpt Desktop 0.5.0 RC 7** adds safer import retries and finer control over RAW colour, AI processing and multi-frame work.

### What changed since RC 6

- **Import** lets you stop after the current photo, sidecars and backup are verified. Keep the drives attached until you see **Stopped**. Repeat the import with the same settings to continue. The new report includes matching XMP files. Check skipped sidecars before clearing your card.
- **Library** saves searches with a reference image, a description and a phrase to reduce the rank of unwanted results. You can reopen searches with the drive offline. If a reference changes, Kehpt prompts you to select it again.
- **Similar Copies** lets you dismiss a pair, undo the decision or restore it later. Whole-file checksum matches remain visible.
- **Review → Studio** adds **Pick grey** for white balance, a larger detail preview and adjustable AI strength. Set 2× size to 0% strength for a conventional enlargement without a model.
- **Focus stack** can correct small changes in magnification. **Panorama** detects horizontal and vertical sweeps in either direction. Keep frames in order and aim for at least 20% textured overlap.

### Install or upgrade

Back up the complete shoot and catalogue before upgrading. Quit Kehpt and verify the AppImage with its [separate checksum](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.7/Kehpt-Linux-x86_64.AppImage.sha256). For the other packages, use **SHA256SUMS**.

| Platform | Download and install |
| --- | --- |
| macOS on Apple silicon | Open **Kehpt-macOS-arm64.dmg** and drag Kehpt to Applications. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** under your usual account. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Fedora and compatible Linux x86-64 | Download the [AppImage](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.7/Kehpt-Linux-x86_64.AppImage). Run `chmod +x Kehpt-Linux-x86_64.AppImage` and then `./Kehpt-Linux-x86_64.AppImage`. Requires glibc 2.39+ and X11 or XWayland. [Running without FUSE](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#run-the-linux-appimage) |
| Ubuntu 24.04 amd64 | In the download folder, run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |

**This is a prerelease.** The Mac app is ad hoc signed and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block installation.

The core workflow runs locally without Python. AI processing requires separate model downloads and ONNX Runtime. Older builds cannot display saved searches that use a reference photo or a negative phrase. Use a backed-up shoot for testing.

[Studio and Library](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.7/docs/studio.md) · [Installation and rollback](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.7/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49545756398) · [Compare with RC 6](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.6...desktop-v0.5.0-rc.7)
