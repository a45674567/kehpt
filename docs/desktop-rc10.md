# Desktop RC 10

[Download the preview](../README.md#downloads) · [Your first shoot](#your-first-shoot) · [Native user guide](../NATIVE.md)

## Selected imports and photo films

[**Import → Selected Photos**](studio.md#desktop-selection-in-rc-10) keeps your picks across pages. Check the list before you copy and resume an interrupted import. If a drive is replaced during transfer, Kehpt stops so you can reconnect it.

[**Deliver → Film**](FILM.md) turns your keepers into an editable Bloodshot timeline. Preview a frame, animate a slow zoom, dissolve between shots and export an MP4 or ProRes movie with an optional recording. Movie export needs FFmpeg. The optional Bloodshot CLI can also cut linked footage and apply timeline edits.

## Editing and delivery

- **Develop** keeps named snapshots and offers mask-specific scopes, focus peaking and clipping warnings. Name a mask and adjust warmth, tint or opacity.
- **Import** can resume a specific selection. Proof returns check for changed edits before delivery.

### Other import options

- **Import** can leave paired JPEGs on the card and keep standalone JPEGs. Check the skipped count before copying. The choice applies to the library and the backup.
- Choose **File Names** to keep the original or add a date, time or sequence. Keep Lightroom and darktable sidecars with their renamed photos.
- Run the Rust engine in **Docker** with a read-only card mount. Cull, render proofs offline and open Review and Develop in a local browser.

See the [Studio and Library guide](studio.md) for setup, examples and limits.

## Your first shoot

These steps describe the RC 10 installers. For the new native workspace on main, use the [folder and Lightroom guide](LIGHTROOM.md).

Start with a backed-up copy of a shoot. If you’re upgrading, [save the project and catalogue first](../NATIVE.md#upgrade-or-restore-the-desktop-app).

1. **Import** a card or folder. Choose where to save your photos and an optional second copy. **Check Import** previews the plan. **Copy and Verify** checks each file against the original.
2. **Cull** the imported folder, or use **Open Shoot** for photos already on disk. Pick a genre and adjust the target to see the estimated number of keepers. Check the rejects before you deliver.
3. **Review** opens your contact sheet in a local browser. Compare bursts, rate frames and open **Develop** for adjustments. Save your edits before ending the session.
4. **Deliver** JPEGs, selected originals, a gallery or a photo film. Click a star to set the minimum rating, or choose **Any** to include unrated picks.

Kehpt saves decisions with the shoot. Export XMP and CSV separately when you’re ready. Existing third-party sidecars are protected by default. Check your camera files and rating round trips in your usual editor before using this preview on a job.

You can [choose individual photos across pages and resume an interrupted selection](studio.md#desktop-selection-in-rc-10) in the desktop app. You can also [import a list through the CLI](studio.md#import-a-selection-and-resume-it).

On Mac, the [menu bar assistant](../NATIVE.md#card-suggestions) watches for camera cards while Kehpt is running. It suggests destinations and a date layout from successful imports. Nothing copies until you confirm. Pause suggestions or forget remembered choices in **Import → Card assistant**.

### Compare a frame and refine the edit

Use the arrow keys to move between frames. Press **S** to compare a burst, **E** to develop the active frame and **Esc** to return to its place in the grid.

In Develop, press **B** to see the original beside your edit. Press **P** to hide the inspector or **F** to hide the filmstrip. Save your edits before moving to another frame. [See the workspace guide](../NATIVE.md#desktop-workflow).

You can also [review an XMP preset](../NATIVE.md#import-a-camera-raw-preset), [learn a colour style](../NATIVE.md#learn-a-colour-style-from-examples) and [repair small distractions](../NATIVE.md#remove-a-spot-or-small-distraction).

### Share a proof gallery

Send a copy of `index.html` with the proof JPEGs in the same folder. Keep `manifest.json` with your own copy. Clients can open the gallery offline, mark favourites and choose **Save list**. In Deliver, choose **Load client favourites** to render their picks without changing your ratings.

You can also [collect print and digital requests](../NATIVE.md#collect-print-and-digital-requests) with a price list and verify the returned quote. Payments and printing are separate.

### Find a shoot later

Scan a drive in **Library** to browse cached previews after you unplug it. Choose a deep scan to record file hashes before moving a drive. If you move a shoot or change drives, follow the [steps to reconnect your files](../NATIVE.md#move-a-shoot-or-reconnect-a-drive).

Kehpt includes an optional [read-only cloud browser](../NATIVE.md#browse-cloud-storage) for storage configured in rclone.

The review and editing pages run on your computer. A gallery is a folder you choose how to share. [Set up photo and speech search in Desktop](../NATIVE.md#set-up-photo-and-speech-search-in-desktop) and index a few files at a time. [Optional models and local tools](../NATIVE.md#format-and-model-dependencies) are installed separately.

[Video tools](../NATIVE.md#work-with-video) support offline clip previews, live SDR colour comparison and stabilised MP4 review copies. Indexing and conversion require FFmpeg and FFprobe.

[More in RC 9](../NATIVE.md#editing-and-library-tools) includes [RAW and JPEG pairing](../NATIVE.md#review-raw-and-jpeg-together), [subject mask refinement](../NATIVE.md#adjust-part-of-a-photo-with-local-masks), exact duplicate detection on disconnected drives and 3D LUT previews. Organise [People](../NATIVE.md#group-photos-by-person), browse the [offline Places map](../NATIVE.md#browse-a-drive-by-place) and [add searchable keywords to proofs](../NATIVE.md#make-proofs-searchable).
