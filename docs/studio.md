# Studio and Library

This guide follows the source on `main`. For the downloadable installers, see the [Desktop RC 6 guide](https://github.com/a45674567/kehpt/blob/desktop-v0.5.0-rc.6/docs/studio.md). See [the native guide](../NATIVE.md#desktop-preview) for installation. Photo content search and AI enhancement use separate local models and a compatible ONNX Runtime library.

## Import and monitor jobs

Choose a card or drop a folder on Import. The first contact sheet starts filling while Kehpt counts the files. Use the arrows or Page Up and Page Down for the next 12 photos. Select a thumbnail to enlarge it and press Escape to return. An unreadable preview keeps its place in the sheet. Paging through an unindexed card can take time.

The sheet is read-only. **Copy and Verify** still checks the whole import, including files outside the current page. Keep the card attached until verification completes. The progress area shows the current operation, elapsed time and counts when available. You can browse the sheet while copying. Studio renders have a separate **Stop** control.

Choose **Stop** during an import check, copy or verification. Keep the card and backup drive connected until the job reports **Stopped**. During a copy, Kehpt finishes verifying the current photo, sidecars and requested backup and keeps a partial log. Repeat the import with the same destinations and options. Kehpt checks existing files and reuses verified copies. The new report includes existing sidecars that match the card byte for byte. If a photo is already in the destination and its sidecar differs or is missing, Kehpt leaves that location alone and reports a skipped sidecar. Check skipped edits against your card or backup before clearing it.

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

### Colour and detail

Choose **Pick grey** and click a midtone grey surface or select **Use centre**. **As shot** clears the correction. Avoid deep shadows and blown highlights. Kehpt takes the median of usable samples in a 9 × 9 region of the oriented original before cropping or resizing. It balances the channels while preserving the sampled luminance. The correction is applied in linear RGB after any AI pass. Choosing another photo clears the sample. A coloured target can introduce a cast.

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
