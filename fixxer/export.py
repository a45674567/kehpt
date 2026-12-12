"""
export.py — XMP sidecar writer and export utilities.

Writes Lightroom/Capture One compatible XMP sidecar files adjacent to
each RAW file based on the selection decisions in the DB.

Non-destructive: never modifies the original RAW file.
Every write is validated as well-formed XML before being reported
as successful.

Existing sidecars are protected. An .xmp that Fixxer did not write (for
example a Lightroom sidecar holding develop settings) is left byte-for-byte
untouched unless `overwrite_sidecars` is set, and even then the original is
first copied to `<name>.xmp.fixxer-bak` (never overwriting an earlier backup)
and the copy is verified before the new sidecar replaces it. New sidecars are
written to a temporary file, validated, and only then moved into place, so a
failed write can never damage an existing file.
"""

import os
import subprocess
import logging
import shutil
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Optional, Tuple

from . import __version__

log = logging.getLogger("fixxer.export")

# write_sidecar() outcomes
WRITTEN   = "written"     # new sidecar, or refreshed one of ours
REPLACED  = "replaced"    # a foreign sidecar was backed up, then replaced
PROTECTED = "protected"   # a foreign sidecar exists; left untouched
FAILED    = "failed"

_FIXXER_MARKERS = (b'x:xmptk="Fixxer', b'xmlns:fixxer="http://fixxer.app/')
BACKUP_SUFFIX = ".fixxer-bak"

COLOR_MAP = {
    "red": "Red", "yellow": "Yellow", "green": "Green",
    "blue": "Blue", "purple": "Purple", "": "",
}
PICK_MAP = {"pick": "1", "reject": "-1", "": "0"}


def _build_xmp_content(rating: int, label: str, pick: str,
                        reason: str = "", confidence: float = None) -> str:
    xmp_label  = COLOR_MAP.get(label.lower(), "")
    xmp_pick   = PICK_MAP.get(pick.lower(), "0")
    xmp_rating = max(0, min(5, int(rating)))

    conf_attr = ""
    if confidence is not None:
        conf_attr = f'\n   fixxer:AiConfidence="{confidence:.3f}"'

    return f'''<?xpacket begin="\ufeff" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Fixxer {__version__}">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
   xmlns:xmp="http://ns.adobe.com/xap/1.0/"
   xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/"
   xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmlns:fixxer="http://fixxer.app/xmp/1.0/"
   xmp:Rating="{xmp_rating}"
   xmp:Label="{xmp_label}"
   xmpDM:pick="{xmp_pick}"{conf_attr}>
   <dc:description>
    <rdf:Alt>
     <rdf:li xml:lang="x-default">{_escape_xml(reason)}</rdf:li>
    </rdf:Alt>
   </dc:description>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>'''


def _escape_xml(s: str) -> str:
    return (s.replace("&", "&amp;").replace("<", "&lt;")
             .replace(">", "&gt;").replace('"', "&quot;"))


def _validate_xmp(xmp_path: Path) -> Tuple[bool, str]:
    """Validate the written XMP file is well-formed XML with required attributes."""
    try:
        content = xmp_path.read_text(encoding="utf-8")

        inner = content
        for line in content.splitlines():
            stripped = line.strip()
            if stripped.startswith("<x:xmpmeta"):
                start = content.index(stripped)
                end   = content.rindex("</x:xmpmeta>") + len("</x:xmpmeta>")
                inner = content[start:end]
                break

        ET.register_namespace("x",     "adobe:ns:meta/")
        ET.register_namespace("rdf",   "http://www.w3.org/1999/02/22-rdf-syntax-ns#")
        ET.register_namespace("xmp",   "http://ns.adobe.com/xap/1.0/")
        ET.register_namespace("xmpDM", "http://ns.adobe.com/xmp/1.0/DynamicMedia/")

        root = ET.fromstring(inner)

        ns = {
            "rdf": "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
            "xmp": "http://ns.adobe.com/xap/1.0/",
        }
        desc = root.find(".//rdf:Description", ns)
        if desc is None:
            return False, "Missing rdf:Description element"

        rating_key = "{http://ns.adobe.com/xap/1.0/}Rating"
        pick_key   = "{http://ns.adobe.com/xmp/1.0/DynamicMedia/}pick"

        if rating_key not in desc.attrib:
            return False, "Missing xmp:Rating attribute"
        if pick_key not in desc.attrib:
            return False, "Missing xmpDM:pick attribute"

        return True, ""

    except ET.ParseError as e:
        return False, f"XML parse error: {e}"
    except Exception as e:
        return False, f"Validation error: {e}"


def is_fixxer_sidecar(xmp_path) -> bool:
    """True only if the file is recognisably one Fixxer wrote.

    Anything else counts as foreign: another program's sidecar, a corrupt
    file, or one we cannot read. Being wrong in that direction is safe.
    """
    try:
        with open(xmp_path, "rb") as f:
            head = f.read(65536)
    except OSError:
        return False
    return any(marker in head for marker in _FIXXER_MARKERS)


def _backup_path(xmp_path: Path) -> Path:
    base = xmp_path.with_name(xmp_path.name + BACKUP_SUFFIX)
    candidate, n = base, 0
    while candidate.exists():
        n += 1
        candidate = base.with_name(f"{base.name}.{n}")
    return candidate


def _make_backup(xmp_path: Path) -> Optional[Path]:
    """Copy xmp_path to a fresh .fixxer-bak file and verify it. None on failure."""
    try:
        data = xmp_path.read_bytes()
    except OSError as e:
        log.error(f"Cannot read {xmp_path.name} to back it up: {e}")
        return None
    for _ in range(100):
        target = _backup_path(xmp_path)
        try:
            with open(target, "xb") as f:        # exclusive: never overwrites
                f.write(data)
                f.flush()
                os.fsync(f.fileno())
        except FileExistsError:
            continue                              # lost a race, pick the next name
        except OSError as e:
            log.error(f"Backup of {xmp_path.name} failed: {e}")
            return None
        try:
            if target.read_bytes() == data:
                return target
        except OSError:
            pass
        log.error(f"Backup of {xmp_path.name} did not verify; removing it")
        try:
            target.unlink()
        except OSError:
            pass
        return None
    return None


def write_sidecar(image_path: str, rating: int, label: str, pick: str,
                  reason: str = "", confidence: float = None,
                  overwrite_sidecars: bool = False) -> Tuple[str, Optional[Path]]:
    """Write an XMP sidecar next to an image. Returns (status, path).

    status is WRITTEN, REPLACED, PROTECTED or FAILED. path is the sidecar on
    WRITTEN/REPLACED and None otherwise. An existing sidecar is only ever
    replaced if it is ours, or if overwrite_sidecars is set and a verified
    backup has been made first.
    """
    img_path = Path(image_path)
    xmp_path = img_path.with_suffix(".xmp")
    tmp_path = xmp_path.with_name(xmp_path.name + ".part")

    foreign = xmp_path.exists() and not is_fixxer_sidecar(xmp_path)
    if foreign and not overwrite_sidecars:
        log.info(f"Existing sidecar left untouched: {xmp_path.name}")
        return PROTECTED, None

    try:
        content = _build_xmp_content(rating, label, pick, reason, confidence)
        tmp_path.write_text(content, encoding="utf-8")
    except PermissionError:
        log.error(f"Permission denied writing XMP: {xmp_path}")
        _discard(tmp_path)
        return FAILED, None
    except Exception as e:
        log.error(f"XMP write failed for {img_path.name}: {e}")
        _discard(tmp_path)
        return FAILED, None

    valid, err = _validate_xmp(tmp_path)
    if not valid:
        log.error(
            f"XMP validation failed for {img_path.name}: {err}. "
            f"The sidecar file may not import correctly into Lightroom."
        )
        _discard(tmp_path)
        return FAILED, None

    if foreign:
        if _make_backup(xmp_path) is None:
            _discard(tmp_path)
            return FAILED, None

    try:
        os.replace(tmp_path, xmp_path)
    except OSError as e:
        log.error(f"Could not put sidecar in place for {img_path.name}: {e}")
        _discard(tmp_path)
        return FAILED, None

    return (REPLACED if foreign else WRITTEN), xmp_path


def _discard(path: Path) -> None:
    try:
        path.unlink()
    except OSError:
        pass


def write_xmp_sidecar(image_path: str, rating: int, label: str,
                       pick: str, reason: str = "",
                       confidence: float = None,
                       overwrite_sidecars: bool = False) -> Optional[Path]:
    """Write and validate an XMP sidecar; None if protected or failed."""
    _, path = write_sidecar(image_path, rating, label, pick, reason,
                            confidence, overwrite_sidecars)
    return path


def export_selections(db, output_dir: Optional[Path] = None,
                      dry_run: bool = False,
                      progress_callback=None,
                      overwrite_sidecars: bool = False) -> dict:
    """Write XMP sidecars for all selections.

    Returns {written, failed, skipped, protected, backed_up}. `protected`
    counts existing non-Fixxer sidecars that were left untouched;
    `backed_up` counts foreign sidecars that were backed up and replaced
    (they are also included in `written`).
    """
    result = {"written": 0, "failed": 0, "skipped": 0,
              "protected": 0, "backed_up": 0}
    selections = db.get_selections()
    if not selections:
        log.warning("No selections in DB — run selection engine first")
        return result

    for sel in selections:
        img_path = Path(sel["path"])

        if not img_path.exists():
            log.warning(f"Source file missing: {img_path}")
            result["skipped"] += 1
            continue

        rating     = sel["star"] or 0
        label      = sel["colour_label"] or ""
        pick       = sel["pick_flag"] or ""
        reason     = sel["reason"] or ""
        confidence = sel["ai_confidence"]

        if dry_run:
            xmp = img_path.with_suffix(".xmp")
            foreign = xmp.exists() and not is_fixxer_sidecar(xmp)
            conf = f"{confidence:.2f}" if confidence is not None else "n/a"
            action = _decision_word(sel)
            if foreign and not overwrite_sidecars:
                log.info(f"[dry-run] {action} {img_path.name} — existing "
                         f"sidecar would be left untouched")
                result["protected"] += 1
            else:
                log.info(f"[dry-run] {action} {img_path.name} "
                         f"(stars={rating}, conf={conf}) — {reason}")
                result["written"] += 1
                if foreign:
                    result["backed_up"] += 1
            continue

        status, xmp_path = write_sidecar(
            str(img_path), rating, label, pick, reason, confidence,
            overwrite_sidecars=overwrite_sidecars,
        )

        if status == PROTECTED:
            result["protected"] += 1
        elif xmp_path is None:
            result["failed"] += 1
        else:
            result["written"] += 1
            if status == REPLACED:
                result["backed_up"] += 1
            if output_dir:
                out = Path(output_dir)
                out.mkdir(parents=True, exist_ok=True)
                try:
                    shutil.copy2(str(xmp_path), out / xmp_path.name)
                except Exception as e:
                    log.warning(f"Failed to copy XMP to output dir: {e}")

        if progress_callback:
            progress_callback(sum(result.values()) - result["backed_up"],
                              len(selections))

    log.info(
        f"XMP export: {result['written']} written, {result['failed']} failed, "
        f"{result['skipped']} skipped, {result['protected']} protected, "
        f"{result['backed_up']} backed up"
    )
    return result


def _decision_word(sel) -> str:
    from .selection import is_maybe
    if sel["selected"]:
        return "KEEP"
    return "MAYBE" if is_maybe(sel) else "REJECT"


def export_summary_csv(db, output_path: Path) -> bool:
    """Export a CSV summary of all selections."""
    import csv
    selections = db.get_selections()
    if not selections:
        return False
    try:
        with open(output_path, "w", newline="", encoding="utf-8") as f:
            writer = csv.writer(f)
            writer.writerow([
                "filename", "selected", "star", "colour", "pick",
                "sharpness", "exposure", "blink", "faces", "composite",
                "confidence", "reason"
            ])
            for sel in selections:
                writer.writerow([
                    sel["filename"],
                    _decision_word(sel),
                    sel["star"],
                    sel["colour_label"],
                    sel["pick_flag"],
                    f"{sel['sharpness']:.3f}"    if sel["sharpness"]    else "",
                    f"{sel['exposure']:.3f}"     if sel["exposure"]     else "",
                    "YES" if sel["blink_flag"] else "NO",
                    sel["face_count"],
                    f"{sel['composite']:.3f}"    if sel["composite"]    else "",
                    f"{sel['ai_confidence']:.3f}" if sel["ai_confidence"] else "",
                    sel["reason"],
                ])
        return True
    except Exception as e:
        log.error(f"CSV export failed: {e}")
        return False
