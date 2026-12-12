# Fixxer

**Open-source AI photo culling — runs entirely on your Mac.**

Fixxer analyzes your RAW or JPEG shoot, groups bursts, scores sharpness, exposure, and blinks, picks the best frames, and writes XMP sidecar files that Lightroom Classic and Capture One read automatically.

No subscription. No cloud upload. No black box.

---

## How it works

1. Point Fixxer at a shoot folder
2. Choose a genre (wedding, portrait, sport, etc.)
3. Fixxer scores every image and selects the best frames
4. XMP sidecar files are written alongside your originals
5. Open Lightroom or Capture One — picks appear as flags and star ratings

---

## Requirements

- macOS (Apple Silicon or Intel)
- Python 3.10+
- [Homebrew](https://brew.sh) (for installing dependencies)
- exiftool

---

## Installation

### 1. Install Homebrew (if not already installed)

```bash
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
```

Follow the prompts. If it asks you to add Homebrew to your PATH, do that now, then close and reopen Terminal.

### 2. Install Python, exiftool and pipx

```bash
brew install python exiftool pipx
pipx ensurepath
```

Close and reopen Terminal after `pipx ensurepath` so the new PATH takes effect.

### 3. Install Fixxer

```bash
pipx install git+https://github.com/a45674567/fixxer.git
```

`pipx` puts Fixxer in its own environment and adds the `fixxer` command to your PATH automatically — no manual PATH editing, and it works with any Python version.

> Prefer plain pip? `pip3 install git+https://github.com/a45674567/fixxer.git` also works, but you'll need to add Python's `bin` folder to your PATH yourself.

### 4. Download the face detection model

```bash
fixxer setup
```

Downloads MediaPipe's FaceLandmarker model (~3 MB). Run once while online. If skipped, Fixxer falls back to a lighter detector — culling still works either way.

### 5. Verify

```bash
fixxer --version
# fixxer, version 0.3.0
```

### Updating

```bash
pipx upgrade fixxer
```

---

## Usage

### Guided mode (recommended for first use)

```bash
fixxer
```

Walks you through folder selection, genre, and target count interactively.

### CLI

```bash
fixxer cull ~/Desktop/MyShoot --genre wedding --target 20
```

Shot with two bodies whose clocks disagree? Tell Fixxer how far one is off so a burst taken on both is grouped together:

```bash
fixxer cull ~/Desktop/MyShoot --time-offset "R6=-20"
```

The offset is in seconds, can be repeated for more cameras, and is used for grouping only; your files' capture times are never changed. See [Two cameras, two clocks](#two-cameras-two-clocks).

**Available genres:** `general` `wedding` `portrait` `event` `sport` `landscape` `documentary`

### Browser review UI

```bash
fixxer review ~/Desktop/MyShoot
```

Opens at `http://localhost:7842`. Press **K** to keep, **R** to reject. Click **Export XMP** when done.

Open any frame and a filmstrip of the other shots from the same burst appears underneath, so you can compare near-duplicates without leaving the lightbox. Your keep/reject decisions are remembered: re-running `fixxer cull` never overwrites them.

### Other commands

| Command | What it does |
|---|---|
| `fixxer status ~/Desktop/MyShoot` | Show project stats and scoring summary |
| `fixxer export ~/Desktop/MyShoot` | Re-write XMP files after making review changes (leaves sidecars Fixxer didn't write alone) |
| `fixxer import /Volumes/EOS_DIGITAL ~/Photos/Library` | Copy a card into date folders, verified, with an audit log |
| `fixxer eval ~/Desktop/MyShoot ~/Desktop/Delivered` | Score Fixxer's picks against the frames you actually kept |
| `fixxer copy-picks ~/Desktop/MyShoot /Volumes/Drive/Picks` | Copy keepers elsewhere, verified by SHA-256 |
| `fixxer stats ~/Desktop/MyShoot` | Cameras, lenses, focal lengths and ISO, with keep rates |
| `fixxer config` | Show your config file and the defaults in effect |
| `fixxer setup` | Download or refresh ML models |

---

## Checking Fixxer against your own picks

Fixxer's culling is only useful if it agrees with you. After you've finished a shoot, point `fixxer eval` at the frames you actually delivered:

```bash
fixxer cull ~/Shoots/Wedding --genre wedding
fixxer eval ~/Shoots/Wedding ~/Shoots/Wedding_Delivered
```

The second argument can be a folder of your exported picks (matched by filename, so a delivered `IMG_0042.jpg` matches the original `IMG_0042.CR3`), a CSV with a `filename` column (and an optional `keep` column), or a text file with one filename per line.

You get precision (of Fixxer's keeps, how many you also kept), recall (of your keeps, how many Fixxer kept) and a burst-aware recall that doesn't count a miss if Fixxer kept a different frame from the same burst. It also lists the frames it got most wrong, which is the fastest way to see what to tune. Add `--json` for machine-readable output.

## Importing from a card

```bash
fixxer import --list-cards
fixxer import /Volumes/EOS_DIGITAL ~/Photos/Library --dry-run
fixxer import /Volumes/EOS_DIGITAL ~/Photos/Library --backup /Volumes/Backup/Cards
```

Files each photo into a folder named for its capture date (`Library/2024-03-05/IMG_0001.CR3`; use `--folder-format '%Y/%Y-%m-%d'` for nested folders). Every file is copied to a temporary name, hashed with SHA-256 and compared with the source before it is put in place, and a mismatch stops the run. Anything already in the library (same content, wherever it's filed) is skipped, so importing the same card twice is safe. A file that would land on an existing name with different content gets a numeric suffix; nothing is overwritten. XMP sidecars come along with their photos.

Every run writes `fixxer_import_logs/<run>/` in the library with a scan manifest, a copy log and a summary.

**Fixxer never deletes, moves or changes anything on the card, and there is no option to.** Check the audit log, then clear the card in your camera.

RAW capture dates are read with `exiftool` when it is installed; without it Fixxer falls back to the file's modified time.

## Your Lightroom edits are safe

If a photo already has an `.xmp` sidecar that Fixxer didn't write (Lightroom keeps your develop settings there), `fixxer export` and `fixxer cull` leave it alone and tell you how many were skipped. To replace them anyway:

```bash
fixxer export ~/Desktop/MyShoot --overwrite-sidecars
```

Each replaced sidecar is first backed up to `<name>.xmp.fixxer-bak`, and the backup is verified before the original is touched.

## Maybe frames

Frames that only just miss the cut are labelled yellow (Maybe) instead of rejected, so the near misses are easy to find in Lightroom and in the review UI's Maybe filter. `--maybe-margin` sets how close counts as "just misses" (default `0.05`); `0` turns the tier off. `fixxer copy-picks --maybes` copies them into a separate `Maybe/` folder.

## Two cameras, two clocks

Burst grouping depends on timestamps, and two bodies on one shoot rarely agree. If the second camera's clock runs 20 seconds fast:

```bash
fixxer cull ~/Shoots/Wedding --time-offset "R6=-20"
```

`CAMERA` matches the camera name case-insensitively, either whole or in part (`R6` matches `Canon EOS R6`). Use it more than once for more cameras. A name that matches no camera in the shoot is reported as a warning; a name that matches one camera ambiguously is an error. Offsets are for grouping only: stored capture times, XMP files, renaming and scene folders keep each camera's own clock. Changing an offset, or the pHash/time-window settings, rebuilds the groups on the next run.

## Delivering your picks safely

```bash
fixxer copy-picks ~/Shoots/Wedding /Volumes/Drive/Wedding_Picks --tiers
```

Copies each kept frame (and its XMP sidecar) to the destination. Originals are never moved or changed. Every file is hashed with SHA-256 before and after copying, and a mismatch stops the run immediately. A `fixxer_delivery.json` manifest records each file and its hash. Re-running is safe: files already delivered are skipped, and an existing file with different content is never overwritten.

- `--tiers` sorts copies into `Tier_A` (4–5 stars), `Tier_B` (3 stars) and `Tier_C` folders
- `--by-scene` sorts copies into `Scene_001`, `Scene_002`… folders; a new scene starts after a gap of `--scene-gap` seconds (default 300)
- `--rename "{date}_{seq}_{name}"` renames the copies (tokens: `{name} {seq} {scene} {date} {time} {camera} {star} {tier}`); originals keep their names and sidecars follow
- `--maybes` also copies Maybe frames, into a separate `Maybe/` folder
- `--dry-run` shows what would be copied without copying anything

## Config file

Set your usual defaults once in `~/.fixxer/config.json`:

```json
{ "genre": "wedding", "target": 20, "workers": 8 }
```

Supported keys: `genre`, `target`, `count`, `workers`, `score_workers`, `phash_threshold`, `timestamp_window`, `maybe_margin`. Environment variables (`FIXXER_GENRE`, `FIXXER_TARGET`, …) override the file, and command-line flags override both. Run `fixxer config` to see what's active.

---

## Genre scoring weights

Different genres prioritise different image qualities. Fixxer adjusts its scoring accordingly.

| Genre | Sharpness | Exposure | Blink penalty | Expression |
|---|---|---|---|---|
| `wedding` | medium | medium | **high** | low |
| `portrait` | **high** | medium | **high** | — |
| `event` | medium | medium | medium | medium |
| `sport` | **high** | medium | low | low |
| `landscape` | **high** | **high** | none | none |
| `documentary` | low | medium | medium | **high** |
| `general` | medium | medium | medium | low |

> Sport uses a low blink penalty — closed eyes mid-action are expected and shouldn't cost a frame. Landscape ignores faces entirely.

---

## Importing into Lightroom Classic

1. Run `fixxer cull` on your shoot folder
2. In Lightroom: **File → Import Photos and Video** and import as normal
3. Filter by **Flagged** or **3+ stars** to see Fixxer's picks

**Already imported?** Select all photos → **Metadata → Read Metadata from Files**

## Importing into Capture One

XMP sidecars are read automatically for DNG files. For other RAW formats, use **File → Import XMP** or enable XMP reading in your session settings.

---

## What Fixxer writes to your folder

```
MyShoot/
├── IMG_0001.CR3
├── IMG_0001.xmp          ← star rating + pick flag
├── fixxer_selections.csv ← full scoring report
└── .fixxer.db            ← project database (delete to reset)
```

Fixxer never modifies your original image files.

---

## Files must be local

Images in iCloud, OneDrive, or Google Drive must be downloaded before culling.

In Finder: right-click the shoot folder → **"Always Keep on This Device"** and wait for the sync to complete.

---

## Troubleshooting

**`zsh: command not found: fixxer`**
Run `pipx ensurepath`, then open a new Terminal window.

**"No supported image files found"**
Check the folder path and confirm files are downloaded locally — not cloud stubs.

**Files on iCloud/OneDrive show I/O errors**
Right-click the folder in Finder → "Always Keep on This Device".

**Review UI shows "Failed to load project"**
Run `fixxer status /path/to/shoot` to confirm the cull completed successfully.

**Most images show "no faces" on a shoot with people**
Run `fixxer setup` to ensure the MediaPipe model downloaded correctly. The OpenCV fallback is less reliable on angled or partially obscured faces.

**Want to re-cull with different settings**
Just run `fixxer cull` again with the new options. Any keep/reject decisions you made in the review UI are kept. To start completely fresh, delete `.fixxer.db` from the shoot folder first.

---

## Privacy

Fixxer runs entirely on your machine. No images, metadata, or previews leave your computer. The review UI is a local web server — not accessible outside your device.

---

## Development

```bash
git clone https://github.com/a45674567/fixxer.git
cd fixxer
pip install -e ".[dev]"
FIXXER_FACE_BACKEND=opencv pytest -q
```

`FIXXER_FACE_BACKEND=opencv` stops the tests trying to download the MediaPipe model.

---

## License

MIT © Andre De Jager · [github.com/a45674567/fixxer](https://github.com/a45674567/fixxer)
