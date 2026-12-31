# Find a moment and export reviewed metadata

This guide covers the optional local Studio tools on Linux. The original media and Open Media List 0.5 file remain unchanged. A recipient can read a package without Studio, Git or a network connection. Shared views, preview renditions and frame maps stay in the private workspace.

## Try it with the supplied clip

Use Python 3.11 or newer with the [Studio dependencies](../../services/studio/README.md), FFprobe and FFmpeg with libx264 and AAC. Install ExifTool for embedded photo tags. The example uses the two-shot synthetic clip included in the source tree. Run from the repository root in a shell with the environment activated.

```sh
VAULT="$(mktemp -d)/workspace"
studio_local() { python3 services/studio/studio.py --vault "$VAULT" "$@"; }
REV=urn:uuid:011f079f-36a8-438f-a5e0-e56b057600c3
FILE=urn:uuid:16c27a45-bb89-48f0-8e4c-3efb8b2bb55b
studio_local publish examples/oml-review/Project.ml
studio_local index "$REV"
studio_local annotate "$REV" "$FILE" examples/oml-source/metadata.json
studio_local metadata "$REV" "$FILE"
studio_local search "$REV" --query timing --fields fid kind start_ms body
studio_local locate "$REV" "$FILE" 3200 --png Timing.png
```

The caption begins at 3,200 ms. The lookup reports the frame displayed at that instant, its original timestamp and the two content hashes. The optional PNG comes from decoding the verified original in presentation order. It can take time on long clips. Choose a new file outside the workspace.

## Control the CSV

**Local search and ordinary CSV export can contain private data.** Use a shared view for a delivery. The first command below previews the exact values and their sources. After reviewing them, replace `TOKEN` with the returned `planToken`. No command here sends data.

```sh
studio_local share-fields "$REV" "$FILE" --fields custom.project custom.approved width height
studio_local share-fields "$REV" "$FILE" --fields custom.project custom.approved width height --expect TOKEN
studio_local search "$REV" --shared --save Delivery --fields fid custom.project custom.approved width height
studio_local search "$REV" --view Delivery --csv Delivery.csv
studio_local share-fields "$REV" "$FILE" --clear
studio_local search "$REV" --view Delivery
```

Each confirmation replaces the allowed fields for that file and revision. Editing an approved value, its type or origin invalidates that approval set. A saved shared view retains its mode on reopening and rechecks current approvals before searching. Hidden fields and transcript text cannot produce a shared hit. After clearing the only approved file above, the view returns no rows. Existing exported files are unaffected. Review exports before sending them.

- Approvals are workspace-wide for each file and revision. Every shared view may use those approved columns. Keep different disclosure audiences in separate workspaces. Shared views grant no browser or original-media access. An operator can separately [invite a client to view selected approved fields](OML-DELIVERY.md).
- Shared columns may include the public file ID, approved title, description, credit, rights, rating, timecode, technical dimensions, duration, frame rate, mode, codec and named scalar custom fields. Review free text and custom field names for personal data. The ID can correlate records across deliveries.
- Shared views exclude raw tags, source paths, filenames, capture time, creator, camera, GPS tags, conflict details, captions and internal database fields. The CSV guard prefixes formula-like strings with an apostrophe. It never rewrites embedded metadata in an original. A full package or `handover` still contains the original bytes.
- `annotate` replaces the local overrides, custom fields and non-shot segments for one file. Use the [sample JSON](../../examples/oml-source/metadata.json). An optional `metadata` object can contain text properties and an integer rating from −1 to 5. Example fragment `"metadata": {"title":"Sequence A","rating":4}`. Keep the rest of the annotation file when making a change.

## Resolve conflicting tags

An explicit operator override wins. Otherwise the first nonempty candidate in the [property table](../../services/studio/catalogue.py) wins. A missing extractor leaves its fields unavailable. No metadata is written back to a camera file.

| Field family | Priority after an override |
|---|---|
| Title, description, creator, rights | XMP, then IPTC, then the corresponding IFD0 field |
| Rating and credit | XMP, then IFD0 for rating or IPTC for credit |
| Capture timestamp and camera | Native EXIF or IFD0, then XMP |
| Timecode label | FFprobe video stream, container, then available XMP timecode |

Local views support columns such as `meta.creator`, `source.creator`, `conflict.creator` and `custom.project`. The `metadata` command lists alternatives. Conflict flags compare extracted values directly. Time zones, localized text and differently formatted dates are not reconciled. A timecode tag is a descriptive label. Presentation timestamps drive frame lookup.

## Check retries and frame timing

Rerun `index` on existing pilot workspaces before inviting reviewers. Older renders lack integrity records. The current recipe renders the first video and optional first audio track, strips mapped stream and container tags, and produces a poster, H.264 proxy, waveform when applicable and shot list. Use trusted media with local decoders. These controls cannot remove visible or audible personal information.

Studio compares original and proxy frames in presentation order. Counts must match, timestamps must increase and relative timing must stay within one proxy clock tick. It separately checks the initial timeline offset. Delayed audio is measured from the first video frame. The permitted change is one AAC frame plus two milliseconds for container rounding. This check concerns stream starts only. It cannot establish sample-level sync throughout a recording.

The private frame map stores two signed 64-bit ticks per frame plus rational stream time bases in the render record. The lookup uses the last presentation timestamp at or before the requested millisecond. Frame indices start at zero. Out-of-range requests, changed maps and changed proxies fail. The first review read verifies a render hash. Subsequent range requests in that process reuse verification while the file identity, size and change timestamps agree.

The index reports `indexed`, `reused` and `failed`. A failed decoder produces exit code 2 after other files have been attempted. Resolve the failure and repeat `index`. Verified completed files are reused. Interrupted encodes start over for that one file. The cache is disposable. Original packages are verified before indexing. There is no claim of resumable encoding within a clip or support for every camera codec.

## Measure search on a labelled job

```sh
python3 services/studio/evaluate.py --vault "$VAULT" --labels examples/oml-source/labels.json --runs 20
python3 services/studio/evaluate.py --synthetic --runs 20
```

The synthetic run requires the built Rust CLI. Set `KEHPT_BIN` when using a custom target folder. For a real job, prepare a private [answer key](../../examples/oml-source/labels.json) independently of the results. Use a text `query` or the file ID `reference` with `at_ms` for a visual query. Exclude the reference file from its own answers. Each relevant moment needs a file ID and exact indexed start in milliseconds. Visual matching ranks 8×8 RGB samples of at most 120 shot starts per video. Evaluation examines up to 1,000 visual candidates and excludes the reference.

Precision at five counts distinct relevant moments in the first five ranks and divides by five. Missing ranks score zero. Recall at five divides by all labelled relevant moments. A single relevant hit on a one-answer job therefore scores 0.2 precision and 1.0 recall. One warm-up per query precedes timed runs. The reported nearest-rank latency percentiles include local search and visual reference decoding. They exclude indexing, answer checks and PNG generation. Frame-map lookups validate the returned times separately.

### Results from the Linux pilot

The eight clips were generated by FFmpeg. Each had two solid-colour shots and seven clips had synthetic speech and caption labels. Four distinct queries ran 20 times each. The same cases guided the ranking fix, so these are regression checks. Independently labelled production footage is still needed.

| Method | Mean precision at five before | After | Median after | 95th percentile after |
|---|---:|---:|---:|---:|
| Text | 0.90 | 1.00 | 0.434 ms | 1.551 ms |
| Shot colour | 1.00 | 1.00 | 59.361 ms | 75.057 ms |

Whole-word hits for “sea” now precede “season”. Partial matches remain available. The [measurement record](OML-SEARCH-CHECKS.json) includes query-level scores. All 20 top-five time lookups succeeded. This small run cannot predict speed or relevance for a large library.

A separate 41-frame variable-rate MOV had a two-second origin and delayed audio. Both boundaries of all 41 display intervals matched the generation script at millisecond resolution. At 1,110 ms the proxy displayed frame 25, starting at 1,080 ms. Its original presentation time was 3,080 ms. The PNG matched an independent FFmpeg seek. Source and proxy audio starts relative to video were 328 ms and 306 ms. The 22 ms difference falls inside the 23.33 ms acceptance bound at 48 kHz. The test also stopped a running encoder, recovered its job, rejected altered outputs and kept an earlier version after a colour change.
