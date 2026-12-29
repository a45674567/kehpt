**Kehpt Desktop 0.5.0 RC 10** lets you choose individual pictures on a card and turn edited keepers into a short film.

### Try this build

- In **Import**, choose **Selected Photos**. Pick across pages, Shift-click a range on the current page and review the list before copying. Resume an interrupted selection from its saved plan. [Import guide](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.10/docs/studio.md#desktop-selection-in-rc-10)
- Kehpt checks the source, destination and backup folders during transfer. If a drive is replaced, reconnect the original drive and recheck the plan. Keep your card until both copies are verified.
- In **Deliver → Film**, choose a rating, canvas and timing. Preview frames or a contact sheet and save an editable timeline with numbered pictures. [Film guide](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.10/docs/FILM.md)
- For a movie with optional sound, install FFmpeg with the encoder you want. The optional Bloodshot CLI works with trusted linked media and advanced timelines. Neither tool is required for photo previews.

### Before upgrading

Keep the previous installer and a separate copy of the whole shoot, including hidden files and your catalogue. Unchanged RC 9 proof selections can be delivered directly. Earlier proofs without an edit record need review before delivery. Older installers cannot open the new Film workflow.

### Choose a download

Back up your shoots and catalogue before upgrading. Verify the download against **SHA256SUMS**.

| System | Package | Start |
| --- | --- | --- |
| Fedora and compatible Linux x86-64 | Kehpt-Linux-x86_64.AppImage | Run `chmod +x Kehpt-Linux-x86_64.AppImage`, then `./Kehpt-Linux-x86_64.AppImage`. [Running without FUSE](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.10/NATIVE.md#run-the-linux-appimage) |
| Linux Docker Engine amd64 | Kehpt-Docker-amd64.tar.gz | Run `docker load -i Kehpt-Docker-amd64.tar.gz`, then `docker run --rm --network none kehpt:0.5.0-rc.10 --help`. [Mount a card and open Review](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.10/docs/docker.md) |
| Ubuntu 24.04 amd64 | Kehpt-Linux-amd64.deb | Run `sudo apt install ./Kehpt-Linux-amd64.deb`. |
| macOS on Apple silicon | Kehpt-macOS-arm64.dmg | Drag Kehpt into Applications. |
| Windows x64 | Kehpt-Windows-x64.exe | Run as your usual user. Requires the Visual C++ x64 runtime and OpenGL drivers. |

The AppImage requires glibc 2.39 or later and X11 or XWayland. Docker includes the Rust CLI, RAW decoder and browser-based review and editing. For desktop controls and card detection, choose the native app. The container omits FFmpeg, AI models and GPU drivers.

**This is a prerelease.** The Mac app is ad hoc signed and lacks Apple notarization. The Windows installer lacks a publisher signature. Use copies of your photos for testing.

[Photo workflow and limits](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.10/docs/GREYCARD.md) · [Open Media List](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.10/docs/OML-HANDOVER.md) · [Installation and rollback](https://github.com/a45674567/kehpt/blob/main/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Build and test results](https://github.com/a45674567/kehpt/actions/runs/52493196917) · [Compare with RC 9](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.9...desktop-v0.5.0-rc.10)
