# Studio and Library

In [Desktop RC 12](../README.md#downloads), choose **☰ → Import from Card…** for a transfer or **☰ → More tools → Classic Review and Studio** for Studio. See the [native guide](../NATIVE.md#desktop-preview) for installation. Photo content search and AI enhancement use separate local models and a compatible ONNX Runtime library.

## Desktop selection in RC 10

The [RC 9 installers](https://github.com/a45674567/kehpt/releases/tag/desktop-v0.5.0-rc.9) have whole-card desktop import and command-line selection. RC 10 adds the following desktop controls.

1. In **Import**, choose your source and switch from **All Photos** to **Selected Photos**. Click a checkbox or focus it with Tab and press Space. Click the image to enlarge it. You can still include a file whose preview is missing.
2. Use **Select Page** for a loaded page, or Shift-click another checkbox to extend a selection on that page. The count includes picks on other pages. Expand **Review Selected Files** to see the paths and remove individual picks. **Clear All** leaves you in selection mode with copying disabled. Switching modes clears your picks.
3. Choose the destination, optional second copy and file options. Run **Check Import**. Compare the photo count with the paired JPEGs and edits left on the card. Check again if you change the selection or settings.
4. Choose **Copy and Verify**. Kehpt checks the selected file contents and proposed destinations again before writing. If they changed, inspect the card and repeat the check. Keep all drives connected until verification finishes.

Picks stay in memory as you browse pages or switch tabs. A changed source or card hint clears the picks. Closing the app before copying loses an unsaved selection. Once copying starts, you can use **Resume** with the original card and destinations. Click **Choose Saved Selection…** and open the original `selection-…json` in the first attempt’s folder under `kehpt_import_logs`. Run **Check Import**, then **Resume and Verify**. The saved plan preserves the original filenames. Only use files from your own logs. If you see **Needs review**, keep the card and compare the skipped XMP edits.

## Changes in RC 9

See the [Develop guide](GREYCARD.md) for snapshots and scopes and [Open Media List handovers](oml/OML-HANDOVER.md) for verified exports.

### Import a selection and resume it

Use a UTF-8 text file with one photo path per line, relative to the card. Keep the original spelling and spaces. Include the photo, and Kehpt finds its XMP sidecars. These commands work from RC 9 onward.

```sh
printf '%s\n' 'DCIM/100NIKON/DSC_0042.NEF' 'DCIM/100NIKON/DSC_0042.JPG' > picks.txt
kehpt import CARD LIBRARY --backup BACKUP --select picks.txt --skip-paired-jpegs --dry-run
kehpt import CARD LIBRARY --backup BACKUP --select picks.txt --skip-paired-jpegs
```

In RC 10, a selected or resumed dry run returns `plan_id`. To require the same plan, add `--expect-plan ID` to the copy command, substituting the returned ID. A change in selected content, sidecars, pairing, duplicate status or target paths stops the copy. Extra unselected files alone do not change the plan ID.

Check the exclusions before confirming. A JPEG selected by itself stays in the import. When both members of an unambiguous pair are selected, the skip option leaves the JPEG and its JPEG-only XMP on the card. Shared XMP follows the RAW. A dry run creates no files.

Before copying, Kehpt saves a plan under `LIBRARY/kehpt_import_logs`. Keep the original `selection-…json` file and its name. To retry, use its path from `selection_manifest` with the same destinations. Use only plans from your own import logs. The checksum in the filename detects changes but does not authenticate the author.

```sh
kehpt import CARD LIBRARY --backup BACKUP --resume PLAN
kehpt verify-import SUMMARY --library LIBRARY --backup BACKUP
```

Use the latest attempt’s `summary.json` for verification. The plan fixes filenames and checks the bytes of all selected photos and sidecars before retrying. Additional photos on the card stay outside the job. A missing source, different photo or backup conflict stops the retry. Each attempt keeps a separate report. If an existing library edit cannot safely be reused, Kehpt leaves it untouched and reports `needs_review: true` and `completed: false`. Keep the card and compare the sidecars before deciding which edit to retain.

The contact sheet checks a hint from the folder, ordered filenames and sampled file metadata on page changes. A changed hint returns to page one and clears the focused photo. Two cards with identical metadata can share that hint. Only import verifies file contents.

### Review a shortlist and gather an album

Run `kehpt eval SHOOT PICKS --strict` on a fresh automatic cull. The grouping ceiling estimates the most reference picks the grouping rules allow before quota and stars. If two references share an ordinary burst, one is out of reach. A different winner can miss both. The report separates these as `group_limit_misses` and `other_misses`. Protected bracket members are exempt. Incomplete, manually changed or inconsistent results cannot support the estimate.

Album membership records the chosen file checksum when available. Rescanning a drive preserves that choice even if a filename now contains different bytes. Run a dry check before copying.

```sh
kehpt library gather ClientA OUTPUT --dry-run
kehpt library pin ClientA 42 --digest REVIEWED_SHA256
kehpt library gather ClientA OUTPUT
```

The dry check lists unresolved members together. Reconnect missing drives and rescan changed files. For a replacement or a membership created without a checksum, inspect the current photo before confirming the digest. Supply at least the first 12 hexadecimal digits. An album check that finds a conflict creates no output. Older builds cannot enforce these pins.

### Deliver client favourites

A new proof saves a private fingerprint in the shoot database for each issued photo. It covers resolved adjustments, repairs, local masks, style curves, LUT and camera profile. The comparison ignores output size. Keep that database with the shoot.

If edits changed or an older proof lacks a fingerprint, delivery pauses before creating a folder. Review the edit and choose **Deliver current edits** or **Cancel delivery**. In the CLI, repeat the same command with the displayed `--accept-changes` token. The token covers exactly the reviewed gallery, favourites and recipes. A changed original always blocks delivery. A matching recipe cannot guarantee identical pixels at different sizes or across decoder versions.

### Check fine detail and alignment

- AI detail previews now use the full export tile positions, neighbouring source pixels and blend weights. The preview processes only tiles that contribute to the padded crop.
- For a saved subject matte, **Follow colour edges** uses local foreground and background colours at the current render resolution. It requires no model download. Check highlights and transparent edges at export size. Paint and Erase still take precedence. Leave this off if the subject and background share colours. Earlier builds cannot read a matte saved with refinement enabled.
- HDR, fusion and focus stacks stop when the engine cannot establish a shift. For a fixed camera with verified framing, choose **Fixed tripod · skip alignment** or pass `--assume-aligned`. This also skips focus breathing compensation. Scene checks still run. The TIFF recipe and CLI output include an 8 × 8 overlap check for stacks and panoramas. Its warnings flag local changes or insufficient detail for visual review.

### Measure exact semantic search

Set `KEHPT_SEARCH_PROFILE=1` for a semantic query to print phase timings and vector counts to standard error. Encoder startup is included in preparation. Vector comparison time is included in SQL time. The diagnostic line omits paths, descriptions and embeddings. Compare `vectors` (photos scored) with `fullscan_steps` (SQLite steps through full table scans). A whole-library search can scan every vector. A small album should need only its members. Full scan steps do not measure physical disk reads.

```sh
KEHPT_SEARCH_PROFILE=1 kehpt library find --semantic --similar 42
cargo test --locked -p kehpt --bin kehpt seeded_catalogue_latency -- --ignored --nocapture
cargo test --locked -p kehpt --bin kehpt seeded_catalogue_file_latency -- --ignored --nocapture
```

The first benchmark uses an in-memory database. The second creates a temporary catalogue, closes it and reopens it read-only for each search type. Allow at least 400 MB of free temporary space for the default file test, including its write log. Each benchmark seeds 100,000 synthetic 512-dimensional vectors, mixing current and legacy encodings. Both check the top ten on repeated searches and count scoring calls. Set `KEHPT_BENCH_ASSETS` from 2,000 to 1,000,000 to vary the workload. The first query and ten warm queries measure this build on this machine. They do not measure text encoding, cold disk access or relevance to a photographer.

## Import and monitor jobs

Choose a card or drop a folder on Import. The first contact sheet starts filling while Kehpt counts the files. Use the arrows or Page Up and Page Down for the next 12 photos. Select a thumbnail to enlarge it and press Escape to return. An unreadable preview keeps its place in the sheet. Paging through an unindexed card can take time.

In **All Photos**, **Copy and Verify** covers the entire source, including photos outside the current page. In RC 10, **Selected Photos** covers only your picks across pages. Keep the card attached until verification completes. The progress area shows the current operation, elapsed time and counts when available. You can browse the sheet while copying. Studio renders have a separate **Stop** control.

Choose **Stop** during an import check, copy or verification. Keep the card and backup drive connected until the job reports **Stopped**. During a copy, Kehpt finishes verifying the current photo, sidecars and requested backup and keeps a partial log. For whole-card imports, repeat the import with the same destinations and options. For a saved selection use [Resume](#desktop-selection-in-rc-10) or the [command line](#import-a-selection-and-resume-it). Kehpt checks existing files and reuses verified copies. The new report includes existing sidecars that match the card byte for byte. If a photo is already in the destination and its sidecar differs or is missing, Kehpt leaves that location alone and reports a skipped sidecar. Check skipped edits against your card or backup before clearing it.

A stopped run is incomplete. Wait for a successful verification before clearing a card.

## Search by example and description

1. Scan a drive with photo previews and open **Library → Search, video & faces → Photo and speech search**. Choose **Download CLIP**, then choose a trusted ONNX Runtime shared library for this session. The status distinguishes verified models from runtime configuration. The first search or index job checks runtime compatibility.
2. Select **Index photo previews**. A batch can resume after previously completed photos. New entries store 512 half-precision values per image.
3. In **Browse library**, open a photo’s details and choose **Similar subjects**. Keep **Use reference** checked and enter a description such as *outdoors in warm evening light*. Add *empty room* to **Less like** to lower its rank. A negative phrase changes the order. A folder, drive or album filter determines eligibility.
4. Choose **Suggest keywords** on an indexed photo. Review the suggestions and add only the tags you select. These are catalogue labels. Kehpt leaves the original and its XMP files alone. The small vocabulary can miss subjects or propose irrelevant terms.

The index reads older 32-bit vectors alongside compact vectors. **Older photo indexes → Compact existing index** converts a batch without opening the original files or running the model. A converted vector uses 1,024 bytes instead of 2,048. SQLite can reuse the freed space. The database file may stay the same size. Back up a catalogue before conversion if you rely on an earlier version, which would need to rebuild those entries.

Choose **Save Search** after refining the results. Reopen it from the sidebar. The saved query includes the reference photo, descriptions and drive, folder, album or duplicate filters. Remove People and Places filters before saving. A disconnected drive can use the cached reference. If a mounted original disappears or its scan record changes, rescan and choose the reference again. A deep scan that adds a checksum can also require this step. Removing a search leaves photos alone.

```sh
kehpt setup --library-only --search
kehpt library model-status
kehpt library index-photos --drive Archive --batch-size 250
kehpt library index-photos --drive Archive --compact --batch-size 250
kehpt library find --semantic --similar 42 --negative "empty room" --save "Evening" "warm evening light"
kehpt library find --bin "Evening"
kehpt library suggest 42
```

## Review similar photos and faces

**Find similar copies** compares cached previews in batches. Pause and resume as needed. It looks for matching preview pixels or a close visual match, including quarter turns. Inspect both files using the comparison slider or arrow keys. A pair can have different metadata, resolution, RAW data or edits. Flat images and crowded groups can produce incorrect or missed matches. Use **Exact duplicates** for matching whole-file checksums from deep scans. There is no automatic deletion or change to import rules.

Choose **Dismiss Pair** to hide a false match. Choose **Undo** immediately or open **Dismissed** and use **Restore Pair** later. Restored pairs are eligible for ranking again. A new scan that changes either file or preview clears the decision. Exact checksum matches cannot be dismissed.

In **People**, name a reference face and inspect its suggestions. Confirm only unnamed matches you recognise. Reject a pair to hide it from that comparison, or hide an incorrect face detection altogether. Both actions can be reversed. A changed preview invalidates the associated detections. Ranking uses visual similarity of the face crops. Names require your confirmation. Use only media you have permission to analyse.

## Work in Studio

Open **Review → Open Studio**. A prior cull is optional. Drop originals onto Studio or use the file chooser. Choose one photo or a sequence. Reorder frames before entering exposure stops. The tool reads originals directly and does not apply the browser editor’s saved adjustments or custom camera profiles.

- **Develop** opens JPEG, TIFF and supported RAW files. Studio requests 16-bit linear RGB from LibRaw with automatic brightening off. Use the packaged decoder for RAWs that lack camera white balance. Studio stops if a standalone decoder lacks the fallback needed for the file. Exposure, detail and merges operate on linear floating-point RGB. Untagged JPEG and TIFF input is treated as sRGB.
- **Denoise**, **Enhance** and **2× size** use optional AI models. Choose a trusted ONNX Runtime library and select **Install both AI models** to fetch around 60 MB of verified weights from Hugging Face. See [model notices](../LICENSES-THIRD-PARTY.md#studio-models). Only setup downloads files. Inference runs locally on CPU. Large images can take hours. These models accept standard-range input and may invent textures. Inspect faces and fine details before delivery.
- **Fusion** combines detail across exposures for a display-ready result. **HDR** estimates radiance using shutter speed, aperture and ISO. If the metadata is missing or unreliable, enter stops in file order, for example `-2,0,2`. Positive numbers mean a brighter capture. Moving areas favour the reference frame.
- **Focus stack** combines sharp regions from a stationary scene at different focus distances. The first photo sets the framing. Bracket and focus alignment handle small horizontal and vertical shifts up to the smaller of 64 pixels or one eighth of the short edge. Kehpt also checks for a uniform change of up to 3% in magnification as you refocus. It uses this correction only if separate samples across the frame confirm the improvement. Hold exposure steady. Camera rotation, larger changes in framing, parallax and major subject movement can cause artifacts. Start with tripod sequences.
- **Panorama** joins a horizontal or vertical sequence in either direction. Keep moving in one direction. Use an ordered set of equally sized, rectified frames with at least 20% textured overlap and little drift perpendicular to the sweep. Exposure is matched to the first photo, overlaps are feathered and the result is trimmed to the area shared across the sweep. This translation-based stitcher cannot correct rotation or lens distortion or project a spherical panorama.

### Inspect alignment before export

With a [build from main](../README.md#build-from-source), open **Review → Open Studio** and choose a sequence for Fusion, HDR, Focus stack or Panorama. When the preview finishes, choose **Alignment** below it. Start with a pair marked **Check**. The first number identifies the reference for that comparison. Panoramas compare neighbouring frames.

- **Amber rings** mark spots where a nearby patch matched better. Look for doubled edges, moving subjects or parallax.
- **White crosses** mark weak matches. Check the area for changes in focus, exposure or texture.
- **Too little shared detail** means there were too few useful matches. Even a preview without warning marks can contain a bad seam. Kehpt checks up to 64 locations per pair and skips featureless areas. The counts cover the overlap, and only marks inside the final crop are drawn.

Click a mark or any point in the preview to inspect the merged pixels. **Inspect mark** opens the first visible shift, or a weak match if there are no visible shifts. **Inspect centre** also works when the reduced preview cannot align. **Larger area** switches from 192 to 384 pixels. Choose **Fit photo** to return to the selected pair. Drag the fitted image to see the first input frame.

A detail check processes the entire sequence at original resolution and then crops the merged result. It can take as long as an export. Use **Stop preview** to cancel. The fitted preview uses smaller inputs, so the final alignment can differ slightly. Changing settings or frames clears the previous check. Marks stay off the image and out of the saved TIFF recipe.

The first command returns preview marks in the JSON registration report. Each mark gives its kind and its position from 0 to 1 across and down the fitted image. The second command inspects a region centred 65% across and 40% down the full merge.

```sh
kehpt studio hdr --ev=-2,0,2 --preview -o fit.png dark.tif mid.tif bright.tif
kehpt studio hdr --ev=-2,0,2 --preview --patch=65,40 --patch-size=384 -o detail.png dark.tif mid.tif bright.tif
```

### Reopen a saved merge

With a [build from main](../README.md#build-from-source), open **Review → Open Studio → Reopen merge…**. Choose an HDR, exposure fusion, focus stack or panorama TIFF saved by Kehpt Studio. You can inspect the settings and recorded alignment checks without connecting the drive that holds the originals.

1. Select **Choose originals…** and choose every original file together, in any order. Kehpt compares the file contents with the checksums saved in the TIFF. You can move or rename photos. Changing even their embedded metadata will prevent a match.
2. Check the names in **Source frames**. **Load matched frames** replaces your current Studio selection and restores the order, merge type, stops, alignment option, exposure, detail and output precision. **Cancel** leaves the selection alone. The GPU setting stays local to this computer.
3. Adjust the result and choose **Save new TIFF…**. Kehpt checks the matched files again at full resolution. Choosing new inputs, changing merge type, reordering or removing a frame starts a new sequence and ends this check.

The TIFF stores hashes in capture order. It omits source paths and cannot recover missing originals. Keep the original TIFF with its embedded image description. Other editors may strip it. A checksum match confirms the selected files agree with that description. It does not authenticate the TIFF or its author.

New merges record which frame was the reference, offsets and exposure ratios for stacks, fitted focus breathing changes, and panorama placement and gain after trimming. For panoramas the offset is measured against the previous frame. For stacks it is measured against the reference. Earlier TIFFs can lack some of these diagnostics. Kehpt recalculates alignment when rendering, so preview size, renderer changes, RAW decoders and GPU differences can affect the result. Inspect the new TIFF before delivery.

The first command below reads the saved settings. The second matches the selected originals and reports their one-based input positions in saved order. The third writes a new image. Add `--gpu` to request GPU finishing.

```sh
kehpt merge-recipe master.tif
kehpt merge-recipe master.tif bright.dng mid.dng dark.dng
kehpt merge-recipe master.tif -o repeat.tif bright.dng mid.dng dark.dng
```

### Colour and detail

Choose **Pick grey** and click a midtone grey surface or select **Use centre**. **As shot** clears the correction. Avoid deep shadows and blown highlights. Kehpt takes the median of usable samples in a 9 × 9 region of the oriented original before cropping or resizing. It balances the channels while preserving the sampled luminance. The correction is applied in linear RGB after any AI pass. Choosing another photo clears the sample. A coloured target can introduce a cast.

**What the model sees.** Studio converts a RAW photo to RGB before inference. SwinIR reduces noise in rendered images. Real-ESRGAN can improve an image at the same size or enlarge it to twice the width and height. The default 4× model is reduced inside each tile. The [Develop Enhance roadmap](../ROADMAP.md#denoise-raw-details-and-super-resolution) covers future sensor-level denoising, Raw Details and larger originals. For existing Lightroom edits, see [Develop noise controls](LIGHTROOM.md#reduce-noise).

For **Denoise**, **Enhance** or **2× size**, lower **AI strength** to blend the result with the original in linear light. The default is 100%. At 0% the engine skips the model. Enlargement uses a Lanczos3 resize as its starting point.

Click a point on a single photo to inspect a 192-pixel source region with surrounding context. **Larger area** doubles the source region to 384 pixels. **Fill view** magnifies the detail. Hold the image to compare with the original and use **Fit photo** to choose a different region. AI previews run on the chosen area. Local model context can change the result slightly on full frames. Sequence previews use smaller images and can align differently from the final export.

**GPU finishing** opts into a WebGPU compute adapter for linear white balance, exposure, detail and HDR highlight compression. The app reports the adapter used, which can be a software implementation. Registration, blending and AI inference currently use the CPU. Leave the option off if the computer has no compatible adapter.

**Save new TIFF** always renders the full image to a new file. Use **16-bit sRGB** for normal delivery. In HDR mode this rolls off highlights. Use **32-bit linear** for a floating-point master that retains values above white. Both embed a colour profile and processing details with the source hashes. Original names, GPS data and camera metadata are omitted. The new TIFF is a separate photograph. Rescan its destination to catalogue it.

Keep an operation within 240 megapixels of combined input and at most 32 frames. Upscaling accepts up to 48 MP. A 24 MP image alone takes about 288 MB as linear RGB. Allow additional memory for decoding, merge buffers and model inference. **Stop** takes effect between processing units and before the new file is published.

```sh
kehpt studio develop --neutral=28,63 --exposure=0.7 --detail=0.25 -o print.tif photo.dng
kehpt setup --enhance
kehpt studio denoise --strength=0.6 --preview --patch=55,34 --patch-size=384 -o check.png photo.dng
kehpt studio enhance -o restored.tif scan.tif
kehpt studio upscale -o larger.tif crop.jpg
kehpt studio fusion -o balanced.tif dark.dng mid.dng light.dng
kehpt studio hdr --float --ev=-2,0,2 -o master.tif dark.dng mid.dng light.dng
kehpt studio focus -o stack.tif near.tif middle.tif far.tif
kehpt studio panorama --gpu --detail=0.15 -o sweep.tif left.tif centre.tif right.tif
```

For CLI inference set `ORT_DYLIB_PATH` to a trusted absolute shared-library path. An optional `--model` accepts a trusted ONNX graph with one float32 RGB NCHW input and output, in sRGB from 0 to 1. Denoise uses 1× output. Upscale accepts 2× or 4× and delivers 2×. Enhance returns the original dimensions. Model files are executable inputs. Never use a model supplied by a photo or its metadata.
