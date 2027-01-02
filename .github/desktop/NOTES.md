## Bring manual lens corrections over from Lightroom

RC 12 reads the manual distortion slider from Lightroom Classic catalogs, Camera Raw XMP and legacy `.lrtemplate` presets. The original and a virtual copy can keep different corrections. Develop shows the amount or **Reset lens distortion** under a preset name before you apply it.

### Check your first photo

1. Open a backed-up folder or [copy a Lightroom catalog](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md#choose-how-to-start). For an existing migration, [review a refresh](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md#changes-after-the-move) or reapply the preset. Existing saved Kehpt edits take priority.
2. In Develop, press **R** and turn on **Fine grid**. Check straight lines near the frame edges. Adjust **Lens distortion** if needed, then choose **Apply crop**.
3. Compare the corners with a Lightroom export before syncing a shoot. Kehpt [approximates the manual adjustment](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md#correct-lens-distortion). Automatic Adobe lens profiles and perspective transforms remain unsupported.

### Before upgrading

Keep a copy of the entire shoot, including hidden folders and `*.kehpt.json` sidecars, and your previous installer. The installer tests now check RC 11 folder edits through upgrade, rollback and reinstall on macOS, Windows and Ubuntu. RC 10 and earlier cannot read these folder edits.

### Downloads

Verify the file against **SHA256SUMS** before installing.

| Platform | Package | Install |
| --- | --- | --- |
| macOS on Apple silicon | [DMG](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-macOS-arm64.dmg) | Drag Kehpt to Applications and eject the disk image. |
| Windows x64 | [EXE](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Windows-x64.exe) | Run as your usual user. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Fedora and compatible x86-64 Linux | [AppImage](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Linux-x86_64.AppImage) | Make executable with `chmod +x Kehpt-Linux-x86_64.AppImage`. Requires glibc 2.39+ and X11 or XWayland. [Run without FUSE](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#run-the-linux-appimage) |
| Ubuntu 24.04 amd64 | [DEB](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Linux-amd64.deb) | Run `sudo apt install ./Kehpt-Linux-amd64.deb`. |
| Docker Engine on Linux amd64 | [Docker archive](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Docker-amd64.tar.gz) | Run `docker load -i Kehpt-Docker-amd64.tar.gz`. The [container](https://github.com/a45674567/kehpt/blob/main/docs/docker.md) includes CLI and browser tools only. |

**Prerelease** · The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block installation. The desktop runs without Python. Video tools and optional AI models require separate setup.

[Verify installation and roll back](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Test results](https://github.com/a45674567/kehpt/actions/runs/53217561207) · [Changes since RC 11](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.11...desktop-v0.5.0-rc.12)
