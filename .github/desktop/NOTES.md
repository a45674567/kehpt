**Kehpt Desktop 0.5.0 RC 9** adds Open Media List handovers, named edit snapshots and tools for measuring colour inside a mask.

### Try this build

- **Library → Open Media List** exports a pinned album. Review the file list, verify the media and resume an interrupted restore. The draft 0.5 format works offline without Git.
- **Develop → Snapshots** keeps up to 12 named variations per original in the project database. Preview one and choose Save Edits to make it current.
- **Develop → Local masks** adds names, opacity, warmth and tint. Inspect part of the frame with RGB parade or vectorscope and use clipping and focus overlays on the rendered preview.
- **Import** can use a specific list of photos and resume from its saved plan. Proof returns flag changes to saved edits before delivery.
- **Linux and macOS CLI** can package matching XMP and Greycard edits. Try `kehpt oml convert pack inventory SHOOT NEW --photo-sidecars --dry-run`. Packaging includes hidden and private files. Greycard edits are preserved as bytes and require a compatible editor.

### Before upgrading

Keep a separate copy of your project database, catalogue and photos. Older engines may reject edits with new mask fields. Scopes measure display previews. Check full-size results before final delivery. The standalone Linux Studio service is a separate source build.

### Choose a download

Back up your shoots and catalogue before upgrading. Verify the download against **SHA256SUMS**.

| System | Package | Start |
| --- | --- | --- |
| Fedora and compatible Linux x86-64 | Kehpt-Linux-x86_64.AppImage | Run `chmod +x Kehpt-Linux-x86_64.AppImage`, then `./Kehpt-Linux-x86_64.AppImage`. [Running without FUSE](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.9/NATIVE.md#run-the-linux-appimage) |
| Linux Docker Engine amd64 | Kehpt-Docker-amd64.tar.gz | Run `docker load -i Kehpt-Docker-amd64.tar.gz`, then `docker run --rm --network none kehpt:0.5.0-rc.9 --help`. [Mount a card and open Review](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.9/docs/docker.md) |
| Ubuntu 24.04 amd64 | Kehpt-Linux-amd64.deb | Run `sudo apt install ./Kehpt-Linux-amd64.deb`. |
| macOS on Apple silicon | Kehpt-macOS-arm64.dmg | Drag Kehpt into Applications. |
| Windows x64 | Kehpt-Windows-x64.exe | Run as your usual user. Requires the Visual C++ x64 runtime and OpenGL drivers. |

The AppImage requires glibc 2.39 or later and X11 or XWayland. Docker includes the Rust CLI, RAW decoder and browser-based review and editing. For desktop controls and card detection, choose the native app. The container omits FFmpeg, AI models and GPU drivers.

**This is a prerelease.** The Mac app is ad hoc signed and lacks Apple notarization. The Windows installer lacks a publisher signature. Use copies of your photos for testing.

[Photo workflow and limits](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.9/docs/GREYCARD.md) · [Open Media List](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.9/docs/OML-HANDOVER.md) · [Installation and rollback](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Build and test results](https://github.com/a45674567/kehpt/actions/runs/51025224197) · [Compare with RC 8](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.8...desktop-v0.5.0-rc.9)
