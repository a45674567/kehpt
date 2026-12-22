# Recover a cut offline

Open Media List 0.5  ·  Quick start  ·  Python 3.10+ on POSIX

## 1  Inspect the list

Extract the kit. Open a terminal in its top folder. This example needs no Git, DataLad, network or additional Python packages. Treat a shared `.ml` file as data. Check the sender and obtain permission to read the media separately.

```sh
python3 tools/oml.py validate examples/Two-Cards.ml
python3 tools/oml.py plan examples/Two-Cards.ml --select data/cut.otio
```

Expect four files and 114,265 bytes. The plan reads only the list. The folder `examples/complete/data` acts as the authorised store named `media`.

## 2  Recover and check

Use a new output name under a trusted directory. Keep source and destination stable. Run this as one command with the line continuations shown.

```sh
python3 tools/oml.py recover examples/Two-Cards.ml \\
  --select data/cut.otio --store media=examples/complete/data \\
  --audit --paired-xml --out restored
```

| Look for | What it means |
|---|---|
| Four verified and four staged entries | The source bytes and destination readback matched the list. |
| `audit.ok` is true | The supported OTIO edit’s active targets and the requested uppercase XML companions were present. |
| `editor` is `untested` | No editor opened the cut. Check playback separately. |

The new folder contains `data/cut.otio`, `data/B/C0001.MP4`, `data/B/C0001.XML` and `data/sound/tone.wav`. Card A remains outside this selection.

## 3  Handle gaps safely

Exit 1 means the operation failed. Inspect the JSON error and any earlier checks. Exit 2 from planning or verification means there are gaps or unchecked files. Obtain the correct media or corrected list. Keep the originals. Never substitute a clip by name alone.

For a single self-contained still, run the following command without edit checks.

```sh
python3 tools/oml.py recover examples/still/Project.ml --out still-copy
```
