**Kehpt 0.5.0 RC 8** gives you more control over which files come off a camera card. You can also run Kehpt on Linux from an AppImage or a Docker archive.

### Import

- **Skip JPEGs paired with RAW files** leaves a JPEG on the card when exactly one supported RAW shares its folder and filename stem. Kehpt keeps both by default. Standalone JPEGs and uncertain matches stay in the import.
- **Check Import** shows how many JPEGs would be skipped. Skipping applies to **both the library and the backup**. Check the skipped file list in the import report before clearing a card.
- **File Names** lets you keep the original name or add a date, time or sequence. The backup keeps the card layout. **Include XMP edits and ratings** keeps Lightroom and darktable sidecars with their renamed originals.
- From the CLI, try `kehpt import CARD LIBRARY --skip-paired-jpegs --dry-run`.

### Choose a download

Back up your shoots and catalogue before upgrading. Verify the download against **SHA256SUMS**.

| System | Package | Start |
| --- | --- | --- |
| Fedora and compatible Linux x86-64 | Kehpt-Linux-x86_64.AppImage | Run `chmod +x Kehpt-Linux-x86_64.AppImage`, then `./Kehpt-Linux-x86_64.AppImage`. [Running without FUSE](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.8/NATIVE.md#run-the-linux-appimage) |
| Linux Docker Engine amd64 | Kehpt-Docker-amd64.tar.gz | Run `docker load -i Kehpt-Docker-amd64.tar.gz`, then `docker run --rm --network none kehpt:0.5.0-rc.8 --help`. [Mount a card and open Review](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.8/docs/docker.md) |
| Ubuntu 24.04 amd64 | Kehpt-Linux-amd64.deb | Run `sudo apt install ./Kehpt-Linux-amd64.deb`. |
| macOS on Apple silicon | Kehpt-macOS-arm64.dmg | Drag Kehpt into Applications. |
| Windows x64 | Kehpt-Windows-x64.exe | Run as your usual user. Requires the Visual C++ x64 runtime and OpenGL drivers. |

The AppImage requires glibc 2.39 or later and X11 or XWayland. Docker includes the Rust CLI, RAW decoder and browser-based review and editing. For desktop controls and card detection, choose the native app. The container omits FFmpeg, AI models and GPU drivers.

**This is a prerelease.** The Mac app is ad hoc signed and lacks Apple notarization. The Windows installer lacks a publisher signature. Use copies of your photos for testing.

[Installation and rollback](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.8/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Build and test results](https://github.com/a45674567/kehpt/actions/runs/49700452805) · [Compare with RC 7](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.7...desktop-v0.5.0-rc.8)
