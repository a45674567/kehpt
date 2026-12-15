[![Kehpt · You decide what stays. A sand-coloured LandCruiser follows a red track above the sea.](docs/horizon.png)](https://github.com/a45674567/kehpt/releases)

# Kehpt

Compare similar frames, make your edits and send your client a gallery, all from your computer. Kehpt keeps the originals in place and saves your choices alongside the shoot. No account or subscription is required.

[Download Desktop RC 5](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.5) · [First shoot](#your-first-shoot) · [User guide](NATIVE.md) · [Feature coverage](GOALS.md)

## Install Kehpt

The desktop preview includes the Rust app, command-line tools and LibRaw. You can start without Python or a model download.

| System | Desktop RC 5 | Installation |
| --- | --- | --- |
| macOS · Apple silicon | [Download DMG](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.5/Kehpt-macOS-arm64.dmg) | Open the disk image and drag Kehpt to Applications. |
| Windows · x64 | [Download EXE](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.5/Kehpt-Windows-x64.exe) | Run the installer, then open Kehpt from Start. Requires the Visual C++ x64 runtime and OpenGL drivers. |
| Ubuntu 24.04 · amd64 | [Download DEB](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.5/Kehpt-Linux-amd64.deb) | In Downloads, run `sudo apt install ./Kehpt-Linux-amd64.deb`. Use X11 or XWayland. |

**Before installing**, [verify the download](NATIVE.md#desktop-preview) against [SHA256SUMS](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.5/SHA256SUMS). The Mac app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block these previews.

## New on main

Browse a card while it imports, refine a reference photo with words and compare possible duplicates offline. Open **Review → Studio** to develop a RAW file, inspect an AI enhancement or merge a sequence into a new TIFF. See the [Studio and Library guide](docs/studio.md) for setup, hardware requirements and limits. These features require a source build and are newer than the RC 5 downloads above.

## Your first shoot

![Kehpt showing a shoot, its filmstrip and a shortlist of about three frames](docs/workspace.png)

*Captured in Desktop RC 5 with generated sample photos. The workspace displays the photos in the folder you choose.*

Start with a backed-up copy of a shoot. If you’re upgrading, [save the project and catalogue first](NATIVE.md#upgrade-or-restore-the-desktop-app).

1. **Import** a card or folder. Choose where to save your photos and an optional second copy. **Check import** previews the plan. **Copy & verify** checks each file against the original.
2. **Cull** the imported folder, or use **Open shoot** for photos already on disk. Pick a genre and adjust the target to see the estimated number of keepers. Check the rejects before you deliver.
3. **Review** opens your contact sheet in a local browser. Compare bursts, rate frames and open **Develop** for adjustments. Save your edits before ending the session.
4. **Deliver** JPEGs, selected originals or a gallery. Click a star to set the minimum rating, or choose **Any** to include unrated picks.

Kehpt saves decisions with the shoot. Export XMP and CSV separately when you’re ready. Existing third-party sidecars are protected by default. Check your camera files and rating round trips in your usual editor before using this preview on a job.

<details>
<summary>See Import and the macOS card assistant</summary>

![Import showing source thumbnails, destination, folder layout and copy controls](docs/import.png)

On Mac, the [menu bar assistant](NATIVE.md#card-suggestions) watches for camera cards while Kehpt is running. It suggests destinations and a date layout from successful imports. Nothing copies until you confirm. Pause suggestions or forget remembered choices in **Import → Card assistant**.

</details>

### Compare a frame and refine the edit

![Review with the current photo, its scores and the other frames in the filmstrip](docs/review.jpg)

Use the arrow keys to move between frames. Press **S** to compare a burst, **E** to develop the active frame and **Esc** to return to its place in the grid.

![Develop with the RGB histogram, light controls and tone curve](docs/develop.jpg)

In Develop, press **B** to see the original beside your edit. Press **P** to hide the inspector or **F** to hide the filmstrip. Save your edits before moving to another frame. [See the workspace guide](NATIVE.md#native-edition).

You can also [review an XMP preset](NATIVE.md#import-a-camera-raw-preset), [learn a colour style](NATIVE.md#learn-a-colour-style-from-examples) and [repair small distractions](NATIVE.md#remove-a-spot-or-small-distraction).

### Share a proof gallery

![Client proofs with a heart on a favourite photograph and the Save list control](docs/proofs.jpg)

Send a copy of `index.html` with the proof JPEGs in the same folder. Keep `manifest.json` with your own copy. Clients can open the gallery offline, mark favourites and choose **Save list**. In Deliver, choose **Load client favourites** to render their picks without changing your ratings.

<details>
<summary>See delivery settings</summary>

![Deliver with three stars selected as the minimum rating](docs/delivery.png)

</details>

You can also [collect print and digital requests](NATIVE.md#collect-print-and-digital-requests) with a price list and verify the returned quote. Payments and printing are separate.

### Find a shoot later

Scan a drive in **Library** to browse cached previews after you unplug it. Choose a deep scan to record file hashes before moving a drive. If you move a shoot or change drives, follow the [recovery guide](NATIVE.md#move-a-shoot-or-reconnect-a-drive).

Kehpt includes an optional [read-only cloud browser](NATIVE.md#browse-cloud-storage) for storage configured in rclone.

The review and editing pages run on your computer. A gallery is a folder you choose how to share. [Set up photo and speech search in Desktop](NATIVE.md#set-up-photo-and-speech-search-in-desktop) and index a few files at a time. [Optional models and local tools](NATIVE.md#format-and-model-dependencies) are installed separately.

[Video tools](NATIVE.md#work-with-video) support offline clip previews, live SDR colour comparison and stabilised MP4 review copies. Indexing and conversion require FFmpeg and FFprobe.

[More in RC 5](NATIVE.md#editing-and-library-tools) includes [RAW and JPEG pairing](NATIVE.md#review-raw-and-jpeg-together), [subject mask refinement](NATIVE.md#adjust-part-of-a-photo-with-local-masks), exact duplicate detection on disconnected drives and 3D LUT previews. Organise [People](NATIVE.md#group-photos-by-person), browse the [offline Places map](NATIVE.md#browse-a-drive-by-place) and [add searchable keywords to proofs](NATIVE.md#make-proofs-searchable).

### Try new tools on main

Build the latest source for [optional local subject selection and edge refinement](NATIVE.md#automatic-subject-masks-on-main). BiRefNet Lite selects the foreground. ViTMatte can refine an automatic, guided or painted mask. Saved masks render offline. This experiment is newer than the RC 5 installers.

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
| [crates/kehpt-desktop](crates/kehpt-desktop) | Native desktop workspace |
| [crates/kehpt-render](crates/kehpt-render) | Image processing adapted from [LightCraft](https://github.com/storytold/lightcraft) |
| [kehpt/ui/templates](kehpt/ui/templates) | Shared review, editing, library and proof pages |
| [tools/desktop](tools/desktop) | Installer builds and upgrade checks |

The [Python reference guide](docs/python-reference.md) covers the earlier implementation and compatibility tests. For release work, see [validation](RELEASE.md), [known gaps](GOALS.md) and the [roadmap](ROADMAP.md).

## License

Kehpt is [MIT licensed](LICENSE) © 2026 Andre De Jager. Redistributors should keep the copyright and permission notice with copies of the software. Bundled components retain their [own licenses and attribution](LICENSES-THIRD-PARTY.md), including LightCraft, the replaceable LibRaw shared library and the Quicksand, Inter and Instrument Serif fonts.
