<img src="tools/desktop/icons/kehpt.svg" width="80" height="80" align="right" alt="">

# Kehpt

Compare similar frames, make your edits and send your client a gallery, all from your computer. Kehpt keeps the originals in place and saves your choices alongside the shoot. No account or subscription is required.

[Download Desktop RC 10](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.10) · [First shoot](#your-first-shoot) · [User guide](NATIVE.md) · [Feature coverage](GOALS.md)

## Open Media List and photography tools

[Open Media List](standards/open-media-list/README.md) · [Native handover](docs/OML-HANDOVER.md) · [Find a frame and export metadata](docs/OML-MEDIA.md) · [Run the review demo](services/studio/README.md) · [Implementation status](docs/IMPLEMENTATION-STATUS.md) · [Combined roadmap](docs/KEHPT-OML-ROADMAP.md)

In **Develop**, compare named snapshots and check colour or clipping inside a mask. [Recover a photo with its Greycard and XMP edits](docs/GREYCARD.md) using the optional package tools.

You can export a pinned album directly from **Library → Open Media List**, review the files before copying and resume an interrupted restore. The recipient can [verify and recover the result offline](docs/OML-PACKAGES.md) with one Rust executable. The [Rust Studio CLI](docs/RUST-PORT.md) can pin, edit, index, search, stream and deliver packages on Linux. Editors can [queue changes offline and resume a transfer](docs/OML-SYNC.md) with the same Rust executable. It can also [host a local review](docs/RUST-PORT.md#review-a-clip-in-a-browser) with comments and approvals. Recipients can [verify a handover offline](docs/OML-FEEDBACK.md#deliver-and-verify-offline) with a standalone Rust executable. Studio adds [reviewed video tags](docs/OML-VIDEO-TAGS.md). Editors can [gather a timeline and audit the restored media](docs/OML-TIMELINES.md). The [Rust archive converter](docs/OML-CONVERSION.md) exchanges BagIt, RO-Crate and ASC MHL directories and measures round-trip losses. It also converts original 0.1 and 0.2 packages and switches between native versions 0.3 through 0.5. Developers can compare it with the [offline Python SDK](standards/open-media-list/SDK.md).

## Install Kehpt

The desktop preview includes the Rust app, command-line tools and LibRaw. You can start without Python or a model download.

| System | Desktop RC 10 | Installation |
| --- | --- | --- |
| macOS · Apple silicon | [Download DMG](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.10/Kehpt-macOS-arm64.dmg) | Open the disk image and drag Kehpt to Applications. |
| Windows · x64 | [Download EXE](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.10/Kehpt-Windows-x64.exe) | Run the installer, then open Kehpt from Start. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Fedora and compatible Linux · x86-64 | [Download AppImage](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.10/Kehpt-Linux-x86_64.AppImage) | Make the file executable and open it. Requires glibc 2.39+ and X11 or XWayland. [Fedora instructions](NATIVE.md#run-the-linux-appimage) |
| Ubuntu 24.04 · amd64 | [Download DEB](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.10/Kehpt-Linux-amd64.deb) | In Downloads, run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |
| Docker Engine · Linux amd64 | [Download Docker archive](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.10/Kehpt-Docker-amd64.tar.gz) | Run `docker load -i Kehpt-Docker-amd64.tar.gz`. [Import and review in Docker](docs/docker.md) |

**Before installing**, [verify your download](NATIVE.md#desktop-preview) against [SHA256SUMS](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.10/SHA256SUMS). The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block these previews.

## New in RC 10

[**Import → Selected Photos**](docs/studio.md#desktop-selection-in-rc-10) keeps your picks across pages. Check the list before you copy and resume an interrupted import. If a drive is replaced during transfer, Kehpt stops so you can reconnect it.

[**Deliver → Film**](docs/FILM.md) turns your keepers into an editable Bloodshot timeline. Preview a frame, animate a slow zoom, dissolve between shots and export an MP4 or ProRes movie with an optional recording. Movie export needs FFmpeg. The optional Bloodshot CLI can also cut linked footage and apply timeline edits.

## New in RC 9

- **Develop** keeps named snapshots and offers mask-specific scopes, focus peaking and clipping warnings. Name a mask and adjust warmth, tint or opacity.
- **Library** can export a selection to Open Media List and verify or resume recovery.
- **Import** can resume a specific selection. Proof returns check for changed edits before delivery.

### Also available

- **Import** can leave paired JPEGs on the card and keep standalone JPEGs. Check the skipped count before copying. The choice applies to the library and the backup.
- Choose **File Names** to keep the original or add a date, time or sequence. Keep Lightroom and darktable sidecars with their renamed photos.
- Run the Rust engine in **Docker** with a read-only card mount. Cull, render proofs offline and open Review and Develop in a local browser.

See the [Studio and Library guide](docs/studio.md) for setup, examples and limits.

![Cull in Desktop RC 6, with the photo grid, target count and genre settings](docs/workspace.png)

*Photographs from [NASA’s Apollo 11 archive](https://images.nasa.gov/search?q=Apollo%2011). Your own photos appear when you open a folder.*

## Your first shoot

Start with a backed-up copy of a shoot. If you’re upgrading, [save the project and catalogue first](NATIVE.md#upgrade-or-restore-the-desktop-app).

1. **Import** a card or folder. Choose where to save your photos and an optional second copy. **Check Import** previews the plan. **Copy and Verify** checks each file against the original.
2. **Cull** the imported folder, or use **Open Shoot** for photos already on disk. Pick a genre and adjust the target to see the estimated number of keepers. Check the rejects before you deliver.
3. **Review** opens your contact sheet in a local browser. Compare bursts, rate frames and open **Develop** for adjustments. Save your edits before ending the session.
4. **Deliver** JPEGs, selected originals, a gallery or a photo film. Click a star to set the minimum rating, or choose **Any** to include unrated picks.

Kehpt saves decisions with the shoot. Export XMP and CSV separately when you’re ready. Existing third-party sidecars are protected by default. Check your camera files and rating round trips in your usual editor before using this preview on a job.

You can [choose individual photos across pages and resume an interrupted selection](docs/studio.md#desktop-selection-in-rc-10) in the desktop app. You can also [import a list through the CLI](docs/studio.md#import-a-selection-and-resume-it).

On Mac, the [menu bar assistant](NATIVE.md#card-suggestions) watches for camera cards while Kehpt is running. It suggests destinations and a date layout from successful imports. Nothing copies until you confirm. Pause suggestions or forget remembered choices in **Import → Card assistant**.

### Compare a frame and refine the edit

Use the arrow keys to move between frames. Press **S** to compare a burst, **E** to develop the active frame and **Esc** to return to its place in the grid.

In Develop, press **B** to see the original beside your edit. Press **P** to hide the inspector or **F** to hide the filmstrip. Save your edits before moving to another frame. [See the workspace guide](NATIVE.md#desktop-workflow).

You can also [review an XMP preset](NATIVE.md#import-a-camera-raw-preset), [learn a colour style](NATIVE.md#learn-a-colour-style-from-examples) and [repair small distractions](NATIVE.md#remove-a-spot-or-small-distraction).

### Share a proof gallery

Send a copy of `index.html` with the proof JPEGs in the same folder. Keep `manifest.json` with your own copy. Clients can open the gallery offline, mark favourites and choose **Save list**. In Deliver, choose **Load client favourites** to render their picks without changing your ratings.

You can also [collect print and digital requests](NATIVE.md#collect-print-and-digital-requests) with a price list and verify the returned quote. Payments and printing are separate.

### Find a shoot later

Scan a drive in **Library** to browse cached previews after you unplug it. Choose a deep scan to record file hashes before moving a drive. If you move a shoot or change drives, follow the [steps to reconnect your files](NATIVE.md#move-a-shoot-or-reconnect-a-drive).

Kehpt includes an optional [read-only cloud browser](NATIVE.md#browse-cloud-storage) for storage configured in rclone.

The review and editing pages run on your computer. A gallery is a folder you choose how to share. [Set up photo and speech search in Desktop](NATIVE.md#set-up-photo-and-speech-search-in-desktop) and index a few files at a time. [Optional models and local tools](NATIVE.md#format-and-model-dependencies) are installed separately.

[Video tools](NATIVE.md#work-with-video) support offline clip previews, live SDR colour comparison and stabilised MP4 review copies. Indexing and conversion require FFmpeg and FFprobe.

[More in RC 9](NATIVE.md#editing-and-library-tools) includes [RAW and JPEG pairing](NATIVE.md#review-raw-and-jpeg-together), [subject mask refinement](NATIVE.md#adjust-part-of-a-photo-with-local-masks), exact duplicate detection on disconnected drives and 3D LUT previews. Organise [People](NATIVE.md#group-photos-by-person), browse the [offline Places map](NATIVE.md#browse-a-drive-by-place) and [add searchable keywords to proofs](NATIVE.md#make-proofs-searchable).

### Optional tools

Set up [local subject selection and edge refinement](NATIVE.md#automatic-subject-masks-on-main). BiRefNet Lite selects the foreground. ViTMatte can refine an automatic, guided or painted mask. Saved masks render offline. These experimental features require separate model downloads and ONNX Runtime.

For short video clips with a Gyroflow log, [Gyro roll](NATIVE.md#gyro-roll-on-main) smooths brief roll movements in **Deliver → Video**. Match timing from the footage or set the offset yourself. Choose **Image motion** for footage without a log.

## Build from source

Use a current stable Rust toolchain. On Windows, use the MSVC toolchain with the Windows SDK for executable icons. Build both binaries together so the desktop app can find the engine.

```sh
git clone https://github.com/a45674567/kehpt.git
cd kehpt
cargo build --locked --release -p kehpt -p kehpt-desktop
cargo test --locked --release --workspace
```

Launch `target/release/kehpt-desktop` or run `target/release/kehpt --help`. On Windows, use the corresponding `.exe` files. For RAW support in a source build, follow the [LibRaw setup](NATIVE.md#format-and-model-dependencies).

| Directory | Contents |
| --- | --- |
| [crates/kehpt](crates/kehpt) | Photography engine, catalogue, CLI and local web services |
| [crates/kehpt-desktop](crates/kehpt-desktop) | Rust desktop workspace built with egui and eframe |
| [crates/kehpt-render](crates/kehpt-render) | Image processing adapted from [LightCraft](https://github.com/storytold/lightcraft) |
| [kehpt/ui/templates](kehpt/ui/templates) | Shared review, editing, library and proof pages |
| [tools/desktop](tools/desktop) | Installer builds and upgrade checks |

The [Python reference guide](docs/python-reference.md) covers the earlier implementation and compatibility tests. For release work, see [validation](RELEASE.md), [known gaps](GOALS.md) and the [roadmap](ROADMAP.md).

## License

Kehpt is [MIT licensed](LICENSE) © 2026 Andre De Jager. Redistributors should keep the copyright and permission notice with copies of the software. Bundled components retain their [own licenses and attribution](LICENSES-THIRD-PARTY.md), including LightCraft, egui and the replaceable LibRaw shared library.
