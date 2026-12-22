# Synthetic rehearsals for roadmap item 08

These are three local exercises on one Linux system. They use generated inputs and the kit's own implementation. **The external handover milestone remains open.** There was no outside team, clean-machine exchange, cross-platform trial or 50–100 GB project.

## Reproduce

From the kit root on POSIX, use Python 3.10+ and run the following commands. The rendering test uses the supplied `tests/render_mlt.py`. It requires `melt`, `ffmpeg` and `ffprobe` in `/usr/bin` or `/bin`, the FFmpeg lut3d and subtitles filters, and a usable font. The script takes no project arguments. It works offline in fresh temporary directories.

```sh
python -B rehearsals/run.py
python -B -m unittest discover -s rehearsals -v
```

[expectations.json](expectations.json) records the required file sets and timing separately from the generated manifests. [results.json](results.json) captures a successful run, the expectations digest, file hashes, timing, software versions and selected copy outcomes. The runner stops on a failed condition. It emits a success report only after comparing exact paths, recovery receipts and every byte with the source fixtures. The empty discrepancy lists describe those successful comparisons. Regression tests also inject a same-size substitution and an extra file to test the comparison itself. Rendering hashes can differ across versions and font installations.

| Selection | Required result | Observed |
| --- | --- | --- |
| Photo B | Raw sample plus its XMP | 2 files · 470 bytes |
| Preview B | PNG alone, with no original storage mapped | 1 file · 74 bytes |
| Editorial cut B | Cut, B movie, WAV, SRT and CUBE | 5 files · 109,815 bytes |
| Migrated master | Master plus notes from second store | 2 files · 2,621,466 bytes |

## What each rehearsal demonstrates

**Photography.** Two cards contain identical filenames but different 16 × 16, eight-bit RGGB Bayer sample arrays, XMP labels and generated PNG previews. The run rebuilds a six-entry inventory from the offline manifest and retrieves the preview before writing either original to the shelf. Substituting card A's equally long raw data at B's path must fail without publishing an output. The correct mapping restores only B and its sidecar. This tests identity and selection. It does not test a proprietary RAW decoder, embedded metadata or camera card ingest.

**Editorial.** The scanner checks two one-second MLT cuts with different card references. Only the pinned card B cut is selected and rendered. Its caption and look files are explicit manual requirements. MLT reopens the original and restored edits at 320 × 180, 24 fps. Their 24 decoded frames and 48,000 PCM samples must agree. Separate picture and audio controls discriminate between both cards and between the external 220 Hz tone and camera audio. A separate FFmpeg finishing pass applies the CUBE look and SRT captions to both renders. The look must change the picture. Captions must change exactly zero-based frames 6 through 17. Final RGB bytes must agree. The comparison baseline is the synthetic source render on this host. No human approval or automatic discovery of the finishing files is claimed.

**Archive migration.** The old store has an unsupported object version and unrelated current bytes at the same key. Old-only recovery must fail. A child revision preserves asset, representation and old copy identities while adding new copy IDs for the second store. A deliberate interruption after one MiB of a local transfer leaves a partial master. Restoring that copy must fail without publication. The runner preserves the partial file, restarts the transfer from byte zero against a protected synthetic source, verifies the replacement, then recovers the complete selection with both stores mapped. The old version remains explicitly unchecked. This demonstrates a safe full retry. No remote object version, provider API, process crash or byte-range resumption was exercised.

The byte totals count verified output payloads. They exclude repeated reads, intermediate rendering and transport overhead. These fixtures cannot measure real operator effort, retrieval latency, costs, or improvement over a team's existing workflow.
