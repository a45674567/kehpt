<p align="center">
  <img src="kehpt-native/assets/app-icon/kehpt-256.png" width="120" height="120" alt="Kehpt’s peregrine falcon">
</p>

<h1 align="center">Kehpt</h1>

<p align="center"><strong>From a full memory card to a finished gallery.</strong><br>
A local photo workspace for macOS, Windows and Linux, built in Rust.</p>

<p align="center">
  <a href="#downloads">Download RC 12</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="docs/README.md">Guides</a> ·
  <a href="#project-status">Project status</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

[![Kehpt Develop showing an Apollo 11 photograph, filmstrip, histogram and light controls](docs/native-develop.jpg)](docs/LIGHTROOM.md)

> **New in RC 12** · [Bring manual lens corrections over from Lightroom](docs/LIGHTROOM.md#correct-lens-distortion). Develop shows when a preset changes or resets distortion. Check the edges against a Lightroom export before syncing a shoot.

## One folder for the whole shoot

Open a folder, compare frames, pick the keepers and develop them in one window. Kehpt saves your ratings and edits beside each photo. You can take the project to another computer by copying the whole folder, including the hidden `.kehpt` directory. No account or subscription is required.

<table>
  <tr>
    <td width="50%"><a href="docs/LIGHTROOM.md#work-through-a-shoot"><img src="docs/native-library.jpg" alt="Library contact sheet"></a></td>
    <td width="50%"><a href="docs/LIGHTROOM.md#review-suggested-picks"><img src="docs/native-cull.jpg" alt="Cull view with suggested picks"></a></td>
  </tr>
  <tr>
    <td><strong>Library</strong> · Drop a folder onto Kehpt and browse the contact sheet.</td>
    <td><strong>Cull</strong> · Review suggestions, press <kbd>P</kbd> to pick and <kbd>1</kbd>–<kbd>5</kbd> to rate.</td>
  </tr>
  <tr>
    <td><a href="docs/LIGHTROOM.md#inspect-focus-at-11"><img src="docs/native-detail.jpg" alt="Original pixels at 1:1 in Develop"></a></td>
    <td><a href="docs/LIGHTROOM.md#refine-a-preset-in-develop"><img src="docs/native-curves.jpg" alt="Colour and tone curve controls"></a></td>
  </tr>
  <tr>
    <td><strong>Inspect</strong> · Zoom to 1:1 to check focus and detail before committing to a frame.</td>
    <td><strong>Develop</strong> · Press <kbd>D</kbd> to edit and <kbd>R</kbd> to <a href="docs/LIGHTROOM.md#crop-a-photo">crop, flip, rotate and straighten</a>. Apply presets and refine masks.</td>
  </tr>
</table>

*Photographs from [NASA’s Apollo 11 archive](https://images.nasa.gov/search?q=Apollo%2011) in a synthetic test catalog.*

For external retouching, [send a copy to your editor](docs/LIGHTROOM.md#edit-a-copy-in-another-application) as a finished JPEG or a [high-precision TIFF](docs/LIGHTROOM.md#save-a-working-tiff). Bring it back to compare with the source in Kehpt.

[Deliver a set](docs/LIGHTROOM.md#deliver-a-set-and-collect-favourites) as JPEGs or an offline proof gallery. Clients can mark favourites and send you a list. Keep the private project folder and send only the exported files.

Already culled a shoot in an earlier Kehpt build? [Review your classic picks](docs/LIGHTROOM.md#bring-over-classic-kehpt-picks) to save selected decisions beside the originals and keep conflicting ratings as separate versions.

### Moving from Lightroom Classic

Close Lightroom, choose **From Lightroom** and select a trusted `.lrcat` file. Before copying, [review your presets](docs/LIGHTROOM.md#review-preset-compatibility) to see which settings will carry over. Kehpt verifies the available originals in a new folder and brings along supported edits, versions, ratings and presets. Your Lightroom library stays intact.

**On main after RC 12**, you can also [keep originals on their current drives](docs/LIGHTROOM.md#keep-originals-on-existing-drives) and save edits in a separate project. Back up the originals separately.

A manual refresh keeps conflicting edits as separate versions. Rendering is approximate, and offline originals are skipped. Test a backed-up shoot and [check what carries over](docs/LIGHTROOM.md#what-carries-over) before switching.

## Downloads

Check [GitHub Releases](https://github.com/a45674567/kehpt/releases) for the latest published installers. If a candidate is still being packaged, [build from source](#build-from-source) to try the changes on `main`.

[Desktop RC 12](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.12) includes the Rust engine and LibRaw. The desktop installers run without Python. Start with [your first folder](docs/LIGHTROOM.md#choose-how-to-start) or [back up before upgrading](NATIVE.md#upgrade-or-restore-the-desktop-app).

| System | Desktop RC 12 | Installation |
| --- | --- | --- |
| macOS · Apple silicon | [Download DMG](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-macOS-arm64.dmg) | Open the disk image and drag Kehpt to Applications. |
| Windows · x64 | [Download EXE](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Windows-x64.exe) | Run the installer, then open Kehpt from Start. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Fedora and compatible Linux · x86-64 | [Download AppImage](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Linux-x86_64.AppImage) | Make the file executable and open it. Requires glibc 2.39+ and X11 or XWayland. [Fedora instructions](NATIVE.md#run-the-linux-appimage) |
| Ubuntu 24.04 · amd64 | [Download DEB](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Linux-amd64.deb) | In Downloads, run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |
| Docker Engine · Linux amd64 | [Download Docker archive](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Docker-amd64.tar.gz) | Run `docker load -i Kehpt-Docker-amd64.tar.gz`. [Import and review in Docker](docs/docker.md) |

**Before installing**, [verify your download](NATIVE.md#desktop-preview) against [SHA256SUMS](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/SHA256SUMS). The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block these previews.

## Project status

**All seven photography phases have working tools.** Of the [46 capabilities tracked against Aftershoot and Diem](ROADMAP.md#feature-coverage), 9 have shipped and 26 are in release candidates. [RC 13](ROADMAP.md#rc-13-task-queue) focuses on preview response, Lightroom storage choices and the desktop workspace. Field tests continue across cameras and drives.

| Workflow | Try it | What we’re checking next |
| --- | --- | --- |
| Import → Library | [Resume a card import](docs/studio.md#desktop-selection-in-rc-10) or [search by photo and text](docs/studio.md#search-by-example-and-description) | Interrupt a transfer and reconnect a large catalogue offline. |
| Cull → Develop | [Compare keep rates](docs/LIGHTROOM.md#compare-keep-rates) and [inspect mask edges at 1:1](docs/LIGHTROOM.md#inspect-mask-edges) | Measure missed keepers, RAW colour accuracy and fine hair detail. |
| Denoise and enlarge | [Compare Studio’s RGB models](docs/studio.md#colour-and-detail) at 1:1 | [Develop Enhance roadmap](ROADMAP.md#denoise-raw-details-and-super-resolution) from RC 14 onward. Test photographic 2× output, sensor-level denoising, Raw Details and large batches. |
| Develop → Deliver | [Resume an export](docs/LIGHTROOM.md#resume-a-jpeg-batch) and [collect favourites](docs/LIGHTROOM.md#deliver-a-set-and-collect-favourites) | Reopen a moved shoot and match each returned favourite to the correct edit. |

[Seven-phase roadmap](ROADMAP.md#seven-phase-photography-roadmap) · [Stable release checklist](ROADMAP.md#before-a-stable-release) · [Release history](CHANGELOG.md)

## Build from source

Install stable Rust. On Windows use MSVC and the Windows SDK. Build both binaries together so the app can find the engine beside it.

```sh
git clone https://github.com/a45674567/kehpt.git
cd kehpt
cargo build --locked --release -p kehpt -p kehpt-desktop
./target/release/kehpt-desktop
```

On Windows, launch `target\release\kehpt-desktop.exe`. For the CLI, run `target/release/kehpt --help`. See [LibRaw and optional models](NATIVE.md#format-and-model-dependencies) for camera support and local inference.

## Inside the repository

| Start here | What lives there |
| --- | --- |
| [kehpt-native](kehpt-native) | Native Rust window, workflow panels, fonts and app icons |
| [crates/desktop](crates/desktop) | Photo engine, command line, catalog and local review server |
| [crates/lib](crates/lib) | Image renderer and media interchange libraries |
| [frontend](frontend) | Browser workflow tests for the [shared pages](kehpt/ui/templates) |
| [packaging](packaging) | macOS, Windows, Linux and Docker builds |
| [script](script) | Development tools and Rust distribution scripts |

[Contributor guide](CONTRIBUTING.md) · [Feature coverage](docs/feature-coverage.md) · [Release checks](docs/release-checklist.md) · [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE) © 2026 Andre De Jager. Keep the copyright and permission notice with copies of the software. See [third-party notices](LICENSES-THIRD-PARTY.md) for LightCraft, Inter, egui, LibRaw and other dependencies.
