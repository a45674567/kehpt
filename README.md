[![Kehpt · You decide what stays. A sand-coloured LandCruiser follows a red track above the sea.](docs/horizon.png)](https://github.com/a45674567/kehpt/releases)

# Kehpt

Compare similar frames, make your edits and send your client a gallery, all from your computer. Kehpt keeps the originals in place and saves your choices alongside the shoot. No account or subscription is required.

[Download Desktop RC 4](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.4) · [First shoot](#your-first-shoot) · [User guide](NATIVE.md) · [Feature coverage](GOALS.md)

## Install Kehpt

The desktop preview includes the Rust app, command-line tools and LibRaw. You can start without Python or a model download.

| System | Desktop RC 4 | Installation |
| --- | --- | --- |
| macOS · Apple silicon | [Download DMG](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.4/Kehpt-macOS-arm64.dmg) | Open the disk image and drag Kehpt to Applications. |
| Windows · x64 | [Download EXE](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.4/Kehpt-Windows-x64.exe) | Run the installer, then open Kehpt from Start. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Ubuntu 24.04 · amd64 | [Download DEB](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.4/Kehpt-Linux-amd64.deb) | In Downloads, run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |

**Before installing**, [verify the download](NATIVE.md#desktop-preview) against [SHA256SUMS](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.4/SHA256SUMS). The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block these previews.

## Your first shoot

![Kehpt desktop showing the shoot folder, genre and shortlist controls](docs/workspace.png)

*The screenshots show Desktop RC 4, the Native edition. Salt & Dust is a generated sample shoot.*

Start with a backed-up copy of a shoot. If you’re upgrading, [save the project and catalogue first](NATIVE.md#upgrade-or-restore-the-desktop-app).

1. **Import** from a card or start with a folder you already have. Preview the copy plan, choose a backup destination and verify copied files with SHA-256.
2. **Cull** the folder. Choose a genre and a target percentage. Kehpt groups similar frames and suggests a shortlist. Review the rejects before you deliver.
3. **Review** in your browser. Compare a burst, rate frames and open a photo to adjust exposure, colour and tone. Keep the desktop app open while you work. Save edits and end the session when you finish.
4. **Deliver** JPEGs, selected originals or a proof gallery. To collect favourites, share a copy of `index.html` and its proof JPEGs in one folder. Keep `manifest.json` with your own copy. Your client opens `index.html`, selects frames and sends you the saved list. Use it to render the final JPEGs.

Kehpt stores decisions in a hidden `.kehpt.db` file. Export XMP and CSV separately when you’re ready. Existing third-party sidecars are protected by default. Check your camera files and rating round trips in your usual editor before using this preview on a job.

### Compare a frame and refine the edit

![Review with the current photo, its scores and the other frames in the filmstrip](docs/review.jpg)

Use the arrow keys to move between frames. Press **S** to compare a burst, **E** to develop the active frame and **Esc** to return to its place in the grid.

![Develop with the RGB histogram, light controls and tone curve](docs/develop.jpg)

In Develop, press **B** to see the original beside your edit. Press **P** to hide the inspector or **F** to hide the filmstrip. Save your edits before moving to another frame. [See the workspace guide](NATIVE.md#native-edition).

Source builds on `main` also let you [review an XMP preset](NATIVE.md#import-a-camera-raw-preset), [learn a colour style](NATIVE.md#learn-a-colour-style-from-examples) and [repair small distractions](NATIVE.md#remove-a-spot-or-small-distraction). These features require a build newer than RC 4.

### Share a proof gallery

![Client proofs with a heart on a favourite photograph and the Save list control](docs/proofs.jpg)

Your client can review the gallery offline. Their favourites stay separate from your ratings. Use the list they send back to create a delivery.

On `main`, you can also [collect print and digital requests](NATIVE.md#collect-print-and-digital-requests) with a price list and verify the returned quote. Payments and printing are separate.

### Find a shoot later

Scan a drive in **Library** to browse cached previews after you unplug it. Choose a deep scan to record file hashes before moving a drive. If you move a shoot or change drives, follow the [recovery guide](NATIVE.md#move-a-shoot-or-reconnect-a-drive).

Source builds include an optional [read-only cloud browser](NATIVE.md#browse-cloud-storage) for storage configured in rclone.

The review and editing pages run on your computer. A gallery is a folder you choose how to share. On main, [set up photo and speech search in Desktop](NATIVE.md#set-up-photo-and-speech-search-in-desktop) and index a few files at a time. [Optional models and local tools](NATIVE.md#format-and-model-dependencies) are installed separately.

## Build from source

[Video tools on main](NATIVE.md#work-with-video) support offline clip previews, live SDR colour comparison and stabilised MP4 review copies. Indexing and conversion require FFmpeg and FFprobe.

[New on main](NATIVE.md#editing-and-library-tools-on-main) since Desktop RC 4 — [review RAW and JPEG together](NATIVE.md#review-raw-and-jpeg-together), [refine subject masks on patterned backgrounds](NATIVE.md#adjust-part-of-a-photo-with-local-masks), find exact duplicates on disconnected drives and preview 3D LUTs. Organise [People](NATIVE.md#group-photos-by-person), browse the [offline Places map](NATIVE.md#browse-a-drive-by-place) and [add searchable keywords to client proofs](NATIVE.md#make-proofs-searchable).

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
| [crates/kehpt-desktop](crates/kehpt-desktop) | Native desktop workspace |
| [crates/kehpt-render](crates/kehpt-render) | Image processing adapted from [LightCraft](https://github.com/storytold/lightcraft) |
| [kehpt/ui/templates](kehpt/ui/templates) | Shared review, editing, library and proof pages |
| [tools/desktop](tools/desktop) | Installer builds and upgrade checks |

The [Python reference guide](docs/python-reference.md) covers the earlier implementation and compatibility tests. For release work, see [validation](RELEASE.md), [known gaps](GOALS.md) and the [roadmap](ROADMAP.md).

## License

Kehpt is [MIT licensed](LICENSE) © 2026 Andre De Jager. Redistributors should keep the copyright and permission notice with copies of the software. Bundled components retain their [own licenses and attribution](LICENSES-THIRD-PARTY.md), including LightCraft, the replaceable LibRaw shared library and the Quicksand, Inter and Instrument Serif fonts.
