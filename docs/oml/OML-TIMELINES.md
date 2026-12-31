# Hand over a saved edit

Use the Rust `oml-convert` tool to find media referenced by an edit, make an Open Media List 0.5 package and check a recovered OTIO folder. It works offline without Git, Python, an editor or a decoder. The same three commands are available under `kehpt oml convert`. A Blender project requires a separate trusted report from Blender.

## Try the two-card example

Card A and card B both contain a file called `C0001.MP4`. The edit uses the video on B and separate sound. In the extracted Linux bundle, run the following commands.

```sh
tool="$PWD/oml-convert"
data="$PWD/examples/complete/data"
work=$(mktemp -d)
"$tool" scan "$data/cut.otio"
"$tool" discover "$data/cut.otio" "$work/handover" --paired-xml
"$tool" audit "$work/handover/complete" --select data/cut.otio \
  --paired-xml --list "$work/handover/offline/Project.ml"
```

When building from the repository root, use `cargo build --locked --release -p oml-convert` and set `tool="$PWD/target/release/oml-convert"` and `data="$PWD/standards/open-media-list/examples/complete/data"` first.

The first command lists `B/C0001.MP4` and `sound/tone.wav`. The second copies the selected edit, video, sound and requested `B/C0001.XML`. The final command checks that the edit and the declarations agree and that those local files are present. In this example, the offline recipient needs 108,891 bytes from the shelf. No file from card A is selected.

| Output | What it contains |
| --- | --- |
| `complete/Project.ml` and `complete/data/` | The initial revision and all gathered files, including available alternatives |
| `offline/Project.ml` and `offline/data/` | A child revision with the edit embedded and media referenced through the `shelf` alias |
| JSON receipt | Coverage, gaps, skipped alternative indices, checked file count and the offline recovery plan for the edit |

Project and file identifiers persist between the two revisions. Each copy has its own identifier. The converter reads back staged bytes before recording verification. The `complete` directory name describes the layout. **Check the receipt before relying on the package.** A partial scan can still produce both directories.

## Restore and check the result

The bundled tool can restore and audit the edit from the previous example.

```sh
"$tool" recover "$work/handover/offline/Project.ml" --out "$work/recovered" \
  --select data/cut.otio --store "shelf=$work/handover/complete/data" \
  --audit --paired-xml
```

See [offline packages](OML-PACKAGES.md) for the receipt and verification rules. The full `kehpt` CLI also supports resumable restores and a dry run. Build it from source with `cargo build --locked --release -p kehpt`. The three-executable Studio bundle includes `oml-convert` and omits the full desktop engine. Use the same `work` directory as above and point `engine` at the built executable.

```sh
engine="$PWD/target/release/kehpt"
"$engine" oml restore "$work/handover/offline/Project.ml" "$work/restored" \
  --select data/cut.otio --store "shelf=$work/handover/complete/data" \
  --audit --paired-xml
```

The restore checks media sizes and hashes, reads the selected edit independently and rejects an omitted sound or sidecar even if the manifest seal is valid. The audit also runs during `--dry-run`. When using `--expect`, keep the same selection and audit flags. A resumed restore can include already verified destination files.

A standalone `audit` checks the presence of regular, nonempty active files relative to the selected edit. With `--list` it also checks the edit's role and SHA-256, then compares required paths against the selection in that list. A local file cannot hide a missing dependency in the list. Use `kehpt oml verify` or restore for full media hashes. An audit of the offline folder itself will report missing media until the shelf files are restored.

## Supported inputs and limits

- **OTIO** accepts up to 8 MiB of JSON, 64 levels, 250,000 values including object keys and 128 characters per number. The scanner reads Timeline.1, nested stacks and tracks, gaps, Clip.1 and Clip.2 external references. An active reference wins over an alternative anywhere in the edit. An unknown key leaves all candidates inactive. Unsupported items, effects, markers, custom metadata and disabled clips require review. The audit repeats active selection in a second traversal.
- **MLT** accepts up to 1 MiB of UTF-8 XML. It recognizes flat, aligned avformat producers and one final tractor. It rejects XML entities, comments, processing instructions and declarations beyond an optional XML 1.0 header. Playlists, effects, other services and unaligned cuts require review. The scanner can report MKV candidates. The handover profile does not gather MKV.
- **Blender** accepts a local `.blend` file plus `--blender-report REPORT.json`. Use the [Blender 4.3 VSE adapter](../../standards/open-media-list/adapters/blender/README.md) in a trusted environment. The exporter checks the report's SHA-256 against the blend file. Only the external adapter runs inside Blender. The digest binds the report to those bytes and cannot establish who authored the report or whether every strip was inspected.
- **Gathering** accepts up to 4,000 distinct targets and only portable relative paths to MP4, MOV, WAV, MP3, FLAC, PNG, JPG or JPEG files. `--paired-xml` adds the uppercase same-stem XML companion for each active MP4 or MOV. Available, supported OTIO alternatives are included in the package and excluded from the active restore. Skipped alternative indices start at one.
- **Privacy and safety**. A raw `scan` result may contain private URLs or paths. Keep it local. The tool never follows URLs or starts an editor. Only gather from a trusted, stable folder whose media you are allowed to copy. An edit can name other files under that folder. Inspect the receipt and both the original edit and the copied material before sharing. Choose an unused destination outside the edit folder. Linked inputs, empty media and invalid metadata can block publication. Supply `--name` and `--terms` to record the project name and rights.

Exit status 0 means the requested check passed within the supported profile. Status 2 means a scan found issues or discovery wrote a partial or unknown result. Status 1 indicates a failed audit or operation. For a failed audit, inspect the JSON report on standard output. Parse and I/O errors go to standard error. Full coverage is a statement about supported references. Test playback in the recipient's editor before retiring originals.

## Reproduce the evidence

```sh
cargo build --locked -p kehpt -p oml-convert
cargo test --locked -p oml-convert --test timeline
python3 -B -S integrations/oml/test_timeline.py -v
python3 -B integrations/oml/check_timeline_media.py --blender
```

The last command additionally needs OpenTimelineIO, MLT, FFmpeg, FFprobe and Blender. Omit `--blender` to exercise only OTIO and MLT. The [comparison suite](../../integrations/oml/test_timeline.py) runs native commands with an empty PATH. The [editor checks](../../integrations/oml/check_timeline_media.py) use controlled synthetic fixtures and installed editors. [Recorded output](OML-TIMELINE-CHECKS.txt) covers Linux x86-64, OpenTimelineIO 0.18.1, MLT 7.30.0, FFmpeg 7.1.5 and Blender 4.3.2.

Both OTIO key choices matched the library. The original and recovered MLT renders matched byte for byte across 24 decoded frames and 48,000 mono samples. A separately authored Blender project was packaged in Rust, recovered by the independent Python reader and reopened after removal of the source and package folders. All 24 frame hashes and audio matched. The checks rejected a stale Blender report, an unsupported overlay for full recovery and a substitute movie with the same filename. These trials do not qualify arbitrary timelines or commercial editor integrations.
