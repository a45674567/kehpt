**Kehpt Desktop 0.5.0 RC 6** adds Studio, a redesigned workspace and new ways to search your photo library. Open a shoot once and switch between Cull, Review and Deliver in the sidebar. Choose **Views** in a narrow window.

![The RC 6 workspace with a contact sheet and shortlist settings](https://raw.githubusercontent.com/a45674567/kehpt/f996de6ea5bab3513b33fbbbdab8bd08b599e87c/docs/workspace.png)

*Apollo 11 photographs courtesy of NASA.*

### What changed since RC 5

- **Import** shows photos as it finds them. Browse the contact sheet while copying and follow the file counts and verification progress.
- **Review → Studio** develops RAW files, previews fine detail and exports 16-bit or floating-point TIFFs. Combine bracketed exposures, merge HDR, stack focus or stitch a horizontal panorama. Reopening a linear Studio TIFF preserves highlights above white.
- **Develop** supports automatic subject selection and edge refinement with optional BiRefNet Lite and ViTMatte models. Studio can denoise, enhance or enlarge a photo 2× with separate model downloads.
- **Library** combines an example photo with text. Review possible duplicates, confirm faces and approve suggested keywords. Compact an existing search index to reduce storage.
- **Deliver → Video** previews short SDR clips and can correct roll using a synchronised Gyroflow log.
- **Appearance** follows your system light or dark preference. The desktop menu adds high contrast. A new camera icon appears across platforms.

### Install or upgrade

Back up the complete shoot and catalogue before upgrading. Quit Kehpt and verify your download against **SHA256SUMS**.

| Platform | Download and install |
| --- | --- |
| macOS on Apple silicon | Open **Kehpt-macOS-arm64.dmg** and drag Kehpt to Applications. |
| Windows x64 | Run **Kehpt-Windows-x64.exe** under your usual account. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Ubuntu 24.04 amd64 | In the download folder, run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |

**This is a prerelease.** The Mac app is ad hoc signed and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block installation.

The core workflow runs locally without Python. AI tools require compatible models and ONNX Runtime. Test them on copies before using them for client work. Frame alignment handles translation only. Panoramas require overlapping horizontal frames. GPU finishing is optional.

[Studio and Library](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.6/docs/studio.md) · [Installation and rollback](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.6/NATIVE.md#upgrade-or-restore-the-desktop-app) · [Installer checks](https://github.com/a45674567/kehpt/actions/runs/49534844234) · [Compare with RC 5](https://github.com/a45674567/kehpt/compare/desktop-v0.5.0-rc.5...desktop-v0.5.0-rc.6)
