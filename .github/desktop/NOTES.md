## Your shoot in one window

RC 11 brings Library, Cull, Develop and Deliver into the desktop app. [Start with a backed-up photo folder](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md#choose-how-to-start), or close Lightroom Classic and choose **From Lightroom** to copy a catalog into a new project.

[![Kehpt Develop with filmstrip, histogram and edit controls](https://raw.githubusercontent.com/a45674567/kehpt/6ce6cda12b6bee068d04838adbe9144c6f1a0472/docs/native-develop.jpg)](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md)

### What to try

- **Library** · Review missing originals, browse stacks, align multiple camera clocks and sort a shoot by time, name or rating.
- **Cull** · Compare similar frames, check suggested picks against saved decisions and inspect focus at 1:1.
- **Develop** · Review compatible Lightroom presets, adjust colour and tone, refine masks and save alternative versions beside the original.
- **Deliver** · Resume a JPEG export, collect favourites in an offline gallery and compare a returned proof with the current edit.
- **Video** · With local FFmpeg, a matching Gyroflow log and a known field of view or lens profile, [correct pitch, yaw and roll](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#correct-pitch-and-yaw). OpenCV Standard and Fisheye profiles are supported. This workflow is experimental.

### Before upgrading

Keep the previous installer and a backup of the entire shoot and catalogue, including hidden files. **Open folder** saves edits beside existing photos. **From Lightroom** copies available originals and supported settings into a new folder. Offline originals can be reconnected later. [Check preset and edit compatibility](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md#what-carries-over) against Lightroom exports before switching. Rendering is approximate.

Coming from RC 10? Use **☰ → More tools** for the classic workflow or [review classic picks](https://github.com/a45674567/kehpt/blob/main/docs/LIGHTROOM.md#bring-over-classic-kehpt-picks) in the new workspace. RC 10 cannot read RC 11 folder edits. Share exported files with clients and keep the project folder private.

### Downloads

Verify the file against **SHA256SUMS** before installing.

| Platform | Package | Install |
| --- | --- | --- |
| macOS on Apple silicon | [DMG](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/Kehpt-macOS-arm64.dmg) | Drag Kehpt to Applications and eject the disk image. |
| Windows x64 | [EXE](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/Kehpt-Windows-x64.exe) | Run as your usual user. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Fedora and compatible x86-64 Linux | [AppImage](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/Kehpt-Linux-x86_64.AppImage) | Make executable with `chmod +x Kehpt-Linux-x86_64.AppImage`. Requires glibc 2.39+ and X11 or XWayland. [Run without FUSE](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#run-the-linux-appimage) |
| Ubuntu 24.04 amd64 | [DEB](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/Kehpt-Linux-amd64.deb) | Run `sudo apt install ./Kehpt-Linux-amd64.deb`. |
| Docker Engine on Linux amd64 | [Docker archive](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.11/Kehpt-Docker-amd64.tar.gz) | Run `docker load -i Kehpt-Docker-amd64.tar.gz`. The [container](https://github.com/a45674567/kehpt/blob/main/docs/docker.md) includes CLI and browser tools only. |

**Prerelease** · The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block installation. The desktop runs without Python. Video tools and optional AI models require separate setup.

[Verify installation and roll back](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Test results](https://github.com/a45674567/kehpt/actions/runs/53213361309) · [Changes since RC 10](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.10...desktop-v0.5.0-rc.11)
