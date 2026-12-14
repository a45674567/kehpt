"""
export.py — XMP sidecar writer and export utilities.

Writes Lightroom/Capture One compatible XMP sidecar files adjacent to
each RAW file based on the selection decisions in the DB.

Non-destructive: never modifies the original RAW file.
Every write is validated as well-formed XML before being reported
as successful.

Existing sidecars are protected. An .xmp that Kehpt did not write (for
example a Lightroom sidecar holding develop settings) is left byte-for-byte
untouched unless `overwrite_sidecars` is set, and even then the original is
first copied to `<name>.xmp.kehpt-bak` (never overwriting an earlier backup)
and the copy is verified before the new sidecar replaces it. New sidecars are
written to a temporary file, validated, and only then moved into place, so a
failed write can never damage an existing file.
"""

import os
import re
import logging
from .storage import confined, publish_new, staged
from .delivery import _copy_verified, _unique_target, sha256_file
import xml.etree.ElementTree as ET
from pathlib import Path
from typing import Optional, Tuple

from . import __version__

log = logging.getLogger("kehpt.export")

# write_sidecar() outcomes
WRITTEN   = "written"     # new sidecar, or refreshed one of ours
REPLACED  = "replaced"    # a foreign sidecar was backed up, then replaced
PROTECTED = "protected"   # a foreign sidecar exists; left untouched
FAILED    = "failed"

_KEHPT_MARKERS = (b'x:xmptk="Kehpt', b'xmlns:kehpt="http://kehpt.app/')
BACKUP_SUFFIX = ".kehpt-bak"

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
        conf_attr = f'\n   kehpt:AiConfidence="{confidence:.3f}"'

    return f'''<?xpacket begin="\ufeff" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Kehpt {__version__}">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
   xmlns:xmp="http://ns.adobe.com/xap/1.0/"
   xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/"
   xmlns:dc="http://purl.org/dc/elements/1.1/"
   xmlns:kehpt="http://kehpt.app/xmp/1.0/"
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


def is_kehpt_sidecar(xmp_path) -> bool:
    """True only if the file is recognisably one Kehpt wrote.

    Anything else counts as foreign: another program's sidecar, a corrupt
    file, or one we cannot read. Being wrong in that direction is safe.
    """
    # Third-party editors can preserve our namespace and toolkit marker.
    # Only refresh a packet that exactly matches our own serialization.
    try:
        path = Path(xmp_path)
        if path.is_symlink() or path.stat().st_size > 65536:
            return False
        text = path.read_text(encoding="utf-8")
        if not all(marker.decode() in text for marker in _KEHPT_MARKERS):
            return False
        root = ET.fromstring(text)
        description = root.find(".//{*}Description")
        reason = root.find(".//{*}li")
        if description is None or reason is None:
            return False
        fields = {k.split("}")[-1]: v for k, v in description.attrib.items()}
        flag = {"1": "pick", "-1": "reject", "0": ""}[fields["pick"]]
        confidence = float(fields["AiConfidence"]) if "AiConfidence" in fields else None
        expected = _build_xmp_content(int(fields["Rating"]), fields["Label"], flag,
                                      reason.text or "", confidence)
        normalized = re.sub(r'x:xmptk="Kehpt [0-9.]+(?:a|b|rc)?[0-9]*"',
                            f'x:xmptk="Kehpt {__version__}"', text, count=1)
        return normalized == expected
    except (OSError, ValueError, KeyError, ET.ParseError):
        return False


def _backup_path(xmp_path: Path) -> Path:
    base = xmp_path.with_name(xmp_path.name + BACKUP_SUFFIX)
    candidate, n = base, 0
    while candidate.exists() or candidate.is_symlink():
        n += 1
        candidate = base.with_name(f"{base.name}.{n}")
    return candidate


def _make_backup(xmp_path: Path) -> Optional[Path]:
    """Copy xmp_path to a fresh .kehpt-bak file and verify it. None on failure."""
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
    if xmp_path.is_symlink() or (xmp_path.exists() and not xmp_path.is_file()):
        return PROTECTED, None
    try:
        original = sha256_file(xmp_path) if xmp_path.exists() else None
        foreign = original is not None and not is_kehpt_sidecar(xmp_path)
        if foreign and not overwrite_sidecars:
            return PROTECTED, None
        with staged(xmp_path) as tmp:
            content = _build_xmp_content(rating, label, pick, reason, confidence)
            tmp.write_text(content, encoding="utf-8")
            valid, err = _validate_xmp(tmp)
            if not valid:
                log.error("XMP validation failed for %s: %s", img_path.name, err)
                return FAILED, None
            if original is None:
                publish_new(tmp, xmp_path)
            else:
                if foreign and _make_backup(xmp_path) is None:
                    return FAILED, None
                if xmp_path.is_symlink() or sha256_file(xmp_path) != original:
                    return PROTECTED, None
                os.replace(tmp, xmp_path)
    except (ValueError, OSError) as exc:
        log.error("XMP write failed for %s: %s", img_path.name, exc)
        return FAILED, None

    return (REPLACED if foreign else WRITTEN), xmp_path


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
    counts existing non-Kehpt sidecars that were left untouched;
    `backed_up` counts foreign sidecars that were backed up and replaced
    (they are also included in `written`).
    """
    result = {"written": 0, "failed": 0, "skipped": 0,
              "protected": 0, "backed_up": 0}
    selections = db.get_selections()
    if not selections:
        log.warning("No selections in DB — run selection engine first")
        return result

    # A RAW+JPEG pair shares one sidecar name. Never let the lower-ranked
    # frame overwrite the higher-ranked frame's decision.
    seen = set()
    for sel in selections:
        img_path = Path(sel["path"])

        if not img_path.exists():
            log.warning(f"Source file missing: {img_path}")
            result["skipped"] += 1
            continue

        try:
            confined(db.project_dir, img_path)
        except OSError:
            result["failed"] += 1
            continue
        key = str(img_path.with_suffix(".xmp")).casefold()
        if key in seen:
            result["skipped"] += 1
            continue
        seen.add(key)
        rating     = sel["star"] or 0
        label      = sel["colour_label"] or ""
        pick       = sel["pick_flag"] or ""
        reason     = sel["reason"] or ""
        confidence = sel["ai_confidence"]

        if dry_run:
            xmp = img_path.with_suffix(".xmp")
            foreign = xmp.exists() and not is_kehpt_sidecar(xmp)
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
                    digest = sha256_file(xmp_path)
                    target, present = _unique_target(out / xmp_path.name, digest)
                    if not present:
                        _copy_verified(xmp_path, target, digest)
                except Exception as e:
                    result["failed"] += 1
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
        with staged(output_path) as tmp, open(tmp, "w", newline="", encoding="utf-8") as f:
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
            f.close()
            os.replace(tmp, output_path)
        return True
    except Exception as e:
        log.error(f"CSV export failed: {e}")
        return False
