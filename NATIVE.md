# Kehpt desktop and command-line guide

**Using [Desktop RC 12](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.12)?** Start with the [native workspace and Lightroom migration guide](docs/LIGHTROOM.md). If you still have RC 10, see [the earlier workflow](docs/desktop-rc10.md#your-first-shoot).

The desktop app starts the Rust engine installed beside it. The engine embeds the review, editor, gallery and library templates, SQLite and the LightCraft finishing code. It requires no Python installation, virtual environment or renderer process. Use a backed-up copy of a shoot during evaluation.

See [Studio and Library](docs/studio.md). It covers contact sheets, local models, compact indexes, visual comparison, RAW processing, enhancement, frame merging and GPU setup.

## Desktop workflow

Choose **Open folder** to browse a shoot, **From Lightroom** to copy an existing catalog or **Import from card** for a verified transfer. Library, Cull, Develop and Deliver share one window. [Use the folder workspace shortcuts](docs/LIGHTROOM.md#work-through-a-shoot) to navigate photos, rate and edit. A folder project saves changes beside each original. Back up the whole folder, including its hidden files.

### Experimental RAW previews in development builds

In Develop, **Quick preview** marks a temporary image. Kehpt first looks for a JPEG embedded by the camera. For larger JPEGs between 12 and 50 megapixels, Kehpt can decode a reduced image directly from sequential RGB or YCbCr data. Embedded images must fit within 8 MiB and 16,000 pixels per side. For a RAW without a suitable JPEG, you can try FlashRaw by setting `KEHPT_FLASHRAW_PREVIEW=1` before launching a build from the current source. The trial supports selected Bayer files and requires the packaged LibRaw extension. Launch normally without the variable to turn it off.

Wait for the badge to disappear before judging colour or fine detail. LibRaw develops the actual edit and export. The trial can show a photo sooner but adds work before the final render. [See the test instructions and limits](docs/release-checklist.md#time-the-release-of-the-exposure-slider).

### Classic tools

Open **☰ → More tools** for AI Culling, Classic Review and Studio, Proofs, Film and Batch Delivery, Drive Search and Indexing or Reconnect Files. The sidebar, shortcuts and browser controls below apply to these classic tools. Use the sidebar to move between tasks. Use **Views** in narrow windows. Press **Ctrl+O** to open a shoot, **Ctrl+1** through **Ctrl+6** to switch views in sidebar order and **F9** to show or hide the sidebar. On Mac use **Command** in place of **Ctrl**. The desktop follows the system light or dark setting. The main menu lets you change the appearance or increase contrast for this session. Browser views follow your browser settings.

- **Import** previews the source before you copy. Select a date layout, check the plan and follow the file counts during transfer. Choose **Stop** to finish the current photo and any backup, then repeat the import to continue. [Card suggestions](#card-suggestions) can fill in the destinations for you.
- **Cull** shows photos from the shoot and estimates how many frames your target will keep. Changing genre adjusts the scoring priorities. Manual decisions survive a new cull. The active shoot carries over to Review and Deliver.
- **Review** outlines the selected photograph. Open it to see the filename, available camera details, quality scores and neighbouring frames. Press **K** to keep, **R** to reject, **0–5** to rate, **S** to compare a burst or **E** to develop. **Esc** returns to the grid. The rating brush applies the chosen rating to every frame you drag across.
- **Develop** opens in the same tab. Save your edits and use the back arrow to return to the selected photo in Review. The workspace size button cycles through Standard, Large and Compact. Press **B** for side-by-side comparison, **P** for the inspector or **F** for the filmstrip when focus is outside the adjustment fields. Undo and redo apply within the current editing page. [Named snapshots](docs/GREYCARD.md#try-it-in-develop) persist between sessions. The RGB, luma, waveform, RGB parade and vectorscope views measure the rendered preview. Select a mask to isolate measurements or use the clipping and focus overlays. Check the full-resolution render separately.
- **Library** lists scanned folders and drives with their file counts. Select a source to reuse its scan settings. **Browse Library** groups drives, albums and saved searches in a sidebar. Hide it for more space. The checkboxes and selection outline indicate the files affected by a tag or album change.
- **Proofs** open offline in a browser. Select the heart to mark a favourite, then choose **Save list**. The JSON file can be returned to the photographer for delivery.

## Desktop preview

For the portable Linux version, follow the [AppImage steps](#run-the-linux-appimage). For other packages, download the installer for your system and SHA256SUMS from [Releases](https://github.com/a45674567/kehpt/releases). Check the installer digest with `shasum -a 256 FILE` on macOS, `Get-FileHash FILE` in Windows PowerShell or `sha256sum FILE` on Linux. Stop if it differs. The macOS app has an ad hoc signature and lacks Apple notarization. The Windows installer lacks a publisher signature. Your system may block these previews. Follow your organization's software policy.

| System | Install and start | Remove |
| --- | --- | --- |
| Apple silicon Mac | Open the DMG, drag Kehpt to Applications, eject the disk image and open Kehpt. | Quit Kehpt and move the app to Trash. |
| Windows x64 | Run the EXE as your user, then open Kehpt from Start. Requires the Microsoft Visual C++ x64 runtime and OpenGL graphics drivers. | Use Installed apps. |
| Linux x86-64 AppImage | [Verify and run the AppImage](#run-the-linux-appimage) as your usual user. | Quit and delete the AppImage. |
| Ubuntu 24.04 amd64 | Run `sudo apt install ./Kehpt-Linux-amd64.deb` in Downloads, then select Kehpt in the launcher. Use an X11 or XWayland desktop with a file chooser portal. | Run `sudo apt remove kehpt`. |

To start with the new workspace, [open a backed-up folder](docs/LIGHTROOM.md#choose-how-to-start). For the classic shoot database and browser workflow, follow these steps.

1. Choose **☰ → More tools → AI Culling**, open a backed-up shoot, set the genre and target, then choose **Cull Shoot**.
2. In **Review**, choose **Open Contact Sheet**. Review, editing and library browsing use the default browser on a local connection. Save edits before choosing **End session**. Select **Write XMP & CSV** to export decisions.
3. In **Deliver**, choose a format, a parent folder outside the shoot and a new folder name. For photos, select a minimum star rating or **Any** to include unrated picks. Choose **Create Delivery**.

The desktop packages include the Rust engine and a dynamically loaded LibRaw build. Camera support varies. The desktop window covers common workflows, including setup for [photo and speech search](#set-up-photo-and-speech-search-in-desktop). Some advanced options require the CLI. To build from source, run `cargo build --release --locked -p kehpt -p kehpt-desktop` and launch `target/release/kehpt-desktop` alongside the engine. Use the OS-specific scripts under `packaging` in the order shown in the Tests workflow to package it.

See [selective import](docs/studio.md#desktop-selection-in-rc-10) and [Deliver → Film](docs/FILM.md) for additional desktop workflows.

## Run the Linux AppImage

Download the [RC 12 AppImage](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/Kehpt-Linux-x86_64.AppImage) and [SHA256SUMS](https://github.com/a45674567/kehpt/releases/download/desktop-v0.5.0-rc.12/SHA256SUMS) to the same folder. Open a terminal there and run the following commands. Continue only if the checksum says `OK`.

```sh
grep '  Kehpt-Linux-x86_64[.]AppImage$' SHA256SUMS | sha256sum -c - &&
chmod +x Kehpt-Linux-x86_64.AppImage &&
./Kehpt-Linux-x86_64.AppImage
```

Kehpt runs with your account’s normal file permissions. You can move the file to a folder such as `~/Applications`. If you see “Permission denied”, check the executable bit and that your folder permits launching programs. If you see “Cannot mount AppImage” or FUSE is unavailable, start Kehpt with `./Kehpt-Linux-x86_64.AppImage --appimage-extract-and-run`. This unpacks a temporary copy at launch.

The RC 12 build targets Intel and AMD 64-bit Linux with glibc 2.39 or newer. We tested startup on Fedora 44 with a virtual X display. On a Wayland desktop, enable XWayland. Kehpt also uses OpenGL, libxkbcommon-x11, the desktop file chooser portal and xdg-utils. Library, Cull and Develop run in the native window. Classic Review still opens in your default browser.

## Upgrade or restore the desktop app

This preview is **0.5.0-rc.12**. Check the installed version with `kehpt --version`. Keep the previous installer and its matching checksum. Before replacing the app, close all sessions and copy each entire shoot, the catalogue and any custom profiles to separate storage. Include the hidden `.kehpt` directory, `*.kehpt.json` sidecars, `.kehpt.db` and `.kehpt_previews` where present. Test the new version on a copy. Use [Review Classic Picks](docs/LIGHTROOM.md#bring-over-classic-kehpt-picks) to bring selected decisions into a folder project. RC 10 and earlier cannot read folder edits. RC 11 can reopen [manual lens corrections](docs/LIGHTROOM.md#correct-lens-distortion) saved by RC 12, but skips this setting when importing directly from Lightroom. Older versions cannot display saved searches that use a reference image or negative phrase. Keep your catalogue backup until you have checked the upgrade.

| System | Upgrade | Restore a previous version |
| --- | --- | --- |
| Apple silicon Mac | Quit Kehpt. Move the old app to a backup folder. Drag the new app from the DMG to Applications and eject the DMG. | Quit, move the new app out of Applications and move the previous app back. |
| Windows x64 | Quit and run the verified installer under the same Windows account. Keep the current installation folder. | Quit and run the earlier installer in the same folder. |
| Linux AppImage | Quit, keep the old file in a separate folder and verify the new download before launching it. | Quit and run the saved AppImage. |
| Ubuntu 24.04 amd64 | Quit and run `sudo apt install ./Kehpt-Linux-amd64.deb` with the new file. | From the folder containing the verified earlier file, run `sudo apt install --allow-downgrades ./Kehpt-Linux-amd64.deb` and review the proposed changes. |

Replacing the executable leaves the project and catalogue in place. If you also need to restore data, keep any edits made after the upgrade separate. Restore the project and catalogue backups together to their original paths with Kehpt closed. Check several ratings, saved edits and offline albums before resuming work.

## Docker on Linux

Use the [Docker guide](docs/docker.md) to load the image, import from a read-only card, cull and review in a local browser.

## Run the CLI included in Desktop

The desktop app and its command line use the same packaged RAW decoder. No extra LibRaw installation is needed for these commands. Use the full path when another version is on PATH.

| Platform | Check the packaged engine |
| --- | --- |
| Apple silicon Mac | `/Applications/Kehpt.app/Contents/MacOS/kehpt --version` |
| Windows PowerShell, default installation | `& "$env:LOCALAPPDATA\Programs\Kehpt\kehpt.exe" --version` |
| Linux AppImage | `./Kehpt-Linux-x86_64.AppImage --cli --version` |
| Ubuntu DEB | `/usr/bin/kehpt --version` |

## Install the CLI

Use the matching native artifact from the Tests workflow on main or build from this checkout with current stable Rust and the platform C toolchain. The first build fetches the locked dependencies. On Windows use the MSVC toolchain.

```sh
cargo build --locked --release -p kehpt
./target/release/kehpt --version
./target/release/kehpt --help
```

The executable is named `kehpt.exe` on Windows. On macOS and Linux, run `chmod +x kehpt` if extracting the workflow ZIP removes execute permission. Compare the executable hash with SHA256SUMS. The builds are unsigned. Keep the included license notices. To avoid ambiguity with an existing installation, invoke the new binary by its full path. The examples below assume that `kehpt` resolves to the Rust executable.

### Install, update and roll back the executable

Verify the download against the checksum from the trusted workflow first. Run the following from the extracted folder, replacing BIN_FOLDER with a dedicated folder you control. Keep the extracted license notices with the installation. The optional `--sha256` argument takes the expected 64-digit digest.

```sh
./kehpt install BIN_FOLDER
BIN_FOLDER/kehpt --version
```

To upgrade, close the application and run the newer downloaded binary with the same install directory. To restore the previous binary, run `./kehpt install BIN_FOLDER --rollback` from the extracted folder. The installer retains verified binaries under `.kehpt-versions` and refuses to replace an unmanaged or modified executable. It leaves PATH, projects, catalogues and separately installed libraries alone. On Windows use `kehpt.exe` and close the installed executable before upgrading.

## Work through a shoot

```sh
kehpt import CARD LIBRARY --backup SECOND_DRIVE --dry-run
kehpt import CARD LIBRARY --backup SECOND_DRIVE
kehpt cull LIBRARY/2026-12-14 --genre wedding --target 20 --no-export
kehpt review LIBRARY/2026-12-14
kehpt export LIBRARY/2026-12-14 --dry-run
kehpt export LIBRARY/2026-12-14
kehpt gallery LIBRARY/2026-12-14 PROOFS --saved-edits
kehpt proof PROOFS
kehpt develop LIBRARY/2026-12-14 JPEG --saved-edits --favourites favourites.json
kehpt copy-picks LIBRARY/2026-12-14 DELIVERY --tiers --by-scene
```

In **Import**, choose **File Names** to keep the original name or add the date, time or a sequence. For example, **Date + original** saves `DSC_0421.NEF` as `20260418_DSC_0421.NEF` for a capture on 18 April 2026. **Include XMP edits and ratings** is on by default.

### Preserve Greycard edits during import

In a build from main, turn on **Import → Preserve Greycard edits** to bring the original edit files into your destination and optional backup. This setting starts off. Kehpt copies and verifies the files without interpreting or applying the adjustments.

For a photo named `A.NEF`, Kehpt looks for `A.NEF.gcd` and `A.NEF.gcd.other` both beside it and inside the same folder’s `.greycard` directory. It can preserve all four. A file called `A.gcd` is ambiguous and stays on the card. The JPEG in a pair has its own files. Skipping or deselecting the JPEG also excludes its edits. XMP has a separate switch.

```sh
kehpt import CARD LIBRARY --greycard --pair-raw-jpeg --backup BACKUP --rename "Roll-{seq}" --dry-run
```

Choose **Check Import** to see how many Greycard files were found, including the alternate copies. For a renamed photo, `.greycard/A.NEF.gcd` could become `.greycard/Roll-0001.NEF.gcd`. The backup keeps the card layout. A name already used by an unrelated edit can add a suffix to the whole capture.

**Keep the card if edits were skipped.** When a matching original already exists, Kehpt leaves its edits alone. An unmatched sidecar sets `needs_review` and leaves `completed` false. Compare the original with the destination and check `greycard_skipped_paths` in `summary.json`. Use the source build to resume or verify imports containing Greycard edits. These files stay out of client deliveries made with `copy-picks`.

### Keep RAW and JPEG together during import

RC 12 offers three choices under **Import → RAW + JPEG**. **Separate files** remains the default. RC 10 installers offer separate files or skipping the paired JPEG.

| Choice | What happens |
| --- | --- |
| **Separate files** | Each file gets its own date and name. A rename template can give the JPEG and RAW different sequence numbers. |
| **Keep together** | When you include both files, the RAW supplies the date folder, sequence and name for the pair. A shared XMP is copied once. Each full-name XMP stays with its photo. |
| **Skip paired JPEGs** | Leave the matching JPEG and its JPEG-specific XMP on the card. This excludes them from **both destinations**. Choosing only the JPEG still imports it. |

For example, take `IMG_0042.NEF` and `IMG_0042.JPG` in one card folder. With **Keep together** and **Date + sequence**, both may become `20260418_0001` with their original extensions. If a name or sidecar conflicts, both move to the same available suffix, such as `20260418_0001_1`. The backup keeps the card layout and resolves its own collisions. Choose **Check Import** to see the file, capture and pair counts and sample paths for up to three pairs.

```sh
kehpt import CARD LIBRARY --backup BACKUP --pair-raw-jpeg --rename "{date}_{seq}" --dry-run
kehpt import CARD LIBRARY --backup BACKUP --pair-raw-jpeg --rename "{date}_{seq}"
```

Include both paths in a [selection list](docs/studio.md#desktop-selection-in-rc-10) to keep them together. Selecting one never adds the other. Pairing requires exactly one supported RAW and one JPEG with the same name before the extension, including case, in the same card folder. It cannot determine whether they depict the same moment. **Keep together** stops if the selected pair is ambiguous or existing copies cannot share a name safely. Review the files or choose **Separate files**. The option to skip paired JPEGs (`--skip-paired-jpegs`) leaves ambiguous groups in the import. Check `skipped_jpeg_paths` in the saved summary before clearing a card.

Stopping finishes the current capture and its backup. **Resume** uses the names and pairs in the saved selection. Use RC 12 to resume a paired selection. After import, [review both files as one capture](#review-raw-and-jpeg-together) in Cull.

Run without arguments to choose a shoot, genre and target interactively. Use `kehpt import --list-cards` to look for mounted DCIM folders. A backup retains the original card folder structure even if primary copies are renamed. Use `--no-xmp` to exclude XMP files during import or pick delivery. Both frame.xmp and frame.CR3.xmp follow renamed files and collision suffixes. Repeat imports leave edits on matching library originals alone. The separate card backup still checks the source sidecars.

### Card suggestions

On macOS, the menu bar shows **Card ready** when Kehpt detects a mounted volume containing a DCIM folder. Keep Kehpt running, even if hidden. On any platform, use **Import → Card assistant → Check for cards** to check manually. Choose **Review import** to fill in the form or **Dismiss** to skip the offer. Connecting a card never starts a copy.

With the assistant enabled, Kehpt keeps up to 12 successful import choices in `~/.kehpt/import-assistant.json`. It prefers the most common destination, backup and date layout for that card name, falling back to your other imports for a new name. If a destination is disconnected, choose the folders yourself. To stop learning, turn off the assistant. Use **Forget import history** to remove saved choices.

### Copy and verify

In **Import**, choose a source, set **Save photos to** and select a folder layout. For a separate backup, enable **Make a second copy** and choose a folder on another drive.

Choose **Check Import** or use `--dry-run`. Kehpt hashes the source, checks sidecars and plans names in capture order. It reports library duplicates, repeated photos on the card and the estimated size of new library files. Allow extra space for the backup and logs. A dry run creates no folders.

Choose **Copy and Verify** to start. Each confirmed import creates a run under `kehpt_import_logs` in the library. The scan plan is saved to `scan_manifest.csv` before copying. The running `copy_log.csv` records each completed item or error, including verified backup paths. Check `summary.json` for `completed: true` and compare your disks before clearing a card. The Rust `copied` count includes backup files and sidecars. Use `images_copied` for new primary images, `backed_up` for verified backup files and `bytes` for new primary data. If a transfer stops, keep the card and inspect the logs. Correct the problem and repeat the import. Each run gets a separate log and checks existing files before reusing them.

Keep a trusted copy of `summary.json` separate from the disks. In **Import**, select the current destination or second copy. Expand **Recheck a previous import**, choose **Verify destination…** or **Verify backup…** and open that summary. You can disconnect the card. To check both destinations together, use the CLI.

```sh
kehpt verify-import summary.json --library /media/Library --backup /media/Backup
kehpt verify-import summary.json --backup /media/Replacement
```

The check reads each distinct recorded photo and sidecar at the same relative path under the chosen root. It compares size and SHA-256 and reports up to ten failures, with a nonzero exit status on error. It never replaces a changed file. An edited sidecar will also differ. Extra files are outside the check. Use a completed Rust import summary up to 64 MiB on a system with the same path format. The summary is unsigned, so protect it from changes. A successful result covers the requested copies only.

RC 12 also offers [Library → Check Import Files](docs/LIGHTROOM.md#check-imported-files-in-library). For the same read-only issue list from the CLI, use the following command.

```sh
kehpt verify-import summary.json --library /media/Library --backup /media/Backup --review
```

With `--review`, a successful command means the report was generated. Check `failed` for the number of mismatches. Each entry in `issues` lists its location, relative path, status, related photos and corresponding copies on the other checked drive. Omit `--backup` for a library-only check. Older reports without source paths cannot link copies across drives. Leave off `--review` in scripts that depend on a nonzero exit for mismatches.

To [restore one missing edit](docs/LIGHTROOM.md#restore-a-missing-imported-edit), inspect its `photos` and `copies` in the two-drive review above. Use the eligible issue’s `restore_token` in a separate command. Replace `TOKEN` with the value from that issue.

```sh
kehpt verify-import summary.json --library /media/Library --backup /media/Backup --restore-edit TOKEN
```

Use only a trusted summary. A token ties the selection to the reviewed report, folders and file. It cannot authenticate the report. Both destinations are rechecked before writing. On success, `restored_edit` gives the relative library path and `issues` lists any remaining problems. Run the ordinary verification command to require a complete match.

### Cull, export and proof

Culling uses two decode workers and four scoring workers by default. Reduce `--workers` and `--score-workers` for high-resolution shoots on memory-constrained machines. Run individual steps with `--stages ingest,cluster,score,select`. A run without the selection stage leaves decisions and exports alone. The review reasons distinguish blinks, soft focus, poor exposure, weaker duplicates and frames below the cutoff. A group winner can still carry a focus or blink warning.

Replace the example date with an imported folder. Use separate destinations for the library, backup and deliveries. Inspect the import manifest and verify both disks before reusing a card. Import never erases a card. The CLI normally writes XMP when culling. Desktop waits until you choose **Write XMP & CSV**. Existing foreign sidecars are protected by default. The explicit overwrite option makes a verified backup. Review listens on loopback. Use `--no-browser` to open the printed address manually. Press Ctrl+C to stop it.

**Protect sidecars** by checking the plan with `kehpt export SHOOT --dry-run`. Resolve ambiguous pairs such as two distinct files named `frame.xmp` and `frame.XMP` before you export. The application checks destinations before writing and rechecks each existing packet against its original SHA-256 after staging. If an editor saved a change in the meantime, review it before retrying. Stop other metadata writers while exporting. The filesystem cannot lock out a separate editor between the final check and rename. Earlier writes in a batch can remain if a later file changes.

**Preview proofs** with Desktop RC 2 or later. In **Deliver**, choose the gallery format, set the title and create the gallery. Select **Preview proof gallery** or run `kehpt proof PROOFS`. The browser displays a local page rebuilt from the completed manifest. Each JPEG must match its recorded checksum and be at most 64 MiB. Older galleries without a title in their manifest display “Proofs”. Choose **Save list** before stopping the session. The desktop app uses a new local port each time, so earlier browser selections may be unavailable. Choose **Deliver → JPEGs → Load client favourites…** to use the downloaded list, or pass it to `develop --favourites`. This local preview does not publish the gallery.

The editor checks for changes to originals and refuses stale saves from another tab. Reload the editor before retrying a conflict. A full-resolution download uses the same JPEG encoder and quality as a saved batch edit. To open originals externally, pass the full path of a trusted executable or a macOS application bundle to `review --editor`.

Keep the SQLite project alongside its originals. Back up the whole directory with both applications closed, including hidden files. Use one version at a time. Before moving a folder, follow the [reconnect steps](#move-a-shoot-or-reconnect-a-drive). A re-cull replaces automated calls and preserves human decisions. Try `kehpt taste train SHOOT --project` after reviewing at least six frames. In Desktop, **Review → Train preferences… → Replace & train** replaces the previous project model. The local model activates on subsequent culls. Use `--no-taste` to bypass it. Keep a separate copy of trained models before retraining.

<a id="editing-and-library-tools-on-main"></a>

## Editing and library tools

### Send a photo to another editor

For folder projects, [edit and return a copy](docs/LIGHTROOM.md#edit-a-copy-in-another-application) from **Deliver → Single**. Choose a finished JPEG or a working TIFF. The external editor gets a new file outside the project. To compare the result, select the source version and use **Add retouched copy…**.

In classic **Review**, choose a trusted external application. Select its executable on Windows or Linux, or the application bundle on macOS. Choose an existing folder outside the shoot for JPEG copies, then open the review session. Open a frame and choose **Open JPEG copy in editor**. Each click creates a new full-resolution JPEG with the frame’s saved adjustments and repairs. Save any pending changes in Develop first. Extra effects selected in Deliver are separate.

```sh
kehpt review SHOOT --editor "/path/to/editor" --editor-copies "/path/to/Editor Copies"
```

For a RAW workflow, choose **Let the external editor open originals** or omit `--editor-copies`. The button then reads **Open original in editor**. The other app receives the source path and may change the file or its sidecar. Use a backed-up shoot. End Review to change the app or destination.

Kehpt sends one file to the selected application. The application decides whether to open it, start an import or show another prompt. A successful launch does not confirm a catalogue import or transfer Kehpt’s editable settings. JPEG copies remain in the folder after the editor closes.

### Compare focus across a burst

In Review, open a photo and press **S**. Select **Pick detail** and click a feature such as an eye. Each visible frame shows a crop at the same relative position. Press **D** from the whole-frame view to compare centres. Press **D** again or choose **Whole frames** to return. Move with the arrow keys and rate with **0–5**. Press **Esc** to return to the selected photo.

Kehpt decodes each visible original on demand, after orientation and before edits. It sends up to 320 × 320 pixels as a lossless PNG to the local viewer. Near an edge the crop shifts inward. A narrow window may scale it down. The point stays fixed across the burst, so a moving subject may leave the crop. Reconnect missing originals to compare them. If a file has changed, check it against your backup.

### Review RAW and JPEG together

Choose **Cull → Pair RAW + JPEG** for a shoot that contains both versions of the same exposures. Check the filenames first. Two unrelated photos with the same name and no capture information can look like a pair.

```sh
kehpt cull SHOOT --pair-raw-jpeg --dry-run
kehpt cull SHOOT --pair-raw-jpeg --count 100 --no-export
kehpt review SHOOT
kehpt export SHOOT
kehpt copy-picks SHOOT DELIVERY --rename "Event-{seq}"
```

The dry run counts names only. Each pair needs exactly one RAW and one JPEG in the same folder with an identical stem, such as `IMG_0042.CR3` and `IMG_0042.JPG`. A full cull checks for ambiguous names, conflicting camera models or capture times when both files supply them, and existing JPEG decisions, saved edits or proof keywords. Resolve conflicts before pairing or keep the files separate. If import split the names or date folders, these files stay separate.

- **Review** counts each pair once towards the shortlist. The RAW supplies the score, preview and shared decision. Open the card to see both names.
- **Export** writes one CSV row and one shared stem-based XMP per capture. Sidecar protection still applies. It leaves embedded JPEG metadata and full-name sidecars such as `IMG_0042.JPG.xmp` alone.
- **Develop and Gallery** render the RAW once. **Deliver → Originals** includes both source files, preserves separate full-name sidecars and uses the same sequence number and collision suffix for both files. Check the delivery manifest before moving originals.

Keep pairing enabled on each full cull. A full cull without it restores separate file review and retains manual RAW decisions. Staged runs reuse existing pairs. Earlier releases do not understand pairs. Back up the complete project before changing versions.

### Keep exposure brackets together

In Cull, enable **Keep exposure brackets together** or run `kehpt cull SHOOT --protect-brackets --no-export`. The option is off by default. Kehpt keeps every frame in a likely set, counting those frames towards the target even if the whole set takes you over it. Your manual keeps and rejects take precedence.

In Review, choose **Brackets**, open a frame and press **S** to compare the set from dark to light. EV labels measure stops relative to the middle exposure. Automatic bracket picks also appear under **Uncertain** for inspection. Running just `--stages select` uses the saved sets. Run a full cull with the option off to clear the grouping.

Kehpt looks for 3, 5, 7 or 9 consecutive, visually similar photos with evenly spaced shutter speeds, matching camera model, ISO and aperture, and original capture times within the burst window (at most four seconds). Lens and focal length must match when present. Ordinary exposure changes can look like a bracket. Missing metadata, interleaved cameras, longer sequences or changes in ISO or aperture can prevent detection. Use [Studio](docs/studio.md) to merge a verified bracket into a new TIFF.

### Review repeated originals

Run `kehpt project suggest PROJECT` to [find exact copies](docs/LIGHTROOM.md#review-exact-copies). Matching rows in `analysis` carry the same numeric `copy_set` within that report. Only files with identical original bytes share an ID. Unique files omit the field. These IDs can change between runs.

In `cull --json` and `project suggest`, `shared_scores` counts fresh measurements shared within this run. The built-in scorer checks both the original digest and the dimensions and RGB pixels of each decoded preview. A forced cull can still share fresh measurements. Custom face models score separately. The `reused_scores` count in project suggestions covers measurements loaded from a previous run.

### Give creative variations a separate chance

Turn on **Separate creative variations** in Cull or add `--protect-variations`. Within a potential burst, Kehpt checks each candidate against the first frame using aspect ratio and a 5 × 5 grid of preview colours. Large shifts in colour, brightness or composition can start a new group. Each group gets a separate chance at the shortlist. Your target and manual decisions still apply.

Review shows the reason beside the frame’s score explanation. Lighting changes and motion can also split a burst. Subtle differences such as a glance or a gesture may stay together. Use Survey to compare the group. For staged runs, include the `cluster` stage when changing this option.

### Measure a shortlist against delivered photos

Use a fresh copy of a shoot and a folder of the photographer’s delivered files with matching filename stems. Compare the default and protected runs before rating any frames.

```sh
kehpt cull SHOOT --target 25 --no-export
kehpt eval SHOOT DELIVERED --strict
kehpt cull SHOOT --target 25 --protect-variations --no-export
kehpt eval SHOOT DELIVERED --strict
```

**Recall** measures how many matched reference picks the shortlist included. **Precision** measures how many shortlisted frames appear in the reference picks. Inspect `multiple_reference_picks_per_group` for bursts where the photographer chose several frames and `missed_frame_reasons` for reasons a frame fell out of the shortlist.

The normal report includes unmatched names, reference coverage and manual overrides. Strict mode stops on unmatched picks, missing selections, manual overrides or duplicate case-insensitive filename stems in either set. An unpaired RAW and JPEG with the same stem are ambiguous. [Paired files](#review-raw-and-jpeg-together) count as one project capture. Supply one reference per capture, keep the reference folder outside the shoot and check that both sets refer to the same capture. The filename check cannot identify renamed or substituted photos.

### Stop a Library scan

On [main](README.md#build-from-source), choose **Library → Scan Media**. Kehpt shows how many files it has found while searching large folders. Once indexing starts, the counter shows completed files. **Deep scan** also shows megabytes read while checking file contents, so you can follow a large video before the file count changes.

Choose **Stop** and wait for **Stopped** before disconnecting the drive. The last saved scan stays searchable. Restart with **Scan Media**. Kehpt can reuse cached previews, but a deep scan reads the files again. Changes to the offline map take effect only when the scan finishes.

If a previously populated folder now has no visible files, Kehpt keeps its last scan. It also checks that the same folder is still attached before saving. Check the drive and scan location before retrying.

### When a different drive uses the same path

On main, a successful scan of a nonempty folder saves a fingerprint of the folder in the local catalogue. Kehpt leaves the drive untouched. If the operating system reports a different folder at the next scan, Kehpt keeps the previous catalogue searchable and stops before indexing the replacement.

- **Original drive disconnected** — Reattach the original and scan again.
- **Restored from backup after a deep scan** — Choose [Reconnect → Library drive](#move-a-shoot-or-reconnect-a-drive). Enter the existing catalogue name and the restored folder, even if its path is unchanged. Choose **Check Drive**, review the file count and location, then choose **Reconnect**. Kehpt checks every previously present file by checksum and backs up the catalogue before accepting the copy. Swapping the folder after review requires another check.
- **Different collection** — Scan it at a different path with a new catalogue name. A quick or metadata scan alone cannot verify a replacement.

When upgrading an older catalogue, the first rescan looks for at least one nonempty file from the last scan at the same relative path. It checks the stored checksum if available, otherwise size and modification time. Check that the correct drive is attached before this first scan. Folder IDs can change on remount or be reused by a filesystem. Keep an independent backup and use a deep scan before moving originals.

### Check copies before reorganising drives

Choose **Library → Deep scan with content hashes** for each drive. Open **Browse Library → Exact duplicates** to see catalogue entries with matching SHA-256 hashes, even after you disconnect a drive. Search to narrow the list. The count still includes matching entries on other drives.

```sh
kehpt library scan /Volumes/Archive --name Archive --depth deep
kehpt library scan /Volumes/Backup --name Backup --depth deep
kehpt library find --duplicates
kehpt library find --duplicates --drive Archive
```

Only entries present at the last deep scan count. A later light or metadata scan removes that drive from this comparison. Two catalogue entries can point at the same physical file when indexed folders overlap. Reconnect, rescan and verify independent backups before removing anything. This view never deletes files. Use **Find similar** for visually related frames with different bytes.

### Reuse library filters

In **Library**, narrow a search by drive, folder, album or exact duplicates. Choose **Save search** in the organisation menu, give the search a name and select **Save**. Open it in the sidebar to run it against the latest scan. You can also save just the filters, without search text. People, Places and visual similarity filters cannot be saved.

```sh
kehpt library find "ceremony" --drive Wedding --folder "Day 1/" --save Ceremony
kehpt library find --duplicates --drive Wedding --save "Wedding copies"
kehpt library find --bin Ceremony
kehpt library forget-search Ceremony
```

A saved search stores the query and filters. Its contents can change when you rescan, add a tag or change an album. Reusing a name replaces the search. Select **×** beside a search to remove it. Files and albums stay in place. Older versions continue to see text-only searches. Filtered searches are hidden in versions that cannot apply the filters.

### Set up photo and speech search in Desktop

Open **Library → Search, video & faces → Photo and speech search**. The model downloads and processing are optional. Use only trusted local programs and libraries. Installers do not include these extra tools.

1. Choose **Download CLIP** for visual search or **Download Whisper Tiny** for speech. Each button uses curl and HTTPS to fetch only the selected model files from Hugging Face. Kehpt checks SHA-256 and reuses verified files. It does not send media, filenames or transcripts to the model host.
2. For CLIP, select the ONNX Runtime shared library supporting API 20. For speech, select the **whisper-cli** and **FFmpeg** executables. Choose **FFprobe** before a deep scan to read stream metadata and skip video clips without audio. You can skip tools already configured on your system. Picker choices last until you quit. **Clear** restores the system setting.
3. Scan a folder with a drive name or enter the name of a previously scanned drive. A light or deep scan supplies photo previews. Use a deep scan and **Index video frames** to include a representative frame per supported video.
4. Choose **Index photo previews** or **Transcribe recordings**. Leave the language blank for automatic detection or enter a Whisper language code such as `en`. A language change replaces each completed transcript. Keep the drive connected for transcription. Allow about 115 MB of temporary disk space per hour of audio in the longest clip.
5. The first batch defaults to 250 previews or 10 clips. Repeat until **Remaining** reaches zero or select **Process all remaining files on this drive**. Batches skip completed work with the same settings. A failure stops that batch and preserves completed files. Check any reported source or tool problem before retrying.
6. Open **Browse Library**. Choose **Photo content** to describe an image or **Text & speech** to find words. The catalogue retains the index and transcript text offline. Reconnect the source for playback.

CLI equivalents for a drive already scanned as Archive follow.

```sh
kehpt setup --library-only --search
kehpt setup --library-only --speech
kehpt library index-photos --drive Archive --batch-size 250
kehpt library transcribe Archive --language en --batch-size 10
```

Omit `--batch-size` for the whole drive. A forced transcription cannot be batched. For command-line tool selection set `ORT_DYLIB_PATH`, `KEHPT_WHISPER`, `KEHPT_FFMPEG` or `KEHPT_FFPROBE` to absolute file paths. See [dependencies](#format-and-model-dependencies).

### Measure library search and speech

Use a dedicated deep-scanned drive with permission to evaluate the material. Keep the labels private and outside the indexed folder. Use `kehpt library find --drive Trial` to look up IDs and label all relevant results before checking the ranking. Prepare semantic indexes or speech transcripts first if you want to test those features. The evaluator reads the existing catalogue in a single snapshot, even if the drive is disconnected.

Save a UTF-8 JSON file such as `trial.json`. Replace the example drive and IDs with your own. Omit sections you do not need.

```json
{
  "drive": "Trial",
  "queries": [
    {"query": "ceremony", "relevant": [12, 16]},
    {"query": "couple under a red umbrella", "semantic": true, "relevant": [16]},
    {"similar": 12, "relevant": [16, 18]}
  ],
  "transcripts": [
    {"asset": 37, "text": "We will meet at the station"}
  ],
  "people": true
}
```

```sh
kehpt library evaluate trial.json --k 5
```

- **Search** runs the regular library search restricted to the selected drive. Set `semantic` for CLIP or use `similar` for an example photo. Exclude the example itself from the relevant IDs. At a cutoff of five, precision counts hits divided by five, even when fewer items return. Recall counts hits divided by all labelled positives. Reciprocal rank is one divided by the first hit position, or zero if none was found. Each query has equal weight in the averages.
- **Speech** compares the current stored Whisper output with the reference. Word error rate is total word insertions, deletions and substitutions divided by total reference words. It can exceed 100%. The comparison lowercases words and splits at non-alphanumeric characters. This is unsuitable for languages without clear word boundaries. Use short clips.
- **People** is opt-in. Confirm at least two people, including someone present in different photos. For each labelled face with a match in another photo, Kehpt ranks confirmed faces on other photos using the People view’s crop distance. The report shows the fraction with a matching label first and within the top K. Unlabelled faces are excluded. This measures ranking on confirmed crops and cannot measure missed detections or identity verification.

The report omits queries, paths, names and transcript text. Keep it private. The optional `corpus_sha256` field accepts the checksum from a previous report. This rejects changes in the last deep scan’s asset IDs or file hashes. Keep labels, indexes, model versions and the reference file fixed for comparisons. Changes on disk require a fresh scan. Use at most 500 cases and a 2 MiB reference file. The People check counts as one case and supports up to 5,000 labelled faces.

### Browse cloud storage

**Online, optional.** Kehpt can read one account through a separately installed [rclone](https://rclone.org/install/) executable on your PATH. Use a trusted remote with the narrowest read permissions your provider offers. Configure it in rclone. Keep credentials out of Kehpt, filenames and commands.

1. Run `rclone config` to connect your storage. Give the remote a simple name such as `Studio`. Check the name with `rclone listremotes`. It must work without interactive prompts.
2. In **Library → Cloud storage**, enter `Studio` without the trailing colon. Choose **Browse cloud storage**. The command-line equivalent is `kehpt library cloud Studio`.
3. Open a folder, search its filenames and select a supported photo or media file. Use **Up** to return or **Refresh** after files change. End the session in Kehpt when finished.

The session lists one folder at a time in memory. Kehpt does not add it to your local catalogue, save a copy of the media, upload changes or store credentials. Rclone manages its own configuration and may refresh account tokens. Folder listings, previews and playback use network data. Each image preview reads the whole JPEG, PNG or WebP, up to 24 MiB. Browser-supported audio and video use requests of up to 4 MiB each. Playback or provider buffering may transfer an entire file. Some providers do not support seeking efficiently.

The browser handles up to 20,000 entries and 8 MiB of listing data per folder. Duplicate names block a listing. Unsupported path components are hidden. Remote names must start with a letter or digit and use 2–128 ASCII letters, digits, spaces, dots, underscores or hyphens. Tests cover an isolated alias and a local WebDAV server. Check performance and account access on your provider before relying on it.

### Browse a drive by place

In **Library**, choose a folder and enable **Include locations on the offline map** before scanning. Choose **Browse Library → Places** and select a numbered group to narrow the results. **Choose an area** lists the group centres when pins overlap. Use **Zoom out** to go back one level. A text search narrows both the pins and the grid. Open **Media details** under a file for coordinates and available camera or stream information.

```sh
kehpt library scan /Volumes/Trip --name Trip --depth deep --places
kehpt library find --place world
kehpt library browse
```

Light and deep photo scans read EXIF camera, capture time, lens, ISO, aperture, shutter speed and focal length when available. Deep scans can also use FFprobe on PATH to read codec, bitrate, frame rate, timecode and signed decimal QuickTime location tags. Set a light or deep scan when using Places. Previously indexed drives need one rescan to collect the new details.

Kehpt reads Canon CR3 camera and exposure directories, the embedded JPEG metadata in Fujifilm RAF, and TIFF-based headers in Olympus ORF and Panasonic RW2. Files from different models vary. Run **Cull** again to update a shoot or repeat a **Light** or **Deep** scan to fill in missing library camera names. Existing previews stay cached on an unchanged drive. GPS indexing remains opt-in.

For Sigma X3F photos, Kehpt can read the camera model, lens ID, time, ISO, nominal aperture, shutter speed and focal length from plain version 2 property lists. The timestamp displays in UTC. A lens ID is the number recorded by the camera. Run another light or deep scan to fill in missing camera details on older library entries, or run a full cull to refresh a shoot. Some X3F variants omit these properties or use a different layout.

GPS indexing is off by default. Enabling it stores precise coordinates in the local catalogue. Anyone with access to the catalogue can read them. Scanning the same named drive again with GPS off removes its entries from Places, including missing files. Existing backups and browser history can retain earlier locations. The map uses bundled Natural Earth outlines and has no street-level tiles or network requests. Original files and verified copies may contain location metadata.

### Make proofs searchable

Open a frame in **Review → Proof keywords**. Enter up to 32 comma-separated terms and choose **Save keywords**. Clear the field and save to remove them. Keywords stay in the project unless you enable **Share proof keywords with clients** when creating the gallery.

```sh
kehpt gallery SHOOT Proofs --share-keywords
```

This includes the entered terms in the gallery HTML and manifest. Check the wording before sharing. Library tags, source filenames and GPS fields are excluded. A client can search by photo number, combine words and filter the results to favourites. **Save list** returns all selected frames, including those hidden by a filter. Existing galleries are snapshots. Create a new one to change the published words.

### Collect print and digital requests

**Optional.** Copy [the sample price list](examples/prices.json) and replace the example prices and products with your own. In **Deliver → Proof gallery → Print and digital requests**, choose the JSON file. Check the amounts and currency in **Preview proof gallery** before sharing. Omit the list for a normal favourites gallery.

Clients mark favourites and choose **Request prints & files**. They can select one digital copy of each digital product per photo and up to 99 prints of each size. **Save request** downloads a JSON file to send back to the photographer. Quantities stay in memory only until the page closes. The file contains item choices, the gallery ID, currency and subtotal. It includes no address or billing details.

Choose **Check returned request** with the original shoot open. Save a new quote outside the shoot. Kehpt checks the private gallery record, recalculates the subtotal at the issued prices and verifies each original by SHA-256. Each request can contain up to 1,000 product lines. A quote does not authenticate the client or confirm payment. Check the order with the client and handle tax, shipping, payment and printing separately.

```sh
kehpt gallery SHOOT Proofs --price-list prices.json --saved-edits
kehpt quote SHOOT order-request.json quote.json
```

For an approved digital delivery, choose the **quote** as the favourites file or run `kehpt develop SHOOT Delivery --favourites quote.json --saved-edits`. Only photos requested as digital files are included. A print-only quote will stop the export. Each eligible photo renders once. Repeat your chosen grade and delivery options. Product names and print sizes do not set the JPEG dimensions or crop.

Use 1–12 products with unique codes, a name, `kind` of `print` or `digital` and a whole number of `cents` from 1 to 1,000,000. For example, 1850 means 18.50. Supported two-decimal currencies are USD, EUR, AUD, GBP, CAD, NZD, CHF, SGD, ZAR and INR.

### Group photos by person

In **Library**, scan a named drive at light or deep depth. Choose **Search, video & faces → Find faces in previews** with that drive name, then **Browse Library → People**. You can do this with the drive unplugged. A deep scan gives the detector a larger image and enables the optional proof filter.

1. Select a face and choose **Find similar** to sort crops by visual resemblance. Use **Full frame** to check context.
2. Tick matching faces, enter a distinct name and choose **Save name**. Reuse a name to add photos to that group. Use **Remove name** to correct a mistake.
3. Open a name and choose **Browse this group’s photos** to search, tag or add the photos to an album.

```sh
kehpt library faces --drive Trip
kehpt library browse
kehpt library find --person "Sam"
```

The local Haar detector can miss small or turned faces and include non-faces. A perceptual hash sorts similar crops. Kehpt never assigns an identity automatically. Only include people you have permission to index. The catalogue stores crop positions, hashes and names. It discards assignments when a rescan changes the preview or file fingerprint. Run face detection again after changing scan depth. To remove a drive’s face index and all its assignments, use `kehpt library faces --drive Trip --clear`. This keeps the library previews and original photos. Previous backups and browser history may retain private information.

### Let clients filter by face

Choose **Share face filters from People** for a gallery or run `kehpt gallery SHOOT Proofs --face-search`. Kehpt matches original SHA-256 hashes to confirmed groups in the deep-scanned library, including matching copies on other drives. If you use a custom catalogue, set `KEHPT_CATALOG` to its directory. No extra model or client upload is required.

A client selects a portrait to filter the proofs and chooses **All** to remove that filter. This works with text search and favourites. Anyone with the gallery can see which photos are linked, the face positions and gallery-specific group numbers. Treat these as sensitive. Private People names and similarity hashes stay out of the export. Check the gallery before sharing, especially when two people have the same name. The separate keyword option will share any names you type as proof keywords.

### Apply a camera ICC to RAW delivery

Open **Deliver**, choose JPEGs or a proof gallery and select **Choose camera ICC…**. Supply an RGB input-device profile for the camera model and lighting you used. Check a small proof before rendering the full set. The selection clears when you start the job or change shoot folders. Choose the same file again for the final delivery. Review previews and saved edits keep their usual colour pipeline.

```sh
kehpt gallery shoot proof --camera-icc daylight.icc
kehpt develop shoot delivery --camera-icc daylight.icc --auto-exposure
```

Kehpt checks that every selected file is RAW and has the same recorded camera model. It cannot determine whether your calibration matches that model. Use an ICC or ICM file up to 4 MiB with the RGB input-device class (`scnr`). Display profiles, Adobe DCP files, mixed models, missing models and JPEG or TIFF inputs are incompatible. Use a separate delivery for saved edits or `--match-edit`.

LibRaw supplies linear, white-balanced 16-bit camera RGB with automatic brightening disabled. Kehpt converts through the profile to sRGB before metering, applying adjustments or grading. The desktop decoder can estimate missing white balance. A standalone decoder without that fallback needs valid camera multipliers. The manifest records the profile’s SHA-256 digest and omits its path. Keep your profile with your project to reproduce the conversion.

### Import a Camera Raw preset

In **Develop**, choose **Import XMP preset**, select a UTF-8 XMP file up to 512 KiB and review the translated values and skipped fields. **Apply to preview** changes just the listed controls. Press **B** to compare, undo if needed and choose **Save edits** to keep the result.

The Rust editor and batch renderer honour [Lightroom panel switches](docs/LIGHTROOM.md#turn-adjustments-on-or-off). For example, `EnableDetail="False"` preserves the sharpening and noise reduction sliders with both groups off. Use the checkbox in either section to restore just that effect. Check the preview before applying a partial preset to a disabled group.

Kehpt approximates global exposure, contrast, saturation, vibrance, [Texture and Clarity](docs/LIGHTROOM.md#adjust-texture-and-clarity), [Dehaze](docs/LIGHTROOM.md#reduce-haze-or-add-mist), [noise reduction](docs/LIGHTROOM.md#reduce-noise), [sharpening](docs/LIGHTROOM.md#sharpen-edges), [calibration](docs/LIGHTROOM.md#adjust-colour-calibration), colour-mixer adjustments, grayscale, highlights, shadows, [whites and blacks](docs/LIGHTROOM.md#set-whites-and-blacks), [four tone curve regions and their boundaries](docs/LIGHTROOM.md#adjust-tone-curve-regions), master and channel point curves, [colour grading](docs/LIGHTROOM.md#grade-shadows-midtones-and-highlights), post-crop vignette and grain. It uses its own renderer. Camera profiles, white balance, crop and local masks do not transfer. Out-of-range adjustments can prevent import. Inspect the result on a representative photo before rendering a whole shoot.

```sh
kehpt inspect-preset autumn.xmp
kehpt develop SHOOT Autumn --preset autumn.xmp
kehpt develop SHOOT Soft --whites -35 --blacks 15
```

Use `--whites` and `--blacks` with integer values from −100 to +100. Zero leaves the corresponding end of the curve unchanged.

Use `--shadows` and `--highlights` for basic adjustments. Set the four regions with `--curve-shadows`, `--darks`, `--lights` and `--curve-highlights` (−100 to +100). The three boundaries must be increasing whole percentages from 1 to 99. They default to 25, 50 and 75.

```sh
kehpt develop SHOOT Portraits --shadows 15 --curve-shadows -8 --darks 20 \
  --shadow-split 18 --midtone-split 42 --highlight-split 70
```

For batch delivery, `--preset` starts with neutral defaults. Use it on its own without manual settings, automatic exposure, saved edits, a matched frame or a learned style. To refine a preset first, save it on one frame and use `--match-edit` with that frame’s ID instead.

### Adjust local contrast

Open **Presence** in the Rust editor. Use **Texture** for fine detail and **Clarity** for larger shapes. Raise **Dehaze** to reduce haze or lower it to add mist. All three accept whole numbers between −100 and +100. Check the full-size result before applying these settings to a batch.

```sh
kehpt develop SHOOT Landscape --texture 18 --clarity 12 --dehaze 15
kehpt develop SHOOT Soft --texture -15 --clarity -5 --dehaze -10
```

### Reduce noise

Check [Noise reduction](docs/LIGHTROOM.md#reduce-noise) at 1:1 in Develop. The same controls are available in the classic Rust editor and in batch exports. Each takes a whole number from 0 to 100. The two amounts default to zero. Colour reduction is inactive on monochrome versions.

```sh
kehpt develop SHOOT LowLight --noise-luma 25 --noise-luma-detail 50 --noise-luma-contrast 10 --noise-color 35 --noise-color-detail 50 --noise-color-smoothness 50
```

### Sharpen edges

Use [Sharpening](docs/LIGHTROOM.md#sharpen-edges) in Develop or the classic Rust editor. Sharpening defaults to off. Set Amount from 0 to 150, Radius from 0.5 to 3.0 pixels in tenths, and Detail and Masking from 0 to 100. Higher Masking protects low-contrast areas. Check the result at actual pixels before applying it across a shoot.

```sh
kehpt develop SHOOT Detail --sharpen 45 --sharpen-radius 1.2 --sharpen-detail 30 --sharpen-masking 50
```

### Adjust individual colours

Adjust [Calibration](docs/LIGHTROOM.md#adjust-colour-calibration) with `--calibration-tint` for shadows and `--calibration-red-hue`, `--calibration-red-sat` and their green and blue counterparts for primaries. Each takes an integer from −100 to +100 and defaults to zero. For example, `kehpt develop shoot summer --calibration-blue-hue -20 --calibration-blue-sat 12` moves the blue primary toward cyan and increases its saturation.

Use **Vibrance** for muted colours. Positive values reduce the effect near warm skin hues and on already vivid colours. **Saturation** adjusts the whole image. To target one range, open **Colour mixer**, pick a swatch and adjust **Hue**, **Saturation** and **Luminance**. Changes blend into neighbouring hues. **Reset selected colour** leaves all other bands alone.

Kehpt adapts LightCraft’s eight-band mixer and vibrance to an sRGB workflow. It applies the mixer after global saturation and before vibrance. Review highly saturated colours in a full-size JPEG. Saving nonzero mixer settings requires a build with these controls when reopening the edit. For batch work, use a saved look, an XMP preset, or a vibrance value from −100 to 100.

```sh
kehpt develop SHOOT Muted --vibrance -20
```

### Grade a photo

In the [native inspector](docs/LIGHTROOM.md#grade-shadows-midtones-and-highlights) use the four colour wheels. The Rust review editor has the same values under **Colour grading**. On the command line choose `shadow`, `midtone`, `highlight` or `global` with a `hue` (0–360), `sat` (0–100) or `lum` (−100 to +100) suffix. Balance ranges from −100 to +100. Blending ranges from 0 to 100 and defaults to 50.

```sh
kehpt develop SHOOT Split --grade-shadow-hue 225 --grade-shadow-sat 18 \
  --grade-highlight-hue 30 --grade-highlight-sat 16 --grade-blending 75
kehpt develop SHOOT Sepia --look mono --grade-global-hue 35 --grade-global-sat 22
```

### Convert to black and white

In Review, choose **Monochrome** under **Look**, then open **B&W mix**. Each slider changes the brightness of that colour in the monochrome output. Switch back to colour to return to the colour mixer. In the [native workspace](docs/LIGHTROOM.md#mix-black-and-white), select **B&W** in Develop.

```sh
kehpt develop SHOOT Silver --look mono --bw-blue -40 --bw-orange 20
```

The eight `--bw-` options are `red`, `orange`, `yellow`, `green`, `aqua`, `blue`, `purple` and `magenta`. They accept integers from −100 to +100 and require `--look mono`. Kehpt uses the hue after exposure and point curves, then blends the two neighbouring bands. A zero mix preserves the original monochrome conversion.

### Edit point curves

Open **Point curves** in **Develop**. Select RGB for the master curve or work on Red, Green or Blue separately. Drag a point or enter **Input** and **Output** values from 0 to 255. Add a point to control a narrower tonal range. You can undo changes or reset one channel. Choose **Save edits** to keep your changes. The source file stays untouched.

Each curve accepts 2–256 points in increasing input order. Kehpt applies the master first and then the individual channels. Importing a preset replaces only the curves it contains. Older versions of Kehpt cannot read saved settings that include point curves.

### Learn a colour style from examples

In **Deliver**, add each original and the finished version of the same photo as a pair. Use matching crops with detail in each colour channel. Save to a new JSON file and select it with **Choose learned style**. Keep a few examples aside to check how well the style transfers before delivering the rest.

```sh
kehpt learn-style studio.json --adaptive --pair window.jpg window-edit.jpg --pair flash.jpg flash-edit.jpg
kehpt gallery SHOOT Proofs --style studio.json
kehpt develop SHOOT Delivery --style studio.json
```

Adaptive styles use 2–64 pairs. Kehpt gives more weight to examples with similar shadow, midtone and highlight levels in each channel. Unfamiliar lighting falls back towards the median curves. Turn adaptation off or omit `--adaptive` to learn one set of curves from one or more pairs. Both modes learn global colour and tone, without copying crops, masks or local retouching. Profiles contain curves and numerical summaries. Source paths and pixels stay out of the file. Keep the profile to repeat a delivery. The manifest records its SHA-256.

### Measure a learned style on held-out photos

In **Deliver**, choose the learned style, then open **Test this style on other photos**. Add original and finished pairs that you left out of training and select **Measure colour error**. Use a range of cameras and lighting. Each finished photo needs the original’s crop, orientation and dimensions. Kehpt rejects dimension changes. It cannot detect a shift, crop or local retouch at the same dimensions.

```sh
kehpt evaluate-style studio.json --pair shade.jpg shade-edit.jpg --pair dusk.jpg dusk-edit.jpg
```

A smaller CIEDE2000 value means the sampled colours are closer to your reference. Compare **Style** with **Original**. For adaptive profiles, compare it with **Global only** to check whether weighting by scene tones helped. Inspect the pair with the highest mean error. Keep a style only if you like the results on actual photos.

Kehpt resolves the style from the full original and samples matching pixel centres on a grid of up to 256 × 256 points. It evaluates the sRGB render before JPEG compression using a D65 white point. Each pair contributes equally to the overall mean. The command reports each pair by number with a sample count, mean errors and the styled result’s 95th percentile. It includes the profile SHA-256 and omits filenames and pixels. The measurement cannot establish display calibration, subject quality or artistic preference.

### Adjust part of a photo with local masks

Open **Local masks** in **Develop**. Choose **+ Linear**, click where the effect should be strongest, then click where it should end. For a sky, place the first point above the horizon and the second near it. Choose **+ Radial** and click the centre and outer edge to adjust a circular area. Press **Esc** to cancel placement.

Choose **+ Subject** for a guided mask. Click inside the subject, then on the background you want to exclude. Kehpt shows the mask immediately. Check the white area and use **Paint** and **Erase** to refine it. **Invert** switches the adjustment to the background. **Reposition** lets you choose both points again.

Try **Refine edges** to recover thin strands and small gaps along a contrasting boundary. Compare the mask with the option on and off. Kehpt estimates the two colours near the edge and adjusts partially covered pixels. Existing subject masks keep their original rendering until you enable refinement.

For a plain studio wall, choose **Solid background** on a subject mask. Place the second point well inside the background. Kehpt averages a small patch there and excludes similar colours everywhere, including gaps between strands. Increase **Tolerance** for uneven lighting or lower it if clothing starts disappearing. This slider also controls the feathering of brush corrections. Use **Show mask** to check the result. If the mask is empty, move the first point to a more contrasting part of the subject. Choose **Invert** to adjust the wall. Use **Studio backdrop** separately to replace a connected area with a new colour.

**Solid background** and **Refine edges** switch each other off. For a multicolour scene, start with **Refine edges**. If the mask picks up checks or stripes, enable **Patterned background** under **Refine edges**. Place the background point where several repeating colours meet, away from the subject. Kehpt samples up to four common colours near that point. Check hair, patterned clothing and other areas that share those colours with the background. Compare with the option off, especially on smooth textures and small previews. Use **Show mask** and inspect the full-size JPEG before delivery. Turning off **Refine edges** also turns off pattern sampling.

This tool uses local colour differences and edges on the repaired photo after backdrop replacement. It works best with a distinct subject against a contrasting background. Similar colours, fine hair or busy scenes can confuse it. A nearly uniform frame may produce an empty mask. Check your full-resolution result since the mask is recalculated for delivery.

Choose **+ Brush** and drag on the photo to paint a new mask. A click adds one spot. Use **Paint** or **Erase** on an existing mask to refine its edges, including on inverted gradients. **Brush radius** sets the size for the next stroke as a percentage of the shorter edge. Press **Esc** to cancel a stroke or leave brush mode. Undo and redo work one stroke at a time.

Each frame supports up to eight masks with a combined limit of 96 strokes and 1,200 sampled points. The editor shows the remaining points while painting. If a stroke needs more than the available points, Kehpt discards that stroke.

Each new mask starts at −0.5 EV. Adjust **Exposure** and **Saturation**, or reduce **Feather** to narrow the transition. **Invert** swaps the affected and protected areas. **Show mask** displays the selected area in white over black. Use **Show result** to see the photo again. Use the list to select a mask. **Reposition** changes the two markers and leaves painted refinements where you drew them.

Save the edits on this frame. Kehpt applies the masks after repairs and backdrop replacement, before global colour and tone. **Apply saved edits** includes them in delivery and proofs. Editor hand-off of rendered JPEGs includes them too. Copying a look and matching repairs skip masks. The black-and-white mask stays out of exports. Older builds can fail to read brush and subject masks or discard them if you save the photo again. Keep a backup before opening an edited project in an older version.

### Automatic subject masks on main

This experimental local tool makes a mask for exposure and saturation. It can select multiple foreground objects. Check hair, clothing and background details before delivery. Back up a project before opening it in an earlier version, which may reject or discard the new mask format.

1. Before starting a review session, open **Review → Automatic masks** in Desktop. Choose a trusted ONNX Runtime shared library for your platform supporting API 20. The selection lasts for this desktop session. The library picker is shared with local search.
2. Download **BiRefNet Lite** for automatic selection (192 MB), **ViTMatte** for edge refinement (104 MB), or both. Only the chosen downloads contact Hugging Face. Check the [BiRefNet conversion](https://huggingface.co/studioludens/birefnet-lite-512/tree/962e67969ec6acec9c19fab76acee4f5e22e990c) and [ViTMatte conversion](https://huggingface.co/Xenova/vitmatte-small-composition-1k/tree/6bc1297f6140f055a227b6d2cfe8c093281f35d2) and their upstream terms before commercial use. Weights and ONNX Runtime are separate from the app.
3. In **Develop → Local masks**, choose **Select subject automatically**. Inspect the white selection, use **Paint** and **Erase** to correct it, then choose **Show result** and adjust exposure or saturation. Automatic selections start at zero exposure change. **Invert** targets the background.
4. For softer edges, choose **Refine fine edges** on a subject or brush mask. Mark enough foreground and background for the refiner to recognise both. The refiner combines the current selection and corrections into one opacity map and preserves your adjustment values. Use **Undo** to recover the original strokes and markers before saving. **Brush feather** affects brush corrections.
5. **Save edits** stores the mask with this frame. Reopening, rendering a full-size JPEG and creating a proof gallery from saved edits work offline without either model. Recreate the selection if subsequent repairs or a background replacement change the outline.

For CLI setup, install curl and set `ORT_DYLIB_PATH` to an absolute path to the trusted shared library before opening Review. Either flag works independently.

```sh
kehpt setup --subject --matting
kehpt review SHOOT
```

Kehpt checks each download against a pinned SHA-256 digest. Selection and refinement run on the CPU in separate short-lived processes with a 45-second timeout per step. The longest edge of the saved mask is 512 pixels. Large prints may reveal missed detail. See the [sample checks](docs/release-checklist.md#automatic-mask-checks-on-main).

### Replace a plain studio background

In **Develop**, open **Studio backdrop**. Choose a replacement colour, select **Pick background**, then click a plain area in the photo. Adjust **Tolerance** to include more or fewer similar colours in the connected area. Reduce **Opacity** to retain some of the original texture and shadows.

Use **Show mask** to check the selection. White shows full replacement, grey shows partial coverage and black protects the original. Choose **Show result** to return to the photo. **Resample** moves the starting point. **Clear** removes the replacement. Each change supports undo. Save the edit for this frame and use **Apply saved edits** for proofing or delivery. Copying a look or matching burst repairs leaves the backdrop behind.

Kehpt samples the repaired photo before applying global colour adjustments. The mask is recalculated at each output resolution. Inspect a full-size JPEG around hair, shadows and clothing before delivery. Similar colours that touch can merge. This tool works best on a plain backdrop with strong subject contrast. It cannot identify a person or replace a complex scene. The mask view is only for inspection and never appears in exports.

### Remove a spot or small distraction

In **Develop**, expand **Spot repair**. Choose **Heal** to match the colour at the edge of the repair or **Clone** to copy the sample as it is. Set radius as a percentage of the shorter image edge and adjust opacity.

1. Choose **Pick source** and click a clean area with similar texture on the edited preview. A dashed ring marks your sample. Keep the ring inside the photo to avoid clipping the patch.
2. Click the blemish or distraction. Press **Esc** to cancel before placing a repair. Repeat for additional spots, up to 96 per frame.
3. Compare with the original, undo or clear repairs, then **Save edits**. Check the JPEG at full resolution. The editor uses a smaller preview.

Repairs are stored in the project with that frame’s edits. Use **Apply saved edits** for JPEG delivery or proofs. Copy, paste and `--match-edit` transfer only global adjustments. They skip the sample and destination coordinates. An older app may discard repairs if you save the same frame again.

### Match repairs across a burst

**Experimental.** For a short sequence with small movements, save repairs on one frame and note the frame ID under **Spot repair**. Make sure every frame you want to deliver is a keeper. In **Deliver**, enable **Apply saved edits** and **Match repairs within a burst**. Enter the reference ID. Render a test gallery first. Select the option again for final delivery.

```sh
kehpt gallery SHOOT Check --saved-edits --track-repairs 12
kehpt develop SHOOT Delivery --saved-edits --track-repairs 12
```

Kehpt compares the texture around both the sample and the destination in unedited frames from the same burst. Matching requires a small translation, distinct texture in both patches and similar movement at both ends. Low contrast, repeated patterns, edges, different dimensions or a large shift can prevent a match. A match can still land in the wrong place. Inspect each JPEG before sharing.

The matched and skipped totals count attempted repairs. Frames outside the burst and frames with their own saved edits are left out of both totals. Delivery manifests list matched positions. Proof galleries leave them private. Matching changes only the export. It never writes the inferred positions into another frame’s project edits.

### Adjust a sequence

In **Develop**, choose **Auto exposure** to set the exposure slider from the unedited original. Kehpt meters a sample of the photo, aims for middle grey and limits brightening when a colour channel approaches clipping. Corrections stay within two stops. Review silhouettes, snow and other intentionally dark or bright scenes by eye.

Choose **Copy edits**, move to another frame in the filmstrip and choose **Paste look** to preserve its exposure or **Paste all** to replace it. The copied settings stay in memory for the current review session. Undo or redo the change and choose **Save edits** to keep it. Save any changes you want to keep before leaving a frame.

In **Deliver**, enable **Apply saved edits** and **Auto exposure** to meter only photos without saved edits. With saved edits off, auto exposure meters every eligible photo. The command line accepts `--auto-exposure` with either `develop` or `gallery`. It cannot be combined with `--exposure` or `--match-edit`. Each delivered JPEG's adjustments appear in the delivery manifest.

### Preview and deliver a colour grade

Choose a 3D LUT in **Library** before starting the browser. Toggle **Preview LUT** on cached stills, including offline photos. The cache stays unchanged. Cached RAW previews may differ from a full decode. To apply the same look to a proof or final JPEG, choose the file and strength separately in **Deliver**. Verified original copies bypass all edits.

```sh
kehpt library browse --lut dusk.cube --lut-strength 70
kehpt gallery SHOOT Proofs --saved-edits --auto-exposure --lut dusk.cube --lut-strength 70
kehpt develop SHOOT Delivery --saved-edits --auto-exposure --lut dusk.cube --lut-strength 70
```

Use a UTF-8 RGB `.cube` file designed for sRGB, up to 16 MiB, with 2–65 samples per axis. Kehpt supports `DOMAIN_MIN` and `DOMAIN_MAX`, trilinear interpolation and 0–100% blending after other adjustments. The default is 100%. Log conversion and 1D shaper tables are unsupported. Each run reads the file once. Delivery and proof manifests record its SHA-256 and strength. Keep the LUT and repeat the delivery options when rendering favourites.

### Work with video

**Find clips offline.** Deep scan the drive, keep it connected and choose **Index video frames** in Library. Kehpt selects a representative frame from the first 30 frames of each supported clip. Disconnect the drive and use **Find similar** on the cached image. This compares one frame per clip with other cached images. To include those frames in optional local text-to-image search, run `library index-photos` after indexing the videos.

**Preview other codecs.** If a local clip won’t play directly, choose **Preview with FFmpeg**. Use the player to scrub within a 20-second section. Select **Previous**, **Next** or enter a start time in whole seconds and choose **Preview**. Enable **Play through** to prepare the next section while you watch and advance automatically. There may be a brief pause at the join, especially on slower machines. The preview uses the first video and audio tracks. Your browser needs H.264 and AAC support. The original stays untouched.

Kehpt prepares one section at a time in memory, up to 960 × 540 and 30 fps. Close the player to discard it. A conversion already in progress can take a moment to finish. This preview has no LUT and requires an available local drive and a known clip duration.

**Review AVCHD and tape captures.** Scan a folder containing individual AVCHD (`.mts`, `.m2ts`), Digital Video (`.dv`) or MPEG transport stream (`.m2t`) files in Library, then select **Preview with FFmpeg**. Use **Deliver → Video** to create an MP4. Each camera segment stays separate. Playlists and automatic joining of spanned recordings are unsupported.

Deep scans show field order and display aspect ratio when available. A 720 × 576 capture can display as 16:9. New video thumbnails use the display shape. Existing cached thumbnails keep their previous shape. For DV streams without a field order tag, Kehpt checks the interlacing flags on decoded frames. For streams tagged as interlaced, Kehpt uses FFmpeg’s `bwdif` filter to deinterlace marked frames before thumbnail extraction, preview, stabilisation or export, keeping the source frame rate. The MP4 manifest records the source codec and whether deinterlacing was enabled. Incorrect or missing field tags can leave combing visible. Check fast movement before sharing.

**Check a look.** Choose a 3D LUT before opening the library, enable **Preview LUT** and play a browser-compatible SDR clip. A graded view appears under the player. Play, pause and seek in the original. The comparison uses the browser’s video decoder, scales the longer edge to at most 512 pixels and may drop preview frames on slower machines. The original stays unchanged.

**Export a review copy.** In Deliver, choose **Video**, select a clip and choose a new output folder. You can drop a clip into the window to see its dimensions, codec, duration and a source frame before stabilisation or colour adjustments. Optionally select a LUT and choose **Image motion** (**Stabilise motion** in RC 5). The stabiliser analyses frame movement, then smooths it and crops the image. Inspect fast pans, rolling shutter and frame edges.

```sh
kehpt library index-videos Trip
kehpt library browse --lut dusk.cube --lut-strength 70
kehpt video "Handheld take.mov" Review --stabilize --lut dusk.cube --lut-strength 70
```

Video indexing, converted previews and export require FFmpeg and FFprobe on PATH. Install a build with libx264 and AAC for MP4 output, libvidstab for image-based stabilisation and the lut3d filter for grading. Kehpt invokes your local executables. It does not bundle these codecs. Supported input containers include MP4, MOV, WebM, AVI, MKV, MXF, DV, M2T, MTS, M2TS and MPEG when the decoder is available. Use standard dynamic range footage. Files tagged PQ or HLG are rejected.

The new folder contains `video.mp4` and a manifest with the source and output checksums. The export keeps the first video stream and, when present, the first audio stream as AAC. It omits subtitles, chapters and additional tracks. The browser and renderer interpolate the same 65-sample-per-axis display LUT. Decoder colour conversion and compression can change the final appearance. Keep your original for mastering.

#### Gyro roll on main

For a short SDR clip with a matching [Gyroflow GCSV log](https://github.com/gyroflow/gyroflow-docs/blob/main/docs/logging/gcsv.md), choose **☰ → More tools → Proofs, Film and Batch Delivery**, then **Video → Gyroflow**. Select the clip before choosing the log. Roll correction is the default. To smooth motion on all three axes, see [Correct pitch and yaw](#correct-pitch-and-yaw). Choose one timing method.

- **Match timing from clip movement** searches for a single offset between 0 and 2,000 ms. The logger must start at or before the clip. Use footage with distinctive roll near the beginning. The first 181 frames must contain at least one second of video and at least 25 frames. Low contrast, steady shots, repeating motion and moving subjects can make a match unreliable. If the match is unclear, export stops. Switch off matching to set timing yourself.
- **Match clock drift** is an extra option under automatic timing. Use it when a correction looks right at the start but slips later. It compares movement at the beginning, middle and end to estimate a steady difference between the camera and sensor clocks. The first and last frames must span at least 12 seconds. Use footage with distinctive roll in all three sections. An unclear match or inconsistent timing stops the export. Split clips with a timing jump or use a verified manual setting.
- **Manual timing** is the default. Set **First frame after log start** to the elapsed milliseconds between the first sensor reading and the first video frame. Use zero for simultaneous starts. For a logger that started an eighth of a second early, enter 125. Leave **Drift by last frame** at zero unless you know how much the clocks diverge. If the offset grows from 125 ms to 165 ms, enter 40. If it falls to 85 ms, enter −40.

```sh
kehpt video Take.mov AutoReview --gyro Take.gcsv --gyro-auto-sync
kehpt video Take.mov DriftReview --gyro Take.gcsv --gyro-auto-sync --gyro-auto-drift
kehpt video Take.mov ManualReview --gyro Take.gcsv --gyro-offset-ms 125 --gyro-drift-ms -40
```

This experiment uses the orientation and scale fields in GCSV 1.0–1.3 to smooth brief roll movements. It applies one fixed crop across the clip. It needs FFmpeg 6.1 or later with sendcmd and rotate. Use a square-pixel clip that starts on the first video frame, without a display rotation tag. Keep the log under 32 MiB and one million samples, with at most 50 ms between samples. The log must cover all 3–12,000 frames. The timing check uses FFprobe and can time out on large files.

Check that the logger was rigidly mounted and the axes and offset are correct. A wrong offset can make movement worse. Kehpt checks frame times, records the log checksum and crop in the manifest and leaves the log out of the review folder. Choose **Image motion** instead for clips without a synced log. Check the reported offset and drift and watch the whole review copy. The drift limit is 5 ms per second and 1,000 ms in total. Kehpt uses actual frame timestamps, including variable-rate video. The manifest records the drift in milliseconds and parts per million, each matched section’s correlation and the lowest correlation. This experimental correction assumes a constant difference in clock rates. For a calibrated lens, see [Use a Gyroflow lens profile](#use-a-gyroflow-lens-profile). Horizon lock, creating calibration profiles and rolling-shutter correction remain open.

#### Correct pitch and yaw

In RC 12 you can smooth brief vertical and horizontal camera rotations as well as roll. Use rectilinear footage shot at a fixed zoom with a rigidly attached sensor and a known field of view. Changing zoom, electronic stabilisation and uncorrected lens distortion can cause the image to swim. For footage with barrel, pincushion or fisheye distortion, choose a [matching lens profile](#use-a-gyroflow-lens-profile).

1. Choose **Deliver → Video → Gyroflow**, select the matching GCSV log and enable **Also correct pitch and yaw**.
2. Choose **Field of view** and enter the **Horizontal field of view** of the recorded image in degrees, between 15 and 120. Account for the video crop. Use the horizontal angle, even for portrait footage. A diagonal angle or focal length in millimetres will give the wrong correction. Leave this option off if the angle is unknown.
3. Set timing as above. Automatic matching still uses roll. If the clip only pans or tilts, enter a measured offset. Changing the clip or log clears the field of view and returns to roll only.
4. Choose **Render video**. Review the fixed crop and final field of view in the result, then check the whole clip. Kehpt stops if the crop would remove more than 25% of either dimension. Check the log orientation, timing and lens setting if this happens.

```sh
kehpt video Take.mov Review --gyro Take.gcsv --gyro-offset-ms 125 --gyro-hfov 83.5
```

This experimental mode requires FFmpeg 6.1 or later. Try a short clip first. For up to 512 frames (about 17 seconds at 30 fps), Kehpt checks whether FFmpeg can apply a perspective transform. This works with a measured field of view or a lens profile. Kehpt lowers the frame limit for clips smaller than 65,536 pixels per frame, where parsing motion instructions can take longer than processing the image. Longer clips and installations that fail the check use the `v360` and `sendcmd` filters. High-resolution footage can take longer to process.

Both paths sample the camera movement at each frame’s presentation time and use one fixed crop to keep all four corners inside the image. Look for `gyro.renderer` in `manifest.json` to see which filter ran. The manifest also records the input and output angles, peak corrections and crop. This corrects rotation. It cannot undo translation, parallax or motion blur.

#### Use a Gyroflow lens profile

If your action camera records curved lines near the edges, use a matching [Gyroflow lens profile](https://github.com/gyroflow/lens_profiles) to straighten the image before three-axis stabilisation. Start with a short clip and check that straight lines stay straight near the edges. Processing high-resolution clips can be slow.

1. Open **☰ → More tools → Proofs, Film and Batch Delivery → Video → Gyroflow**. Select the clip and its GCSV log. Enable **Also correct pitch and yaw**.
2. Choose **Lens profile → Choose profile…** and open the local JSON file for that camera, lens and recording mode. Kehpt checks dimensions. Check the lens, digital crop, zoom setting and camera mode yourself. Two modes can have the same resolution and different fields of view.
3. Set the log timing and choose **Render video**. Kehpt calculates the widest supported rectilinear view that fits the calibrated image, between 15° and 120° horizontally. It then applies one fixed stabilisation crop to the whole clip.
4. Check the reported lens model and compare the horizontal angles before and after stabilisation in the result. The 25% crop limit applies to stabilisation. Straightening the lens can remove additional content, particularly at the corners. Choosing a different clip or sensor log clears the profile selection.

```sh
kehpt video Take.mp4 Review --gyro Take.gcsv --gyro-offset-ms 125 --gyro-lens Lens.json
```

Use either `--gyro-lens` or `--gyro-hfov`. The profile determines which correction Kehpt applies. Four coefficients can mean different things in the two models, so keep the original model setting.

| Profile | Supported correction |
| --- | --- |
| OpenCV Fisheye | Four coefficients for a wide-angle fisheye projection. |
| OpenCV Standard | Four or five coefficients for radial and tangential distortion. Eight add a rational radial correction. Twelve also correct thin-prism distortion. |

Current Gyroflow JSON places the camera matrix and coefficients in `fisheye_params` for both models. Kehpt reads `distortion_model` as `opencv_standard` or `opencv_fisheye`. With an omitted or null model, Kehpt assumes fisheye unless the legacy `use_opencv_standard` flag selects `calib_params`. Conflicting flags stop the export. The command result reports the selected model in `gyro_lens_model`.

Use an exact resolution match and a three-by-three camera matrix without skew. Kehpt uses the optical centre recorded in that matrix. Tilted sensors with 14 coefficients, digital lens effects, SuperView, stretching, asymmetry flags, crops and interpolation are unsupported. Readout timing in a lens file does not enable rolling-shutter correction. Kehpt narrows the view when necessary to keep the lens mapping inside the frame. If no safe view remains at 15°, check the recording mode and calibration.

Use a local, regular profile file up to 1 MiB. Kehpt checks its contents again before publishing. The manifest records the profile checksum, dimensions and model. Profile names, author details, paths and calibration maps stay out of the delivery folder. This mode also requires the FFmpeg `movie`, `scale` and `remap` filters and PGM support.

## Move a shoot or reconnect a drive

Keep a separate backup of your originals and hidden project files. Close other sessions before starting. This workflow reconnects a complete tree on the same operating system. To find [renamed photos within a shoot](ROADMAP.md#reconnect-renamed-originals), use **Find Matches** instead.

On main, **Check New Location** for shoots and **Check Drive** for Library drives show progress as Kehpt reads the originals. **Stop** ends the check after the current file and leaves the database unchanged. Review the number of files verified, the recorded location and the new location. For a Library drive, review how many files were already missing at the last scan. **Reconnect** appears after a successful check. Changing the drive name or destination clears the review.

When you reconnect, Kehpt verifies the files again before saving a backup and updating the links. If the locations, verified files or count of missing assets have changed, check the new location again. Keep the drive connected until the backup path appears.

For the CLI examples on main, replace `TOKEN` with the `planToken` printed by the preceding dry run. Existing scripts can omit `--expect TOKEN` to run a fresh verification and reconnect in one step without comparing to a previous check.

**Shoot.** In **Reconnect → Shoot**, select the **Original location**. Use **Verify originals** before moving it. For older projects this records checksums for files without prior evidence. First check those files against a trusted backup. The first checksum cannot tell whether an earlier replacement occurred. New culls record SHA-256 automatically. Keep the original folder until the new copy has been tested.

After copying the whole folder, select **New location** and choose **Check new location**. If the check succeeds, choose **Reconnect**. The CLI equivalents are below. The guided workflow offers the same checks for shoots.

```sh
kehpt verify OLD_SHOOT
# Copy the complete shoot to NEW_SHOOT, including .kehpt.db and hidden files.
kehpt relink NEW_SHOOT --dry-run
kehpt relink NEW_SHOOT --expect TOKEN
kehpt status NEW_SHOOT
```

Kehpt verifies each original against its recorded checksum or saved edit digest, rebuilds previews and updates paths together. It keeps photo IDs, manual decisions, edits and proof selections. If the original folder was already moved and a checksum is missing, restore a trusted copy to the original path and verify it there first.

**Library drive.** Run a deep scan before moving the drive. In **Reconnect → Library drive**, enter its existing name and the folder that now holds the originals. Choose **Check Drive** and reconnect it. A [restored copy](#when-a-different-drive-uses-the-same-path) can use the original path. The original catalogue stays in place. Albums, tags, transcripts, cached previews and saved searches keep their IDs. Files previously marked missing stay missing until a rescan. The operation verifies all files marked present. Repeated deep scans read the full file contents to detect changes even when size and timestamps match.

```sh
kehpt library scan OLD_FOLDER --name Travel --depth deep
# Move the drive or copy its contents, preserving relative paths.
kehpt library relink Travel NEW_FOLDER --dry-run
kehpt library relink Travel NEW_FOLDER --expect TOKEN
```

**Rollback.** A reconnect saves a private SQLite snapshot beside the database and reports its path. It includes committed records in the write-ahead log. It contains no original media. Close Kehpt, preserve a separate copy of the current database together with any matching `-wal`, `-shm` and `-journal` files, and move that set aside. Restore the previous directory layout and copy the snapshot into place as `.kehpt.db` for a shoot or `catalog.sqlite3` for a catalogue. Keep the snapshot until you verify the restored records.

## Format and model dependencies

- JPEG and TIFF work with the built-in decoders. RAW development loads the LibRaw C library. Install LibRaw locally for a standalone CLI. If detection fails, set `KEHPT_LIBRAW` to the absolute path of a trusted shared library. The tested Linux build used LibRaw 0.22 with X3F tools. Desktop packages use LibRaw’s camera white balance mode, including its fallback for missing multipliers. With a stock LibRaw shared library, Kehpt uses available camera multipliers directly. The results can differ for files with missing or pre-applied white balance. Recheck earlier edits against the originals before delivering. Camera support varies by build.
- If a RAW fails, note which step failed and the LibRaw code. For an unrecognised format (−2) or an unimplemented decoder (−8), verify the copy first. Check camera and compression support in the decoder you used. For Sigma X3F, try the desktop package with its bundled X3F support. A data or read error (−100008 or −100009) warrants checking the file size and checksum against the original before retrying.
- [Importing RAW crops and orientation](docs/LIGHTROOM.md#check-imported-framing) requires the frame query in Kehpt’s LibRaw build. Stock LibRaw still supports developing photos. To build the extension from the repository root on Linux or macOS, run `bash packaging/common/raw.sh`. Set `KEHPT_LIBRAW` to the absolute path of `build/libraw_r.so` on Linux or `build/libraw_r.dylib` on macOS before launching Kehpt. On Windows follow the [packaging instructions](packaging/README.md).
- Face scoring works offline with the built-in OpenCV Haar classifier data. For landmarks and blendshapes, run `kehpt setup` and set `KEHPT_MEDIAPIPE_1_4` to an absolute path to the trusted MediaPipe Tasks **1.4.0** C shared library. Use only that ABI. Linux testing used libmediapipe.so with EGL and GLESv2. Use `KEHPT_FACE_BACKEND=haar` to force the built-in detector or `mediapipe` to require landmarks.
- For content search, set `ORT_DYLIB_PATH` to an absolute trusted ONNX Runtime shared library supporting API 20. Run `kehpt setup --search` with curl installed. Kehpt verifies and reuses the CLIP tokenizer and both encoders under the user's .kehpt/models directory.
- For audio and video metadata, install FFprobe. For speech install FFmpeg and whisper.cpp's `whisper-cli` on PATH, or specify the executable with `KEHPT_WHISPER`. Run `kehpt setup --speech` to install the verified multilingual GGML Tiny model. Prior CTranslate2 weights are a different format. Existing transcripts remain readable. New transcription writes temporary PCM to disk, so allow roughly 115 MB per hour of audio plus working space.
- A trusted local RGB ONNX encoder can group frames by pose with `cull --moment-model MODEL --similarity 0.96`. To add its features to preferences, use `taste train SHOOT --project --onnx MODEL` and set `KEHPT_EMBEDDER_ONNX` to the same model file for subsequent predictions and culls. Both features require ONNX Runtime. New extended taste models record the encoder digest.
- Setup is the only model download step. Inference runs locally. Run locally installed tools from trusted paths and review media permissions before indexing a shared drive.

```sh
kehpt library scan FOLDER --name Archive --depth deep
kehpt library index-photos --drive Archive
kehpt library find "coffee on a table" --semantic
kehpt library transcribe Archive --language en
kehpt library browse
```

Use `KEHPT_CATALOG` or `kehpt library --store FOLDER` to isolate a trial catalogue. Preview, text, vector and transcript searches can use cached data with the source disconnected. Gathering requires the original at the registered path or a verified drive reconnect. Deep scans record content hashes.

## Compatibility and release status

The native CLI emits JSON for reports. Use subcommand help to check supported flags. Rust supports both the 24-feature preference model and models extended with ONNX features. Embedded RGB and grayscale ICC profiles are converted to sRGB. Validate rankings, camera colour and full RAW output against reference shoots. Do not assume identical rankings or identical JPEGs across engines.

This candidate uses a serial local server. Long renders can delay other browser requests. Validate throughput on large shoots and long media before deployment. The previous implementation remains in the checkout for compatibility testing. To roll back, close Kehpt, restore the pre-migration project and catalogue backups in their original locations, and launch the previous executable. Signed installers, clean-machine upgrade and recovery trials, real-shoot benchmarks, Lightroom Classic and Capture One round trips remain release gates.
