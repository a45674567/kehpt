# Changelog

## Unreleased

- [Float scopes over the photo](docs/LIGHTROOM.md#float-scopes-over-the-photo) in Develop with **F7**. Compare one, two or four plots of the whole image or a selected mask. Drag or resize the panel and adjust trace intensity and background opacity separately.

- Use [Point Colour](docs/LIGHTROOM.md#point-colour) in Develop to sample and exclude shades, soften the selection and shift hue, saturation or luminance. Combine it with a local mask to separate objects of the same colour.
- Adjust hue, saturation or luminance by dragging directly on a colour in Develop. Choose **On photo** in the Colour mixer. Release for one undo step or press **Esc** to cancel.
- Compare all eight colours in the [Colour mixer](docs/LIGHTROOM.md#refine-a-preset-in-develop) by hue, saturation or luminance. View all 24 sliders together, Shift-drag for fine control or reset a single colour.
- Try [GPU previews](docs/LIGHTROOM.md#refine-a-preset-in-develop) for Vibrance and all eight Colour mixer bands with `KEHPT_GPU_EXPOSURE=1`. Supported sliders reuse the same image while you drag. Release returns to the full Fit preview.
- Speed up the conversion from linear colour to display pixels in Develop previews. With highlight roll-off off, Kehpt can process eight pixels at once on x86-64 computers with AVX2. Apple Silicon and other ARM64 users can try the [NEON preview experiment](docs/rust-performance.md#linear-preview-colour) with `KEHPT_NEON_PREVIEW=1`. Full-precision exports are unchanged.
- Try [shared-memory previews on Linux](docs/release-checklist.md#linux-desktop-trial) with `KEHPT_SHARED_PREVIEW=1`. The trial changes how finished Develop previews reach the window. It leaves RAW decoding and exports unchanged.
- Speed up [batch exports from linked projects](docs/release-checklist.md#linked-batch-delivery). Kehpt checks that the original folders and project index still match before publishing. If a drive location changes during an export, check the delivery again.
- Speed up photo switches and repeated adjustments in [linked Lightroom projects](docs/release-checklist.md#linked-preview-requests). The preview worker remembers which originals belong to the project and rechecks the index and approved folders on each request.
- Protect [linked originals](docs/LIGHTROOM.md#keep-originals-on-existing-drives) if the project loses its reference index. Kehpt now stops previews, saves and exports until the index is restored.
- Reduce repeated reads of linked originals during delivery checks, JPEG exports and working TIFF exports. Kehpt still verifies the original before and after rendering.
- Reduce [redrawing in the photo workspace](docs/release-checklist.md#canvas-and-filmstrip-redraws) when adjusting sliders or browsing a shoot. The canvas and filmstrip now share the window background.
- Speed up linear RAW previews in Develop and the filmstrip by reducing the decoded 16-bit pixels directly. Full-resolution exports and film negative conversion retain their original processing.
- Show a temporary **Quick preview** from an embedded camera JPEG, including larger previews on cameras such as the Nikon D3S. For RAWs without a suitable JPEG, an [optional FlashRaw trial](NATIVE.md#experimental-raw-previews-in-development-builds) can fill the gap while LibRaw develops the final image.
- Try [GPU previews](docs/release-checklist.md#experimental-linear-colour-shader) during Exposure, Warmth, Tint and highlight roll-off drags. The experiment is off by default.
- Restore the filmstrip height when the window grows again. Drag its top edge to choose a different height.
- Keep the inspector scrollbar clear of histogram labels and adjustment values. Fit previews and smaller Exposure previews now [skip hidden plots](docs/release-checklist.md#fit-histogram-and-clipping-checks) while Histogram is selected. Use **Shift+H** for Waveform, RGB Parade or Vectorscope and **J** for clipping. The first switch can take one extra render.
- Turn on **Use a smaller preview while dragging Exposure** in [Preview settings](docs/LIGHTROOM.md#choose-preview-settings). Develop can use a lighter 800 px preview during a drag and returns to standard Fit quality on release. The setting stays on this computer.
- Switching between compatible virtual copies during a Develop render keeps the original in memory. Kehpt discards the previous version’s pending image and shows the selected edits.
- Use less CPU while waiting for a preview. If a RAW takes longer than a minute to open, Develop can keep using the filmstrip’s work until the preview times out.
- Reduce peak memory use when converting a decoded RAW photo for preview or export.
- Share a RAW or TIFF decode when the filmstrip and Develop open the same photo together with compatible linear settings. Each preview keeps its own edits and resolution. Virtual copies can also share a thumbnail base.
- Find disconnected Lightroom originals under **Offline photos** in Library. Reconnect the drive and choose **Reload project** to bring the photos back. Missing or unreadable edits have a separate warning.
- Show adjusted Fit previews while the histogram finishes. During a slider drag, late results can no longer replace a newer cached adjustment.
- [Keep originals on existing drives](docs/LIGHTROOM.md#keep-originals-on-existing-drives) when migrating a Lightroom Classic catalog. Review locations before linking, save edits in the project and reconnect moved drives through refresh. Verified copying remains the default.
- Resize the sidebars with the pointer or **F6** and the arrow keys. Kehpt remembers each module’s layout. Develop, colour and mask sliders have smaller filled handles with a full-height hit area.
- Reduce repeated work when [opening large folders](docs/release-checklist.md#reopen-a-large-edited-folder) with shared adjustments. Kehpt still reads each sidecar and checks every version, snapshot and history entry.
- Reuse a [reduced image in Develop](docs/LIGHTROOM.md#choose-preview-settings) when adjusting the same photo in Fit. Switching photos cancels pending worker requests. The desktop retains unsaved settings if the worker exits.

## [Desktop 0.5.0-rc.12](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.12)

- Bring [manual lens distortion](docs/LIGHTROOM.md#correct-lens-distortion) into folder projects from Classic catalogs, photo XMP and Lightroom presets. Develop shows when a preset changes or resets the correction. Crops, rotations and flips stay in place.
- Check corrections against a Lightroom export before syncing. Disabled and invalid settings are flagged for review. Automatic Adobe lens profiles remain unsupported.
- Added [installer checks](docs/release-checklist.md) for ratings and edits saved in both RC 11 and RC 12 across upgrade, rollback and reinstall.

## [Desktop 0.5.0-rc.11](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.11)

- [Open a folder or copy a Lightroom Classic catalog](docs/LIGHTROOM.md#choose-how-to-start) into one native workspace. Rate and edit photos, keep separate versions, then export JPEGs or collect client favourites. Back up the entire folder, including sidecars and the hidden project directory.

- [Three-axis video exports](NATIVE.md#correct-pitch-and-yaw) now use a faster perspective transform for clips of up to 512 frames when available. The manifest records which renderer ran.

- [Use a Gyroflow lens profile](NATIVE.md#use-a-gyroflow-lens-profile) to correct OpenCV Standard or Fisheye footage before three-axis stabilisation. Check the lens model and horizontal angles in the export result.

- [Smooth pitch, yaw and roll](NATIVE.md#correct-pitch-and-yaw) in short video exports with a Gyroflow log and the recorded horizontal field of view. Review the fixed crop and final view after rendering.

- [Save clock alignment in the project](docs/LIGHTROOM.md#save-and-restore-clock-alignment) and restore verified corrections after reopening, moving or restoring an archive. Review skipped versions before changing the order.

- [Correct gradual camera clock drift](docs/LIGHTROOM.md#correct-clock-drift) using two matched moments from a shoot. Review the earlier and later offsets before adjusting photo order for the session.

- [Align camera clocks](docs/LIGHTROOM.md#align-camera-clocks) for this session. Match a shared moment across two cameras or enter a signed offset. Preview the change for a folder, camera model or one original without rewriting dates.

- [Sort Library and Cull](docs/LIGHTROOM.md#sort-photos) by capture time, filename or star rating. Mix cameras on one timeline, reverse the order or return to the original project sequence. Stacks and bursts keep their own order.

- [Filter Library and Cull](docs/LIGHTROOM.md#filter-by-rating-flag-and-colour-label) by precise star ratings, flags and colour labels. Combine filters with a search, show unrated versions or hide rejects. Use the main menu to set or clear a colour label.

- [Reconnect a moved or renamed Lightroom catalog](docs/LIGHTROOM.md#locate-a-moved-lightroom-catalog) while photo drives are offline. Review both paths and save the verified location before resuming a copy or refreshing.

- [Review missing Lightroom originals](docs/LIGHTROOM.md#review-missing-originals) in Library even after disconnecting the catalog and drives. Search paths, filter by source folder and locate a moved folder before checking the migration again.

- [Recover project previews](docs/LIGHTROOM.md#choose-preview-settings) from the original when a disk thumbnail is damaged. Keep viewing photos when the local cache cannot be written.

- Generate project thumbnails and Fit previews with less temporary memory. While a larger preview loads, [reuse a matching preview](docs/LIGHTROOM.md#choose-preview-settings) so switching to Original or Compare keeps the correct edit on screen.

- [Browse Lightroom stacks](docs/LIGHTROOM.md#browse-lightroom-stacks) in Library and Cull. Press Shift+S to search all members or S to open the current stack. Review position changes before refreshing from Lightroom.

- [Check brightness and colour](docs/LIGHTROOM.md#read-the-waveform-parade-and-vectorscope) with a luma waveform, RGB parade and vectorscope in the native inspector. Press Shift+H to switch views. [Measure a selected mask](docs/LIGHTROOM.md#measure-a-mask) in Develop to see its coverage, mean RGB and traces.

- [Compare variations](docs/LIGHTROOM.md#compare-variations) after suggesting picks. See why similar shots landed in different groups, switch between originals and edits and rate the candidate on the right.

- [Review Lightroom preset compatibility](docs/LIGHTROOM.md#review-preset-compatibility) before copying a catalog or from Develop. Find skipped settings by name, distinguish profiles and identical copies, and copy a report without photo metadata or slider values.

- [Set preview memory](docs/LIGHTROOM.md#choose-preview-settings) and clear cached previews without changing any files in a project. Dense contact sheets adapt thumbnail size to the budget. Press **H** in Fit to inspect individual colour channels or luma.

- [Correct barrel and pincushion distortion](docs/LIGHTROOM.md#correct-lens-distortion) in Develop with a live grid. Sync just the correction across photos while keeping individual crops and repairs.

- [Archive a project and restore an earlier snapshot](docs/LIGHTROOM.md#archive-and-restore-a-project). Review changed edits, earlier-only files and transfer size before copying. Interrupted transfers reuse verified files. Earlier snapshots keep their original contents.

- [Review rejected photos](docs/LIGHTROOM.md#review-rejected-photos) in Library or Cull. Preview versions, clear selected flags and undo the set together. The toolbar shows how many edits still need saving.

- [Compare candidates across bursts](docs/LIGHTROOM.md#compare-across-bursts) with one photo pinned on the left. Use the bracket keys to switch bursts and return to your filtered queue when finished.

- [Restore a missing XMP or Greycard edit](docs/LIGHTROOM.md#restore-a-missing-imported-edit) from a verified card backup. Review the affected photos and both paths before copying. Existing files are protected.

- [Check imported files in Library](docs/LIGHTROOM.md#check-imported-files-in-library). Find a missing or changed XMP or Greycard edit, see which photos it belongs to and check your backup without reconnecting the card.

- [Preserve Greycard edits during import](NATIVE.md#preserve-greycard-edits-during-import) with the optional **Preserve Greycard edits** setting. Alternate and hidden copies follow their photos through rename, backup, resume and verification.

- [Keep RAW and JPEG together during import](NATIVE.md#keep-raw-and-jpeg-together-during-import) with one sequence number, a shared collision suffix and separate verification of each file. **Check Import** previews paired names. **Resume** keeps the original pairing.

- [Convert film negatives](docs/LIGHTROOM.md#convert-a-film-negative) in **Develop → Colour**. Sample the clear film border, tune highlights and midtones, then sync the conversion across a roll while keeping each frame’s white balance.

- [Edit a copy in another application](docs/LIGHTROOM.md#edit-a-copy-in-another-application) from **Deliver → Single**. Bring back a JPEG or TIFF, compare it with the selected source and keep its edits separate. Adding the same result again keeps your existing decisions, even [after renaming the original](docs/LIGHTROOM.md#compare-a-retouch-after-a-rename).

- [Save a working TIFF](docs/LIGHTROOM.md#save-a-working-tiff) from **Deliver → Single**. Continue editing in 16-bit sRGB or 32-bit linear sRGB with exposure, linear colour and framing applied. Finished JPEGs remain the default for all edits.

- [Adjust shadow tint and RGB primaries](docs/LIGHTROOM.md#adjust-colour-calibration) in Develop. Kehpt imports all seven Calibration sliders and their switch from Lightroom Classic catalogs, XMP and legacy presets. Sync them independently of the colour mixer.

- [Find Lightroom presets](docs/LIGHTROOM.md#find-a-lightroom-preset) by title, group or filename. The legacy importer now keeps text in names, comments and local corrections out of global adjustments and recovers valid curves when a channel is damaged.

- [Open folders with Lightroom XMP files](docs/LIGHTROOM.md#open-a-folder-with-lightroom-xmp-files) to bring titles, captions, capture times and keyword paths into Library. Embedded previews can no longer replace a photo’s rating. Conflicting decisions appear under **Check imported edits**.

- Lightroom imports now respect [disabled adjustment panels](docs/LIGHTROOM.md#turn-adjustments-on-or-off). In Develop, turn individual groups back on to restore their saved values. Disabled adjustments no longer affect exports or proof comparisons.

- RAW errors now identify the failed step and [suggest checks](NATIVE.md#format-and-model-dependencies) for unsupported files, incomplete copies and memory limits.

- [Reduce haze or add mist](docs/LIGHTROOM.md#reduce-haze-or-add-mist) in **Develop → Presence**. Global Dehaze settings now transfer from Lightroom Classic, XMP and legacy presets. Sync them with Texture and Clarity.

- [Reduce luminance and colour noise](docs/LIGHTROOM.md#reduce-noise) in Develop. Inspect the result at 1:1, import six Lightroom sliders and sync noise settings separately from sharpening. Both amounts start at zero.

- [Match camera frame rates](docs/FILM.md#camera-frame-rates-on-main) in photo films and linked Bloodshot projects. Choose 23.976, 29.97, 47.952 or 59.94 fps, see elapsed time under the playhead and keep adjacent audio ranges aligned.

- [Edit shot timing and tracks](docs/FILM.md#edit-shot-timing-and-tracks) in photo films. Move several shots, check for overlaps and play the draft before saving a separate revision. The original timeline and pictures stay intact.

- [Play a photo film](docs/FILM.md#play-a-selected-range) in Deliver with **Space** or **Play**. Pause on a dissolve or replay just the selected frames. Turn on [Preview sound](docs/FILM.md#preview-a-recording) to hear an attached recording in saved cuts and drafts. Sound preview uses local FFmpeg and FFplay.

- [Inspect alignment before export](docs/studio.md#inspect-alignment-before-export) in Studio. Find possible shifts and weak matches on a fitted HDR, fusion, focus stack or panorama preview. Click a spot to inspect it at full resolution, then return to the same frame pair.

- [Verify a restored Library drive](NATIVE.md#when-a-different-drive-uses-the-same-path) at its original path. Kehpt remembers the scanned folder and stops if a different folder takes its place. After a deep scan, **Check Drive** lets you verify the restored files before reconnecting.

- [Stop a Library scan](NATIVE.md#stop-a-library-scan) and keep the last saved catalogue. Deep scans show progress within large files. An empty mount point or a folder replaced during scanning no longer clears the last scan.

- [Inspect mask edges](docs/LIGHTROOM.md#inspect-mask-edges) in Develop with **Shift+O**. Switch between the pink overlay, a black and white mask and photo previews on black or white. The colour previews now store one byte of coverage per pixel and calculate each mask once.

- [Compare culling targets](docs/LIGHTROOM.md#compare-keep-rates) with a single analysis of a reviewed shoot. See how many extra frames, keepers and saved rejects each target surfaces, then choose a keep rate without changing saved decisions.

- [Review incomplete Lightroom edits](docs/LIGHTROOM.md#check-imported-edits) by version and search for skipped settings. A bad control can now leave independent adjustments intact. Refresh keeps both versions if an incomplete conversion would lose a setting or curve channel.

- [Sharpen edges at 1:1](docs/LIGHTROOM.md#sharpen-edges) in Develop with Amount, Radius, Detail and Masking. Bring in Lightroom sharpening settings, sync them across picks and check the result before delivery. Existing edits keep sharpening off until you enable it or import new settings.

- [Review a moved shoot or Library drive](NATIVE.md#move-a-shoot-or-reconnect-a-drive) before reconnecting. Check progress, stop between files and see both locations. Kehpt asks for another check if the move changes after review.

- [Search a small album](docs/studio.md#measure-exact-semantic-search) using its membership index. Kehpt can now find similar photos in that album without scanning the full library’s photo vectors.

- [Undo and redo ratings, flags and colour labels](docs/LIGHTROOM.md#work-through-a-shoot) in Library and Cull. The shortcuts work after auto-advance and even when a filter has hidden the last photo.

- [Resume an interrupted Lightroom copy or refresh](docs/LIGHTROOM.md#resume-a-lightroom-copy) with the remaining changes visible. Kehpt checks for local edits made after review and stops if the project checkpoint disappears or is replaced during copying.

- [Review Lightroom changes](docs/LIGHTROOM.md#changes-after-the-move) before refreshing a project. See newly available photos, virtual copies, rating changes and edits Kehpt will keep separately. A change to the reviewed sidecars requires another check.

- [Find a moved original](docs/LIGHTROOM.md#after-moving-an-original) when reopening a delivered edit. Review the matched location before saving a copy. Kehpt stops if more than one photo matches.

- [Reopen a delivered edit](docs/LIGHTROOM.md#reopen-a-delivered-edit) as a new version in Develop. Kehpt checks that the saved adjustments reproduce the exact JPEG before saving a copy.

- [Find an exported JPEG](docs/LIGHTROOM.md#find-an-exported-jpeg) by its contents in **Deliver → Delivery history**. See the source version, proof number and edit choice even if the file was renamed. The history stays in the project.

- [Resume a client delivery](docs/LIGHTROOM.md#resume-a-client-delivery) with the original favourites in client order. Review which photos use the proofed or current edit before finishing the export.

- [Resume a proof gallery](docs/LIGHTROOM.md#resume-a-proof-gallery) from **Deliver → Proof → Saved batches**. Check the client title and photo order before finishing. The client’s saved list now keeps their selection order after a page reload.

- [Resume interrupted JPEG batches](docs/LIGHTROOM.md#resume-a-jpeg-batch) after restarting Kehpt. Turn on **Allow resume** in **Deliver → Batch** to keep completed JPEGs locally, then check the saved versions and finish the export in their original order.

- [Reopen a saved Studio merge](docs/studio.md#reopen-a-saved-merge). Restore HDR, fusion, focus stack and panorama settings, match renamed originals by content and save a new TIFF.

- [Check focus at 1:1](docs/LIGHTROOM.md#inspect-focus-at-11) with **K** in Loupe or Compare. Strong edges light up in green across both frames. Press **K** again to see the same pixels without the overlay.

- [Pin up to four RGB readings](docs/LIGHTROOM.md#compare-rgb-readings) in Develop. Compare the same points before and after adjustments and set a new reference as you work. Readings use the full-resolution image before JPEG compression.

- [Sample up to five colours](docs/LIGHTROOM.md#select-a-colour-range) in Develop. Create a colour mask, narrow an existing mask or combine colour and luminance limits. Each version saves its own swatches.

- [Select shadows, midtones or highlights](docs/LIGHTROOM.md#select-a-luminance-range) in Develop. Drag the endpoints to fine-tune the selection, soften the transition or limit another mask to the same tones.

- [Review exact copies](docs/LIGHTROOM.md#review-exact-copies) across folders in Cull. Survey matching originals side by side and keep each file’s edits and ratings separate. The built-in scorer now shares measurements when the originals and decoded previews match.

- [Grade shadows, midtones and highlights](docs/LIGHTROOM.md#grade-shadows-midtones-and-highlights) or tint the whole image in Develop. Lightroom grading and older split tones transfer to editable wheels, including on monochrome versions.
- [Adjust Texture and Clarity](docs/LIGHTROOM.md#adjust-texture-and-clarity) in Develop. Carry both settings over from Lightroom and sync them together under **Presence**.
- Piping a large CLI report into a tool that stops reading early now exits cleanly. Kehpt streams JSON reports and still reports errors when the destination cannot accept the data.
- [Mix black and white by original colour](docs/LIGHTROOM.md#mix-black-and-white). Adjust eight bands in Develop, import Lightroom’s saved mix and sync it independently. Switching to colour preserves the mix for later.
- [Edit tone curve regions](docs/LIGHTROOM.md#adjust-tone-curve-regions) independently of the basic Shadows and Highlights sliders. Lightroom imports now retain both sets of values and complete region boundaries. Sync regions separately from basic tone and point curves.
- [Adjust Whites and Blacks in Develop](docs/LIGHTROOM.md#set-whites-and-blacks) and bring both settings across from Lightroom catalogs, XMP and older presets. Find Lights and Darks under **Light → Curve**.
- [Bring RAW framing into Develop](docs/LIGHTROOM.md#check-imported-framing) from Lightroom Classic or XMP. The bundled decoder reads the original camera orientation and accounts for DNG default crop margins. Refresh keeps a previously converted frame if the decoder can no longer verify it.
- [Flip a photo horizontally or vertically](docs/LIGHTROOM.md#crop-a-photo) in Develop. Crop frames, repairs and masks follow the photo. JPEG and TIFF imports now support mirrored camera, Lightroom and XMP orientations.
- [Import Lightroom framing](docs/LIGHTROOM.md#check-imported-framing) on JPEG and TIFF photos. Kehpt accounts for camera orientation, turns virtual copies independently and converts straightened crops that fit inside the image. Review skipped fields before delivery.
- [Straighten and rotate photos](docs/LIGHTROOM.md#crop-a-photo) in Develop. Draw along a horizon or vertical edge, adjust the angle and turn the image in 90° steps. The live preview trims empty borders. One undo restores the previous framing.
- [Crop individual photo versions](docs/LIGHTROOM.md#crop-a-photo) with **R**. Resize or reposition the frame, undo a crop and carry supported Lightroom framing into Develop and client proofs.
- [Correct steady clock drift in Gyro roll](NATIVE.md#gyro-roll-on-main). Enter the measured change in timing or match roll at three points in a clip. Unclear matches stop before delivery.
- [Check saved picks in Cull](docs/LIGHTROOM.md#check-saved-picks). Compare a fresh ranking with saved decisions, inspect missed keepers and see how much Second Look adds without changing the project.
- [Follow client favourites after a rename](docs/LIGHTROOM.md#return-favourites-after-a-rename). Review verified file locations before export. Duplicate matches and stranded edits block delivery.
- [Compare changed client favourites](docs/LIGHTROOM.md#compare-changed-favourites) and export any mix of verified proof settings and current edits. Project edits stay intact.
- [Copy, paste and sync Develop settings](docs/LIGHTROOM.md#sync-develop-settings) across selected versions with side-by-side previews. Keep local adjustments and ratings, stop between saves and restore prior settings from History.
- [Check clipping in Develop](docs/LIGHTROOM.md#check-colour-and-clipping) with **J**. Inspect the RGB preview histogram and switch to **1:1** for exact warnings on the rendered pixels before JPEG compression.
- [Restore edits for one selected photo](docs/LIGHTROOM.md#restore-missing-or-damaged-edits) without reading every differently sized original. Recovery checks for duplicates and warns when copied backups share a timestamp.
- Add multiple custom preset folders when copying a Lightroom catalog. When you [resume from Library](docs/LIGHTROOM.md#resume-a-lightroom-copy) or refresh, choose which saved folders to include again.
- [Reopen Lightroom projects with large offline lists](docs/LIGHTROOM.md#changes-after-the-move) and check for reconnected originals directly from Library. Catalog, original and edit checks show progress. Opening and resuming projects now use buffered edit file reads.
- [Resume an interrupted Lightroom copy](docs/LIGHTROOM.md#resume-a-lightroom-copy) from Library. Kehpt checks file contents, shows progress and flags changes to originals, companions and presets before continuing. Older incomplete copies require a reviewed refresh.
- Browse large folder lists more smoothly. The grid keeps your place as previews load, and quick sequences of arrow keys and ratings apply in order. Holding a rating or flag key marks one photo.
- [Search the Library](docs/LIGHTROOM.md#work-through-a-shoot) with words and quoted phrases across photo details. Move between grid rows with the keyboard and keep your place when a rating changes the results. Returning from the loupe retains more thumbnails.
- [Review classic Kehpt picks](docs/LIGHTROOM.md#bring-over-classic-kehpt-picks) and save selected ratings, flags and colours in folder projects. Conflicting decisions get their own versions.
- [Restore a missing or damaged edit file](docs/LIGHTROOM.md#restore-missing-or-damaged-edits) from a verified project backup. New saves keep recovery copies from the first edit onward.
- [Compare conflicting edits](docs/LIGHTROOM.md#keep-both-versions-after-a-save-conflict) side by side. Save both versions or use the one on disk without discarding edits to other photos.
- [Reconnect edits after a rename](docs/LIGHTROOM.md#reconnect-edits-after-a-rename) in a folder project. Check for replaced originals, review exact matches and resume interrupted archiving. Lightroom refresh follows recovered versions.

## [Desktop 0.5.0-rc.10](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.10)

- [Select individual captures across pages](docs/studio.md#desktop-selection-in-rc-10) and check that drives still match the transfer plan.
- [Build a film from a shoot](docs/FILM.md) with an editable timeline and frame previews.

## [Desktop 0.5.0-rc.9](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.9)

- [Import selected photos and resume a saved plan](docs/studio.md#import-a-selection-and-resume-it) from the CLI. The desktop resets the contact sheet when it detects a changed card during paging.
- Compare grouping limits with actual cull recall and profile exact offline search.
- Check album files against the original selection after a rescan. Review changed or unverifiable proof edits before delivery.
- Use export-aligned AI previews, opt into colour-guided matte edges, and inspect alignment warnings on stacks and panoramas. Uncertain stacks require an explicit fixed-tripod override.
- Exercise Linux AppImage permission errors, missing FUSE and paths with spaces and Unicode in the Fedora test.

## Desktop 0.5.0-rc.8

- Import can leave paired JPEGs on the card. The check shows how many would be skipped. The report records their relative paths. Both destinations keep standalone JPEGs.
- Choose a filename pattern and whether to copy XMP edits from the desktop. Source names stay unchanged.
- Run the Rust CLI, local browser review and proof generation in the [Linux Docker image](docs/docker.md).
- The Linux AppImage now ships alongside the DEB in the regular release workflow.

## Desktop 0.5.0-rc.7

- Run Kehpt on Fedora and compatible x86-64 Linux desktops with the [portable AppImage](NATIVE.md#run-the-linux-appimage).
- Stop an import after the current photo, its sidecars and any backup finish verification. Run the same import again to reuse verified copies.
- Save Library searches with a reference image and positive or negative descriptions. Kehpt warns if the reference has changed.
- Dismiss a suggested pair of similar photos and restore it later. Exact checksum matches stay visible.
- Set white balance from a grey point on the original, compare larger details and apply the same colour correction on CPU or GPU.
- Adjust denoising, texture enhancement and enlargement strength. At zero, 2× size works without a model.
- Focus stacks can compensate for small magnification changes. Panorama detects vertical as well as horizontal sweeps.

## Desktop 0.5.0-rc.6

- Select a subject with optional BiRefNet Lite and refine edges with ViTMatte. Both models run locally.
- Preview short SDR clips before export and correct roll with synchronised Gyroflow logs.
- Preserve HDR values when reopening a Studio TIFF created at a different time. Read embedded colour profiles on very small TIFFs.
- The desktop uses a sidebar with labelled icons and follows the system light or dark setting. Review, Develop, Library and proof galleries use local system fonts.
- Import shows a paged contact sheet during discovery and verification. Background operations report their stages and elapsed time.
- Combine a photo, a description and an optional negative phrase in Library. The new index stores half-precision vectors and reads older catalogues. Review suggested keywords, compare cached copies and accept or reject face matches.
- [Studio](docs/studio.md) adds a linear RAW workflow, interactive detail previews and TIFF export. Combine exposures or focus planes, join overlapping horizontal frames and optionally use GPU finishing.
- Download verified SwinIR and Real-ESRGAN models for local denoising, texture enhancement and 2× enlargement.

## Desktop 0.5.0-rc.5

- Read camera and exposure details from Canon CR3, Fujifilm RAF, Olympus ORF and Panasonic RW2 files. Restore missing camera names on rescan and keep cached previews.
- Review and export individual AVCHD clips. Deinterlace flagged frames, preserve timing when seeking across sections and stop previews at the end of the picture track.
- Verify photos and XMP sidecars again after a drive move or card disconnect. Choose Verify library or Verify backup in Import, or run `kehpt verify-import`.
- Recover fine details and gaps on contrasting subject boundaries with the optional Refine edges control.
- Apply an RGB camera ICC profile to a RAW delivery or proof gallery. Check camera models before rendering and record the profile digest in the manifest.
- Select a subject with two points in Develop. Inspect the guided mask, correct edges with the brush or invert it to adjust the background.
- Paint or erase local exposure and saturation adjustments in Develop. Refine existing gradients, inspect masks and undo individual strokes.
- Read camera and exposure details from plain Sigma X3F property lists in Cull and Library. Refresh missing camera details on rescan without rebuilding existing previews.
- Compare original detail across a burst in Survey. Pick a point or press D for a centre crop, then rate and switch frames without decoding them again.
- Load thumbnails and controls near the visible rows when reviewing more than 200 photos. Keep keyboard focus and navigation across the full shoot.
- Speed up repeated culls and re-selection by reusing database queries and loading burst membership in one pass. Stop safely if a photo belongs to more than one burst.
- Check a learned style on held-out pairs in Deliver or with `kehpt evaluate-style`. Compare the colour errors of the unedited original, global curves and adaptive style.
- Adjust exposure and saturation locally in Develop. Add up to eight linear or radial gradients per frame, inspect each mask and include the edits in proofs and delivery.
- Keep likely exposure brackets together during culling and compare the frames from dark to light in Survey. Fix Enter closing a photo as soon as it opens from the grid.
- Adjust vibrance and eight colour ranges in Develop with the LightCraft mixer adapted to sRGB. Import the corresponding Camera Raw XMP controls.
- Measure ranked search results, speech word errors and confirmed face suggestions against private local references with `kehpt library evaluate`.
- Replace plain studio backgrounds in Develop with a solid colour. Inspect the selection mask, refine tolerance and opacity and save the result per photo.
- Preview local video in 20-second sections with FFmpeg when the browser cannot play the original codec. Seek by time or enable automatic playback across sections without exporting a file.
- Import and edit Camera Raw RGB and channel point curves in Develop. Drag points or enter precise values, then use the saved curves in proofs and exports.
- Keep drive, folder, album and duplicate filters when saving library searches. Remove a search without changing files or albums.
- Choose an external editor from Desktop. Send a full-resolution JPEG with saved edits or explicitly open the original.
- Optionally track spot repairs across unedited keepers in the same burst during export. Skip uncertain matches and keep the project unchanged.
- Separate large colour, framing and brightness changes within bursts on request. Review the reason and compare keeper recall with strict filename and override checks.
- Offer print and digital requests in proof galleries. Check returned quantities and subtotals against the issued price list and render digital selections from the quote.
- Browse a configured rclone remote in a separate read-only session. Search folders, view photos and stream supported media.
- Repair small distractions with Heal and Clone. Save repairs per frame, undo them and render them in proofs and final JPEGs.
- Review global Camera Raw XMP adjustments before applying them. Learn adaptive colour styles from paired originals and edits in Deliver.
- Index representative video frames for offline search, preview a LUT alongside playback and render stabilised or graded SDR review copies using local FFmpeg.
- Find faces in offline previews, confirm groups in People and optionally share face filters without private names in client proofs.
- Explore opt-in photo and video locations on an offline world map. Search indexed camera and exposure details after unplugging drives.
- Add searchable proof keywords in Review. Share them only when selected for a gallery. Clients can combine keyword or photo number searches with favourites.
- Keep LibRaw loaded while the engine runs to prevent crashes when the standalone Linux CLI uses an OpenMP-enabled decoder.
- Find exact duplicates across deep-scanned drives, including offline drives. Counts reflect the last scan.
- Preview sRGB 3D LUTs on cached stills and apply them to JPEG exports and client proofs. Record the LUT digest and strength in the manifest.
- Meter exposure per frame in Develop or during delivery. Preserve saved settings with the saved-edits option.
- Copy adjustments within a review session. Paste with or without exposure, undo and save per frame.
- Exercise installer upgrades and rollback from RC 4 as well as RC 1 and RC 3.

## [Desktop 0.5.0-rc.4](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.4)

- Update the desktop, contact sheet, editor, catalogue and client proofs. Show cached project frames in wide windows and retain the active frame when returning to the grid.
- Add side-by-side comparison, undo and redo, adjustable workspace sizing and RGB, luma and waveform scopes in Develop.

- Check XMP destinations before export and verify the original packet again just before replacement. Preserve new sidecars and stop on ambiguous names.
- Exercise 48-megapixel landscape and portrait exports through the installed Rust engine with no interpreter on PATH.
- Test upgrade, rollback and reinstall against both RC 1 and RC 3. Compare automatic picks and rendered colour on a fresh four-frame chart during each transition.

## [Desktop 0.5.0-rc.3](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.3)

- Updated the Rust desktop window, local browser pages and proof exports.
- Packaged matching icons for macOS, Windows and Linux. Added checks for installed artwork.
- Consolidated the two review screens and packaged the assets needed to open proof galleries offline.
- Moved the Python instructions to [the reference guide](docs/python-reference.md).

## 0.5.0rc1 (unreleased)

- Reduced peak memory on large renders by streaming RGB blocks. Added timeout, truncation and unexpected output checks.
- Started the Rust migration with optional LightCraft tone curves, vignettes and deterministic film grain in the editor, batch exports and galleries. Existing edits open with neutral settings for new effects.
- Added an interactive RAW and raster editor in review with a preview histogram, original comparison, full-resolution JPEG downloads and per-photo or matched batch adjustments.
- Added checked delivery of returned gallery favourites against the original project and proof list.
- Added opt-in local CLIP photo indexing, description and subject search, and saved searches that remember the search mode.
- Added local Whisper transcription, offline speech search and timestamp playback for supported audio and video.
- Fixed Windows verified transfers and test database cleanup. Added offline folder navigation, optional FFprobe metadata and caption text search.
- Added multi-drive indexing, offline photo previews, local media playback, tags, albums, saved text searches, perceptual similarity and SHA-256 verified album gathering.
- Added a transactional rating brush, optional local ONNX burst grouping, TIFF ingest and previews, and a configured editor hand-off.
- Added paired-example RGB style learning, batch JPEG rendering from originals and static proof galleries with downloadable favourites.
- Kept the browser tools on loopback and replaced the Flask development server with Waitress. Restricted file paths, escaped filenames and checked browser request origins.
- Made cull dry runs read-only, refreshed missing and changed previews, preserved decisions across failed re-culls and protected externally edited XMP packets.
- Added independent staging files, destination collision protection, model checksum validation and explicit offline fallback. Removed the conflicting second OpenCV package.
- Extended the CI matrix and added tests, release-tag verification and distribution checks before publication.

## 0.4.0 (2026-12-14)

### Added
- **Star ratings and survey mode in `kehpt review`.** In the lightbox, `1`-`5` rate the frame and `0` clears the stars. A rating is a keep call: rating a rejected or Maybe frame keeps it, and counts as a correction when it overturns the AI. `0` clears the stars of a kept frame and never changes keep or reject; on a frame that isn't kept it does nothing. Ratings are saved as human decisions, so a re-cull keeps them, and they are written to the XMP sidecar on export. `S` opens survey mode: every frame of the current burst group side by side, with `←`/`→` to move, `K`/`R` to keep or reject, `0`-`5` to rate, and `Enter`, `S` or `Esc` to go back. New endpoint `POST /api/rate/<id>` (`{"star": 0-5}`).
- **`kehpt import --rename TEMPLATE`**: rename the copies as they are imported, e.g. `--rename "{date}_{seq}_{camera}"`. Tokens: `{name} {seq} {date} {time} {camera}` (`{seq}` counts within each date folder and carries on after photos already filed there). The card's files keep their names, the extension is kept, sidecars follow their photo, name clashes get a numeric suffix, and duplicates are still skipped by content. The template is recorded in the audit log's `summary.json`. Tokens that only exist after culling (`{star}`, `{tier}`, `{scene}`) are refused with a clear message.
- **`kehpt import --cull`**: after a verified import, cull every date folder that received new photos, the same as running `kehpt cull` on each (`--genre`, `--target` and `--count` apply per folder, with config-file defaults). Folders with nothing new are skipped, `--dry-run` lists what would be culled, and if one folder's cull fails the others still run and the command exits 1 at the end. `--genre`, `--target` and `--count` without `--cull` are refused.

- **`kehpt copy-picks --min-stars N`**: copy only frames rated `N` stars or more (0-5, default 0). Sidecars follow their image, and it also applies to `--maybes` frames, so an unrated Maybe is left out when `N` is above 0.
- **Minimum-star filter in `kehpt review`**: a toolbar menu ("Any rating" to "5 stars") that combines with the Kept/Maybe/Rejected/Uncertain filters. `GET /api/selections` accepts `?min_stars=N` (0-5, a non-integer is a 400).

- **`kehpt eval --min-stars N`**: count only Kehpt's picks rated `N` stars or more (0-5, default 0; unrated frames count as 0, the same rule as `copy-picks --min-stars`). The reported precision, recall, burst-aware recall and F1 then measure Kehpt's top-rated picks against your delivered set.
- **`kehpt insights <shoot>`**: reads the keep and reject calls you made in `kehpt review` and shows where you and the scoring disagree. It reports your agreement rate, counts of frames rescued (AI rejected, you kept) and overruled (AI kept, you rejected), and compares each group's sharpness, exposure, expression and blink rate with the frames the AI kept untouched. With at least 5 disagreements it suggests raising or lowering a genre weight or the blink penalty, and reports a score that pulls both ways as a mixed signal. Read-only unless you pass `--apply`. `--json` prints the analysis for scripts. The AI's original call is taken from a frame's first correction, so a frame you toggled back and forth is judged against what the AI really decided.

- **`kehpt insights --apply` and `--reset`, with per-project weight overrides.** `--apply` moves each suggested weight one step (0.05) and writes the weights in force to `.kehpt_weights.json` in the shoot folder; `--reset` deletes it. The next `kehpt cull` uses them: when the overrides change (applied, edited by hand or removed), every stored composite is recalculated from the stored sharpness, exposure, expression and blink flag without reopening any image, then selection runs as usual with your own keep/reject calls and ratings kept. A second `--apply` is refused until at least 5 review calls have been made since the last one, and suggestions are judged against the weights in force, not the genre's defaults. A broken or out-of-range file fails the score stage with a clear message. `kehpt status` shows when custom weights are active, and `kehpt insights --json` now includes the proposed `adjustments` and the `weights` in force. New module `kehpt/weights.py`; `compute_composite`, `score_image` and `run_scoring` take an optional `weights` argument.
- **Phase 2 learned taste model (`kehpt taste` and `kehpt cull --taste`).** Review overrides and rescue ratings in `kehpt review` now populate `corrections.embedding_json` with a 24-feature visual, IQA, and EXIF vector (plus optional L2-normalised embeddings from a local ONNX visual embedder via `onnxruntime` / `KEHPT_EMBEDDER_ONNX`). `kehpt taste train <shoot...>` fits a transparent L2-regularised logistic regression model (`scikit-learn` when `phase2` extras are installed, with a `scipy` solver fallback) and persists it to `~/.kehpt/taste_model.json` (or `.kehpt_taste.json` with `--project` / `kehpt taste apply`). `kehpt cull --taste` (or `--taste-weight W`, config `taste_weight`, or `.kehpt_taste.json`) blends the learned taste probability into `composite` and stores `scores.taste_score` (also exposed in `GET /api/selections`). `kehpt taste status`, `kehpt taste predict`, and `kehpt taste reset` inspect, preview, and clear models; `kehpt status` reports active taste scoring. New module `kehpt/taste.py`.

### Fixed
- **Re-running `kehpt cull` with a different `--genre` now re-scores frames that were already scored.** Previously the new genre was recorded but every composite kept the weights of the genre it was first scored with, so the change did nothing (apart from the default keeper count). The composites are now recalculated from the stored sub-scores, instantly and without reopening any image, and your own keep/reject calls are kept. This includes culling again without `--genre` after using one, since that means `general` (or your config file's genre). Projects made by earlier versions are handled too, using the genre of their last run.
- The review UI no longer rejects a frame when you press Cmd+R (or Ctrl+R) to reload, and both the review UI and interactive TUI headers say Kehpt instead of the old name.
- The OpenCV face fallback no longer breaks on OpenCV 5. Both OpenCV packages are now capped below 5, and if the Haar cascades can't be loaded Kehpt warns once and carries on instead of raising for every image.

### Developer
- Test suite grows from 240 to 414 tests.
- New tests: 13 for `kehpt eval --min-stars`, 3 for the OpenCV fix, 29 for rename-on-import, 21 for ratings and survey mode, 10 for import `--cull`, 17 for `--min-stars` and the star filter, 20 for `kehpt insights`, 42 for weight overrides, `--apply` and genre changes, 19 for the Phase 2 learned taste model (`tests/test_taste.py`).

## 0.3.0

### Added
- **`kehpt import`**: copy photos from a card or folder into date folders (`2024-03-05/`, or any `strftime` layout via `--folder-format`). Every file is copied to a temporary name, hashed with SHA-256 and compared with the source before it is put in place; a mismatch stops the run. Anything already in the library (same content, wherever it is filed) is skipped. XMP sidecars travel with their photos. `--backup DIR` writes a second verified copy that keeps the card's own folder structure, `--dry-run` shows the plan, and `--list-cards` lists mounted cards. Each run writes an audit folder (`scan_manifest.csv`, `copy_log.csv`, `summary.json`) to `kehpt_import_logs/`. There is deliberately **no option to delete or move anything on the source**.
- **Maybe tier.** Borderline group-best frames within `--maybe-margin` (default 0.05) of the cut now get a yellow label instead of a reject. Review UI has a Maybe filter. `--maybe-margin 0` turns it off. Also settable as `maybe_margin` in the config file.
- **`copy-picks` layout options:** `--by-scene` (with `--scene-gap`), `--rename TEMPLATE` (tokens `{name} {seq} {scene} {date} {time} {camera} {star} {tier}`) and `--maybes` (copies Maybe frames into a separate `Maybe/` folder). Sidecars follow renamed images. Originals are never renamed.
- **`cull --time-offset CAMERA=SECONDS`** (repeatable): corrects one camera's clock when grouping bursts, so a burst shot on two bodies with unsynchronised clocks is grouped together. The camera name matches case-insensitively, whole or in part. It affects grouping only: stored capture times, XMP, renaming and scene folders keep each camera's own clock. An offset that matches no camera logs a warning; one that matches a camera ambiguously is an error.
- `kehpt export --overwrite-sidecars` and the same flag on `cull` (see Changed).

### Changed
- **Existing `.xmp` sidecars that Kehpt did not write (for example Lightroom's, which hold your develop settings) are no longer overwritten.** They are left untouched and counted in the export summary, the review UI and the interactive mode. Pass `--overwrite-sidecars` to replace them; each one is backed up to `<name>.xmp.kehpt-bak` first, and the backup is verified before the original is replaced.

### Fixed
- Changing `--phash-threshold`, `--timestamp-window` or a time offset on an existing project is no longer silently ignored. Previously the cluster stage skipped its rebuild whenever the image count was unchanged; it now rebuilds when any setting that shapes the groups changes. Projects created before 0.3.0 rebuild their groups once on the next run.

### Developer
- Test suite grows from 58 to 240 tests.
- One importer test no longer depends on filesystem listing order.

## 0.2.0

### Fixed
- **Re-running `kehpt cull` no longer erases your review decisions.** Manual keep/reject overrides from the review UI are now preserved, count toward the target, and stop the AI picking a second frame from a burst you've already decided.
- A face-detector failure no longer drops the whole image from the cull; the frame is scored on sharpness and exposure instead.
- Repeated overrides in the review UI no longer stack `[human-override]` onto the reason text.
- The version number now comes from one place (`kehpt/__init__.py`); the CLI and the XMP sidecars previously hard-coded `0.1.1`.
- Corrected the selection engine's docstring, which promised a keeper in every group.

### Added
- `kehpt eval` — compare Kehpt's picks with the frames you actually kept (precision, recall, burst-aware recall, biggest misses).
- `kehpt copy-picks` — copy keepers to another folder with SHA-256 verification, a JSON manifest, optional `Tier_A/B/C` folders and `--dry-run`. Originals are never moved.
- `kehpt stats` — camera, lens, focal-length and ISO breakdown with keep rates.
- `~/.kehpt/config.json` and `KEHPT_*` environment variables for default `cull` options (`kehpt config` shows what's active).
- Review UI: burst filmstrip in the lightbox to compare frames from the same group.
- `KEHPT_FACE_BACKEND=opencv|mediapipe` to force a face detector (useful offline and in CI).
- GitHub Actions: tests on macOS and Linux, and a PyPI publish workflow.
- Install via `pipx` (no manual PATH editing).

### Developer
- Test suite grows from 22 to 58 tests; tests no longer try to download models.

## 0.1.1
- Initial public release: burst grouping, sharpness / exposure / blink scoring, genre-aware selection, XMP export, browser review UI, MediaPipe face detection with OpenCV fallback.
