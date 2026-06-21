# Fixxer

**Open-source AI photo culling engine.**

Fixxer culls your RAW or JPEG shoot — grouping bursts, scoring sharpness, exposure, and blink detection, selecting the best frames, and writing XMP sidecar files that Lightroom and Capture One read automatically.

Runs entirely on your Mac. No subscription. No cloud upload. No black box.

---

## Setup from scratch (nothing installed)

If you have a stock Mac with nothing installed, follow these steps in order. This takes about 10 minutes.

### Step 1 — Install Homebrew

Homebrew is a package manager for macOS. Open **Terminal** (press `Cmd + Space`, type "Terminal", press Enter) and run:

```bash
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
```

Follow the prompts. When it finishes, it may ask you to run two more commands to add Homebrew to your PATH — do that if shown.

Close and reopen Terminal when done.

### Step 2 — Install Python

```bash
brew install python
```

Verify:

```bash
python3 --version
pip3 --version
```

### Step 3 — Install exiftool

```bash
brew install exiftool
```

### Step 4 — Install Fixxer

```bash
pip3 install git+https://github.com/a45674567/fixxer.git
```

### Step 5 — Add Fixxer to your PATH

```bash
echo 'export PATH="$HOME/Library/Python/3.11/bin:$PATH"' >> ~/.zshrc
source ~/.zshrc
```

> **Note:** if Python installed a different version (e.g. 3.12), replace `3.11` with your version number. Check with `python3 --version`.

### Step 6 — Download the face detection model

```bash
fixxer setup
```

This downloads MediaPipe's FaceLandmarker model (~3MB), used for accurate face and blink detection. Run this once while online. If skipped, Fixxer automatically falls back to a lower-accuracy detector — culling still works either way.

### Step 7 — Verify the install

```bash
fixxer --version
```

Should print: `fixxer, version 0.1.1`

---

## Running Fixxer

### Guided mode (recommended for first-time use)

```bash
fixxer
```

Walks you through folder selection, genre, and target count with a live progress display.

### Direct CLI

```bash
fixxer cull ~/Desktop/MyShoot --genre wedding --target 20
```

Genres: `general` `wedding` `portrait` `event` `sport` `landscape` `documentary`

### Review in your browser

```bash
fixxer review ~/Desktop/MyShoot
```

Opens at `http://localhost:7842`. Press **K** to keep, **R** to reject. Click **Export XMP** when done.

### Other commands

```bash
fixxer status ~/Desktop/MyShoot     # show project stats
fixxer export ~/Desktop/MyShoot     # re-write XMP after review changes
fixxer setup                        # download/refresh ML models
```

---

## Importing into Lightroom

1. Run `fixxer cull` on your shoot folder
2. Open Lightroom Classic → **File → Import Photos and Video**
3. Import as normal
4. Filter by **Flagged** or **3+ stars** to see Fixxer's picks

If already imported: select all → **Metadata → Read Metadata from Files**

---

## Importing into Capture One

XMP sidecars are read automatically for DNG files. For other RAW formats, use **File → Import XMP** or enable XMP reading in session settings.

---

## Important: files must be on your Mac

Files stored in iCloud, OneDrive, or Google Drive must be downloaded locally first. In Finder: select your shoot folder → right-click → **"Always keep on this device"**. Wait for the download to complete before running Fixxer.

---

## Genres

| Genre | Sharpness | Exposure | Blink penalty | Expression |
|---|---|---|---|---|
| `wedding` | medium | medium | high | low |
| `portrait` | high | medium | high | — |
| `event` | medium | medium | medium | medium |
| `sport` | high | medium | low | low |
| `landscape` | high | high | none | none |
| `documentary` | low | medium | medium | high |
| `general` | medium | medium | medium | low |

Sport has a low blink penalty because athletes often have closed eyes mid-action. Landscape ignores faces entirely.

---

## What Fixxer creates in your folder

```
MyShoot/
├── IMG_0001.CR3
├── IMG_0001.xmp          <- star rating + pick flag
├── fixxer_selections.csv <- full scoring report
└── .fixxer.db            <- project database (safe to delete to reset)
```

---

## Troubleshooting

**`zsh: command not found: fixxer`** — re-run the PATH setup (Step 5), open a new Terminal window.

**"No supported image files found"** — check the path, and that files are downloaded locally (not cloud stubs).

**Files on OneDrive/iCloud show I/O errors** — right-click the folder in Finder → "Always keep on this device".

**Review UI shows "Failed to load project"** — run `fixxer status /path/to/shoot` to check the cull completed.

**Want to re-cull with different settings** — delete `.fixxer.db` and run `fixxer cull` again.

**Most images show "no faces" on a shoot with people** — run `fixxer setup` to ensure the MediaPipe model downloaded correctly. The OpenCV fallback is less reliable on angled faces.

---

## Privacy

Fixxer runs entirely on your machine. No images, previews, or metadata are sent anywhere. The review UI is a local web server — only accessible on your own computer.

---

## License

MIT © Andre De Jager
[github.com/a45674567/fixxer](https://github.com/a45674567/fixxer)
