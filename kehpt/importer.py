"""
importer.py — Verified ingest from a memory card or folder into dated folders.

    kehpt import /Volumes/EOS_DIGITAL ~/Photos/Library

What it does
  * Finds photos (RAW and JPEG) on the source, with their XMP sidecars.
  * Files each one under a folder named for its capture date (EXIF, falling
    back to the file's modified time), e.g. Library/2024-03-05/IMG_0001.CR3.
  * Copies every file to a temporary `.part` name, hashes the copy with
    SHA-256, compares it with the source hash, and only then renames it into
    place. A mismatch stops the whole run.
  * Skips any file whose content is already in the library (same hash),
    wherever it is filed, and any duplicate within the source itself.
  * Never overwrites: a different file that would land on an existing name
    gets a numeric suffix.
  * Optionally renames the COPIES from a template (`--rename`), e.g.
    "{date}_{seq}_{camera}". The card's own files keep their names, and each
    sidecar takes its photo's new name.
  * Optionally also writes a verified backup that keeps the source's own
    folder structure.
  * Writes an audit folder for every run under `kehpt_import_logs/`:
    scan_manifest.csv, copy_log.csv and summary.json.

What it deliberately does NOT do: delete, move or modify anything on the
source. There is no option for it. Once you have checked the audit log you
can clear the card in your camera or file manager.
"""

import csv
import json
import logging
import os
import time
from datetime import datetime
from pathlib import Path
from typing import Callable, Dict, Iterable, List, Optional, Tuple

from . import __version__
from .ingestion import RASTER_EXTENSIONS, SUPPORTED_EXTENSIONS as MEDIA_EXTENSIONS
from .storage import atomic_text, confined
from .delivery import (
    IntegrityError, RENAME_TOKENS, _copy_verified, _unique_target,
    render_name, sha256_file, validate_template,
)

log = logging.getLogger("kehpt.importer")

IMPORT_LOG_DIR = "kehpt_import_logs"
INDEX_NAME = "hash_index.json"
DEFAULT_FOLDER_FORMAT = "%Y-%m-%d"

# Statuses in the plan
NEW = "new"
DUPLICATE = "duplicate"                    # already in the library
DUPLICATE_IN_SOURCE = "duplicate-in-source"  # same content twice on the card
PARENT_SKIPPED = "image-skipped"           # sidecar whose image is a duplicate


class ImportUsageError(RuntimeError):
    """Raised for unusable arguments (not for copy failures)."""


# ── Card detection ───────────────────────────────────────────────────────────

def _default_card_roots() -> List[Path]:
    roots: List[Path] = []
    if os.name == "nt":
        for letter in "DEFGHIJKLMNOPQRSTUVWXYZ":
            drive = Path(f"{letter}:/")
            if drive.exists():
                roots.append(drive)
        return roots
    user = os.environ.get("USER") or os.environ.get("LOGNAME") or ""
    for base in ("/Volumes", f"/media/{user}", f"/run/media/{user}", "/media", "/mnt"):
        b = Path(base)
        if b.is_dir():
            try:
                roots.extend(sorted(p for p in b.iterdir() if p.is_dir()))
            except OSError:
                pass
    return roots


def _has_dcim(root: Path) -> bool:
    try:
        return any(p.is_dir() and p.name.upper() == "DCIM" for p in root.iterdir())
    except OSError:
        return False


def find_cards(roots: Optional[Iterable[Path]] = None) -> List[Path]:
    """Mounted volumes that look like camera cards (they have a DCIM folder).

    The system volume is never reported. Pass `roots` to look at specific
    mount points (used by the tests).
    """
    candidates = list(roots) if roots is not None else _default_card_roots()
    cards: List[Path] = []
    seen = set()
    for root in candidates:
        root = Path(root)
        try:
            real = root.resolve()
        except OSError:
            continue
        if real == Path(real.anchor) and roots is None:
            continue                      # "/" itself, e.g. the macOS system volume link
        if real in seen:
            continue
        seen.add(real)
        if _has_dcim(root):
            cards.append(root)
    return cards


# ── Capture date ─────────────────────────────────────────────────────────────

def _parse_exif_dt(value) -> Optional[datetime]:
    if isinstance(value, bytes):
        value = value.decode("ascii", errors="ignore")
    if not value:
        return None
    text = str(value).strip().strip("\x00").split("+")[0].strip()
    for fmt in ("%Y:%m:%d %H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y:%m:%d"):
        try:
            dt = datetime.strptime(text[:19] if "%H" in fmt else text[:10], fmt)
        except ValueError:
            continue
        if dt.year >= 1990:               # 0000:00:00 and friends are junk
            return dt
    return None


def _exif_via_pillow(path: Path) -> Optional[datetime]:
    try:
        from PIL import Image
        with Image.open(path) as img:
            exif = img.getexif()
            for tag in (0x9003, 0x9004):                  # original, digitized
                dt = _parse_exif_dt(exif.get_ifd(0x8769).get(tag))
                if dt:
                    return dt
            return _parse_exif_dt(exif.get(0x0132))       # plain DateTime
    except Exception as e:                               # unreadable: fall back
        log.debug(f"Pillow EXIF failed for {path.name}: {e}")
        return None


def _exif_via_exiftool(path: Path) -> Optional[datetime]:
    try:
        from .ingestion import extract_exif_exiftool
        ts = extract_exif_exiftool(path).get("capture_ts")
        return datetime.fromtimestamp(ts) if ts else None
    except Exception as e:
        log.debug(f"exiftool failed for {path.name}: {e}")
        return None


def capture_datetime(path) -> Tuple[datetime, str]:
    """(when the photo was taken, "exif" or "mtime")."""
    path = Path(path)
    dt = None
    if path.suffix.lower() in RASTER_EXTENSIONS:
        dt = _exif_via_pillow(path)
    if dt is None:
        dt = _exif_via_exiftool(path)
    if dt is not None:
        return dt, "exif"
    return datetime.fromtimestamp(path.stat().st_mtime), "mtime"


def validate_folder_format(fmt: str) -> None:
    """Raise ValueError unless fmt yields a safe relative folder path."""
    if not fmt or "%" not in fmt:
        raise ValueError("folder format must contain a date code such as %Y-%m-%d")
    if "\\" in fmt:
        raise ValueError("folder format must use / (not \\) between folder levels")
    sample = datetime(2024, 3, 5, 14, 30, 0).strftime(fmt)
    parts = [p for p in sample.split("/")]
    if sample.startswith("/") or any(p in ("", ".", "..") for p in parts):
        raise ValueError("folder format must produce a plain relative path")


def _folder_for(dt: datetime, fmt: str) -> Path:
    return Path(*[p.strip() for p in dt.strftime(fmt).split("/")])


# Rename tokens that make sense at import time (a photo has not been culled
# yet, so star / tier / scene do not exist).
IMPORT_RENAME_TOKENS = {
    "name":   RENAME_TOKENS["name"],
    "seq":    "running number within its date folder (0001, 0002 ...), "
              "carrying on after the photos already filed there",
    "date":   RENAME_TOKENS["date"],
    "time":   RENAME_TOKENS["time"],
    "camera": RENAME_TOKENS["camera"],
}


def validate_import_template(template: str) -> None:
    """Raise ValueError if a rename template is unusable for an import."""
    validate_template(template)
    import re
    unknown = sorted({t for t in re.findall(r"\{([^{}]*)\}", template)
                      if t not in IMPORT_RENAME_TOKENS})
    if unknown:
        raise ValueError(
            f"rename token(s) {', '.join('{' + t + '}' for t in unknown)} "
            f"are not available at import. Available: "
            f"{', '.join('{' + t + '}' for t in IMPORT_RENAME_TOKENS)}")


def camera_model(path) -> str:
    """Camera make and model from EXIF, or "Unknown"."""
    path = Path(path)
    if path.suffix.lower() in RASTER_EXTENSIONS:
        try:
            from PIL import Image
            with Image.open(path) as img:
                exif = img.getexif()
                text = f"{exif.get(0x010F, '')} {exif.get(0x0110, '')}".strip()
                if text:
                    return text
        except Exception as e:
            log.debug(f"Pillow camera lookup failed for {path.name}: {e}")
    try:
        from .ingestion import extract_exif_exiftool
        text = extract_exif_exiftool(path).get("camera")
        if text:
            return text
    except Exception as e:
        log.debug(f"exiftool camera lookup failed for {path.name}: {e}")
    return "Unknown"


def _media_count(folder: Path) -> int:
    """How many photos are already filed in a folder (0 if it is absent)."""
    if not folder.is_dir():
        return 0
    return sum(1 for f in folder.iterdir()
               if f.is_file() and f.suffix.lower() in MEDIA_EXTENSIONS)


# ── Library hash index ───────────────────────────────────────────────────────

class LibraryIndex:
    """What is already in the destination, found by content hash.

    The library is whatever media files currently sit under the destination
    folder, so a file you moved or deleted no longer counts. Hashes are
    cached in kehpt_import_logs/hash_index.json (keyed by path, size and
    modified time) so later runs only hash new files.
    """

    def __init__(self, dest: Path):
        self.dest = Path(dest)
        self._cache: Dict[str, dict] = {}
        self._by_hash: Dict[str, Path] = {}
        self._path = self.dest / IMPORT_LOG_DIR / INDEX_NAME
        self.dirty = False

    def refresh(self, progress_callback: Optional[Callable] = None) -> "LibraryIndex":
        old = {}
        try:
            old = json.loads(self._path.read_text(encoding="utf-8")).get("files", {})
        except (OSError, ValueError):
            pass
        files = list(_walk_media(self.dest, skip_dirs={IMPORT_LOG_DIR}))
        for n, f in enumerate(files, 1):
            rel = f.relative_to(self.dest).as_posix()
            st = f.stat()
            cached = old.get(rel)
            if cached and cached.get("size") == st.st_size \
                    and cached.get("mtime_ns") == st.st_mtime_ns:
                digest = cached["sha256"]
            else:
                digest = sha256_file(f)
                self.dirty = True
            self._cache[rel] = {"sha256": digest, "size": st.st_size,
                                "mtime_ns": st.st_mtime_ns}
            self._by_hash.setdefault(digest, f)
            if progress_callback:
                progress_callback(n, len(files))
        if set(old) != set(self._cache):
            self.dirty = True
        return self

    def find(self, digest: str) -> Optional[Path]:
        p = self._by_hash.get(digest)
        if p is not None and not p.exists():     # removed since the scan
            return None
        return p

    def add(self, digest: str, path: Path) -> None:
        path = Path(path)
        st = path.stat()
        rel = path.relative_to(self.dest).as_posix()
        self._cache[rel] = {"sha256": digest, "size": st.st_size,
                            "mtime_ns": st.st_mtime_ns}
        self._by_hash.setdefault(digest, path)
        self.dirty = True

    def save(self) -> None:
        if not self.dirty:
            return
        self._path.parent.mkdir(parents=True, exist_ok=True)
        atomic_text(self._path, json.dumps({"version": 1, "files": self._cache}, indent=1))
        self.dirty = False

    def __len__(self) -> int:
        return len(self._cache)


# ── Scanning ─────────────────────────────────────────────────────────────────

def _walk_media(root: Path, skip_dirs=frozenset()) -> Iterable[Path]:
    """Yield media files under root, skipping hidden entries and skip_dirs."""
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames
                             if not d.startswith(".") and d not in skip_dirs)
        for name in sorted(filenames):
            if name.startswith("."):          # ._AppleDouble, .DS_Store ...
                continue
            if Path(name).suffix.lower() in MEDIA_EXTENSIONS:
                path = Path(dirpath) / name
                if not path.is_symlink() and path.is_file():
                    yield path


def _sidecar_for(image: Path) -> Optional[Path]:
    """IMG_1.xmp or IMG_1.CR3.xmp beside the image, if present."""
    for cand in (image.with_suffix(".xmp"), image.with_suffix(".XMP"),
                 image.with_name(image.name + ".xmp"),
                 image.with_name(image.name + ".XMP")):
        if not cand.is_symlink() and cand.is_file():
            return cand
    return None


def _sidecar_path(image_dest: Path, style: str) -> Path:
    """A sidecar takes its image's final name, so the pair stays together."""
    if style == "full":
        return image_dest.with_name(image_dest.name + ".xmp")
    return image_dest.with_suffix(".xmp")


def _inside(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def _free_name(path: Path, taken: set) -> Path:
    """First of path, path_1, path_2 ... that neither exists nor is planned."""
    candidate, n = path, 0
    while candidate.exists() or str(candidate).lower() in taken:
        n += 1
        candidate = path.with_name(f"{path.stem}_{n}{path.suffix}")
    return candidate


def plan_import(source, dest, folder_format: str = DEFAULT_FOLDER_FORMAT,
                include_xmp: bool = True,
                progress_callback: Optional[Callable] = None,
                library: Optional[LibraryIndex] = None,
                rename: Optional[str] = None) -> List[Dict]:
    """Work out what an import would do. Writes nothing.

    With `rename` (a template using IMPORT_RENAME_TOKENS) the copies get new
    names; the extension is kept and the source is never touched.

    Returns plan items in capture order. Image items have kind "image" and a
    status of NEW, DUPLICATE or DUPLICATE_IN_SOURCE; their sidecars follow as
    kind "sidecar" with "parent" set to the image item's index.
    """
    source, dest = Path(source), Path(dest)
    if not source.is_dir():
        raise ImportUsageError(f"source is not a folder: {source}")
    if source.resolve() == dest.resolve() or _inside(dest, source):
        raise ImportUsageError("the destination must not be the source or inside it")
    validate_folder_format(folder_format)
    if rename is not None:
        validate_import_template(rename)

    images = list(_walk_media(source))
    if library is None:
        library = LibraryIndex(dest).refresh() if dest.exists() else LibraryIndex(dest)

    scanned = []
    for n, img in enumerate(images, 1):
        digest = sha256_file(img)
        dt, how = capture_datetime(img)
        scanned.append((dt, img.name.lower(), img, digest, how))
        if progress_callback:
            progress_callback(n, len(images))
    scanned.sort(key=lambda t: (t[0], t[1]))

    plan: List[Dict] = []
    seen_in_source: Dict[str, Path] = {}
    taken: set = set()
    seq_next: Dict[Path, int] = {}      # next {seq} per destination folder

    for dt, _, img, digest, how in scanned:
        rel = img.relative_to(source)
        folder = dest / _folder_for(dt, folder_format)
        item = {
            "kind": "image", "source": img, "rel": rel.as_posix(),
            "size": img.stat().st_size, "sha256": digest,
            "capture": dt.strftime("%Y-%m-%d %H:%M:%S"), "date_source": how,
            "dest": None, "status": NEW, "duplicate_of": None,
        }
        existing = library.find(digest)
        if existing is not None:
            item.update(status=DUPLICATE, duplicate_of=str(existing))
        elif digest in seen_in_source:
            item.update(status=DUPLICATE_IN_SOURCE,
                        duplicate_of=str(seen_in_source[digest]))
        else:
            filename = img.name
            if rename:
                if folder not in seq_next:
                    seq_next[folder] = _media_count(folder) + 1
                seq = seq_next[folder]
                seq_next[folder] += 1
                stem = render_name(rename, {
                    "name": img.stem, "seq": f"{seq:04d}",
                    "date": dt.strftime("%Y%m%d"),
                    "time": dt.strftime("%H%M%S"),
                    "camera": (camera_model(img) if "{camera}" in rename
                               else ""),
                })
                filename = stem + img.suffix
            item["renamed"] = bool(rename)
            target = _free_name(folder / filename, taken)
            taken.add(str(target).lower())
            item["dest"] = target
            seen_in_source[digest] = target
        parent = len(plan)
        plan.append(item)

        if include_xmp:
            sc = _sidecar_for(img)
            if sc is not None:
                sc_item = {
                    "kind": "sidecar", "source": sc,
                    "rel": sc.relative_to(source).as_posix(),
                    "size": sc.stat().st_size, "sha256": sha256_file(sc),
                    "capture": item["capture"], "date_source": how,
                    "dest": None, "parent": parent, "duplicate_of": None,
                    "status": NEW if item["status"] == NEW else PARENT_SKIPPED,
                }
                # IMG_1.CR3.xmp keeps its full-name style, IMG_1.xmp its stem style.
                sc_item["style"] = ("full" if sc.name.lower() == img.name.lower() + ".xmp"
                                    else "stem")
                if item["status"] == NEW:
                    sc_item["dest"] = _sidecar_path(item["dest"], sc_item["style"])
                plan.append(sc_item)
    return plan


def summarize_plan(plan: List[Dict]) -> Dict:
    images = [i for i in plan if i["kind"] == "image"]
    new = [i for i in images if i["status"] == NEW]
    return {
        "images": len(images),
        "new": len(new),
        "duplicates": sum(1 for i in images if i["status"] == DUPLICATE),
        "duplicates_in_source": sum(1 for i in images if i["status"] == DUPLICATE_IN_SOURCE),
        "sidecars": sum(1 for i in plan if i["kind"] == "sidecar" and i["status"] == NEW),
        "bytes": sum(i["size"] for i in plan if i["status"] == NEW),
        "dates": sorted({i["dest"].parent.name for i in new}),
    }


# ── Running an import ────────────────────────────────────────────────────────

_SCAN_FIELDS = ["kind", "source", "relative_path", "size", "sha256",
                "capture_time", "date_source", "status", "planned_destination",
                "duplicate_of"]
_COPY_FIELDS = ["time", "kind", "source", "destination", "status", "sha256",
                "bytes", "backup", "error"]


def _new_run_dir(dest: Path) -> Path:
    base = dest / IMPORT_LOG_DIR
    stamp = time.strftime("%Y%m%d-%H%M%S")
    run, n = base / stamp, 0
    while run.exists():
        n += 1
        run = base / f"{stamp}-{n}"
    run.mkdir(parents=True)
    return run


def _write_scan_manifest(run_dir: Path, plan: List[Dict]) -> None:
    with open(run_dir / "scan_manifest.csv", "w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=_SCAN_FIELDS)
        w.writeheader()
        for i in plan:
            w.writerow({
                "kind": i["kind"], "source": str(i["source"]),
                "relative_path": i["rel"], "size": i["size"],
                "sha256": i["sha256"], "capture_time": i["capture"],
                "date_source": i["date_source"], "status": i["status"],
                "planned_destination": str(i["dest"]) if i["dest"] else "",
                "duplicate_of": i["duplicate_of"] or "",
            })


def _backup_target(backup: Path, rel: str) -> Path:
    return backup / Path(*rel.split("/"))


def execute_import(plan: List[Dict], source, dest, backup=None,
                   folder_format: str = DEFAULT_FOLDER_FORMAT,
                   progress_callback: Optional[Callable] = None,
                   library: Optional[LibraryIndex] = None,
                   rename: Optional[str] = None) -> Dict:
    """Carry out a plan. Returns a summary dict.

    Raises IntegrityError on a hash mismatch or I/O error, after writing the
    audit files so the partial run is documented.
    """
    source, dest = Path(source), Path(dest)
    backup = Path(backup) if backup else None
    if backup is not None and (_inside(backup, source) or _inside(backup, dest)
                               or _inside(dest, backup)):
        raise ImportUsageError("the backup folder must be separate from the "
                           "source and the destination")

    confined(dest, dest / IMPORT_LOG_DIR)
    dest.mkdir(parents=True, exist_ok=True)
    if library is None:
        library = LibraryIndex(dest).refresh()
    run_dir = _new_run_dir(dest)
    started = time.time()
    _write_scan_manifest(run_dir, plan)

    summary = {
        "kehpt_version": __version__,
        "run": run_dir.name,
        "started": time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(started)),
        "source": str(source), "destination": str(dest),
        "backup": str(backup) if backup else None,
        "folder_format": folder_format,
        "rename": rename,
        "algorithm": "sha256",
        "planned_images": sum(1 for i in plan if i["kind"] == "image"),
        "copied": 0, "sidecars_copied": 0, "skipped_duplicates": 0,
        "already_present": 0, "backed_up": 0, "bytes": 0,
        "aborted": False, "error": None, "log_dir": str(run_dir),
    }

    resolved: Dict[int, Optional[Path]] = {}      # plan index -> final path
    error: Optional[IntegrityError] = None
    log_f = open(run_dir / "copy_log.csv", "w", newline="", encoding="utf-8")
    writer = csv.DictWriter(log_f, fieldnames=_COPY_FIELDS)
    writer.writeheader()

    def record(item, status, destination="", backup_to="", err=""):
        writer.writerow({
            "time": time.strftime("%Y-%m-%dT%H:%M:%S"), "kind": item["kind"],
            "source": str(item["source"]), "destination": str(destination or ""),
            "status": status, "sha256": item["sha256"], "bytes": item["size"],
            "backup": str(backup_to or ""), "error": err,
        })
        log_f.flush()

    try:
        for n, item in enumerate(plan):
            src: Path = item["source"]
            final: Optional[Path] = None
            try:
                if item["status"] == NEW:
                    planned: Path = item["dest"]
                    if item["kind"] == "sidecar":
                        parent_final = resolved.get(item["parent"])
                        if parent_final is not None:
                            planned = _sidecar_path(parent_final, item["style"])
                    confined(dest, planned)
                    target, present = _unique_target(planned, item["sha256"])
                    if present:
                        status = "already-present"
                        summary["already_present"] += 1
                    else:
                        _copy_verified(src, target, item["sha256"])
                        status = "copied"
                        summary["bytes"] += item["size"]
                        if item["kind"] == "image":
                            summary["copied"] += 1
                            library.add(item["sha256"], target)
                        else:
                            summary["sidecars_copied"] += 1
                    final = target
                else:
                    status = {DUPLICATE: "skipped-duplicate",
                              DUPLICATE_IN_SOURCE: "skipped-duplicate",
                              PARENT_SKIPPED: "skipped-image-duplicate"}[item["status"]]
                    if item["kind"] == "image":
                        summary["skipped_duplicates"] += 1
                if item["kind"] == "image":
                    resolved[n] = final

                backup_to = None
                if backup is not None:
                    confined(backup, _backup_target(backup, item["rel"]))
                    bt, bpresent = _unique_target(_backup_target(backup, item["rel"]),
                                                  item["sha256"])
                    if not bpresent:
                        _copy_verified(src, bt, item["sha256"])
                    summary["backed_up"] += 1
                    backup_to = bt
                record(item, status, final, backup_to)
            except IntegrityError as e:
                record(item, "hash-mismatch", final, err=str(e))
                summary.update(aborted=True, error=str(e))
                error = e
                log.error(str(e))
                break
            except OSError as e:
                record(item, "error", final, err=str(e))
                msg = f"I/O error importing {src.name}: {e}"
                summary.update(aborted=True, error=msg)
                error = IntegrityError(msg)
                log.error(msg)
                break
            if progress_callback:
                progress_callback(n + 1, len(plan))
    finally:
        log_f.close()
        summary["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S")
        summary["seconds"] = round(time.time() - started, 2)
        try:
            library.save()
        except OSError as e:
            log.warning(f"Could not save the hash index: {e}")
        try:
            (run_dir / "summary.json").write_text(
                json.dumps(summary, indent=2), encoding="utf-8")
        except OSError as e:
            log.warning(f"Could not write summary.json: {e}")

    if error is not None:
        raise error
    return summary


def import_media(source, dest, folder_format: str = DEFAULT_FOLDER_FORMAT,
                 include_xmp: bool = True, backup=None, dry_run: bool = False,
                 progress_callback: Optional[Callable] = None,
                 rename: Optional[str] = None) -> Dict:
    """Plan and run an import in one call.

    With dry_run=True nothing is written anywhere (the destination is not even
    created) and the plan is returned under "plan".
    """
    dest_p = Path(dest)
    library = LibraryIndex(dest_p).refresh() if dest_p.exists() else LibraryIndex(dest_p)
    plan = plan_import(source, dest, folder_format=folder_format,
                       include_xmp=include_xmp, library=library,
                       rename=rename)
    summary = summarize_plan(plan)
    if dry_run:
        return {"dry_run": True, "plan": plan, **summary}
    result = execute_import(plan, source, dest, backup=backup,
                            folder_format=folder_format,
                            progress_callback=progress_callback,
                            library=library, rename=rename)
    result.update(dry_run=False, plan=plan)
    return result
