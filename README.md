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

### 2. Install Python and exiftool

```bash
brew install python exiftool
```

### 3. Install Fixxer

```bash
pip3 install git+https://github.com/a45674567/fixxer.git
```

### 4. Add Fixxer to your PATH

```bash
echo 'export PATH="$HOME/Library/Python/3.11/bin:$PATH"' >> ~/.zshrc
source ~/.zshrc
```

> If your Python version isn't 3.11, replace it. Check with `python3 --version`.

### 5. Download the face detection model

```bash
fixxer setup
```

Downloads MediaPipe's FaceLandmarker model (~3 MB). Run once while online. If skipped, Fixxer falls back to a lighter detector — culling still works either way.

### 6. Verify

```bash
fixxer --version
# fixxer, version 0.1.1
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

**Available genres:** `general` `wedding` `portrait` `event` `sport` `landscape` `documentary`

### Browser review UI

```bash
fixxer review ~/Desktop/MyShoot
```

Opens at `http://localhost:7842`. Press **K** to keep, **R** to reject. Click **Export XMP** when done.

### Other commands

| Command | What it does |
|---|---|
| `fixxer status ~/Desktop/MyShoot` | Show project stats and scoring summary |
| `fixxer export ~/Desktop/MyShoot` | Re-write XMP files after making review changes |
| `fixxer setup` | Download or refresh ML models |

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
MyShoot/

├── IMG_0001.CR3

├── IMG_0001.xmp          ← star rating + pick flag

├── fixxer_selections.csv ← full scoring report

└── .fixxer.db            ← project database (delete to reset)
Fixxer never modifies your original image files.

---

## Files must be local

Images in iCloud, OneDrive, or Google Drive must be downloaded before culling.

In Finder: right-click the shoot folder → **"Always Keep on This Device"** and wait for the sync to complete.

---

## Troubleshooting

**`zsh: command not found: fixxer`**
Re-run the PATH step from installation, then open a new Terminal window.

**"No supported image files found"**
Check the folder path and confirm files are downloaded locally — not cloud stubs.

**Files on iCloud/OneDrive show I/O errors**
Right-click the folder in Finder → "Always Keep on This Device".

**Review UI shows "Failed to load project"**
Run `fixxer status /path/to/shoot` to confirm the cull completed successfully.

**Most images show "no faces" on a shoot with people**
Run `fixxer setup` to ensure the MediaPipe model downloaded correctly. The OpenCV fallback is less reliable on angled or partially obscured faces.

**Want to re-cull with different settings**
Delete `.fixxer.db` from the shoot folder and run `fixxer cull` again.

---

## Privacy

Fixxer runs entirely on your machine. No images, metadata, or previews leave your computer. The review UI is a local web server — not accessible outside your device.

---

## License

MIT © Andre De Jager · [github.com/a45674567/fixxer](https://github.com/a45674567/fixxer)
