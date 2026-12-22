"""Check direct OTIO dependencies in a local handover, independently of its manifest."""
import argparse
import json
from pathlib import Path, PurePosixPath
import sys

if __package__:
    from . import oml
else:
    import oml

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
try:
    from adapters.otio import scan
finally:
    sys.path.pop(0)

VIDEO = {".mov", ".mp4"}
MEDIA = VIDEO | {".wav", ".mp3", ".flac", ".jpg", ".jpeg", ".png"}
MAX_EDIT = 8 * 1024 * 1024
MAX_TARGETS = 4000


def _portable(name):
    if not isinstance(name, str) or not name.startswith("data/"):
        return False
    try:
        oml.check_path(name)
    except ValueError:
        return False
    return True


def _crosscheck(raw, refs, alternatives):
    """Second traversal of already bounded JSON. Check the chosen keys without graph edges."""
    active, other = set(), set()
    stack = [json.loads(raw)]
    while stack:
        item = stack.pop()
        if isinstance(item, list):
            stack.extend(item)
        elif isinstance(item, dict):
            kind = item.get("OTIO_SCHEMA")
            if kind == "Clip.1":
                active.add(item["media_reference"]["target_url"])
            elif kind == "Clip.2":
                selected = item["active_media_reference_key"]
                options = item["media_references"]
                active.add(options[selected]["target_url"])
                other.update(ref["target_url"] for key, ref in options.items() if key != selected)
            stack.extend(item.values())
    return active == set(refs) and other - active == set(alternatives)


def audit(root, edit, *, paired_xml=False, declared=None):
    """Return JSON-ready evidence. Require ok before publishing a private stage.

    root contains data/. edit is the exact data/...otio path. Optional declared
    is the iterable of paths selected for recovery, including the edit itself.
    """
    result = dict(ok=False, pairedXml=paired_xml, declaredChecked=declared is not None,
                  required=[], alternatives=[], missing=[], invalid=[], undeclared=[], issues=[])
    issues = result["issues"]
    if not _portable(edit) or not edit.lower().endswith(".otio"):
        issues.append("Select a portable data/ path to an OTIO edit")
        return result
    result["required"] = [edit]
    try:
        with oml.opened(Path(root), edit) as stream:
            raw = stream.read(MAX_EDIT + 1)
    except FileNotFoundError:
        result["missing"].append(edit)
        return result
    except (OSError, ValueError):
        result["invalid"].append(edit)
        return result

    try:
        evidence = scan(raw)
        refs = evidence["refs"]
        options = evidence.get("alternatives", [])
        issues.extend(evidence["issues"])
        if len(refs) + len(options) > MAX_TARGETS:
            issues.append("Too many media targets")
            return result
        if not issues and not _crosscheck(raw, refs, options):
            issues.append("OTIO active reference cross-check failed")
    except (ValueError, RecursionError, KeyError, TypeError):
        issues.append("Unreadable, malformed or unsupported OTIO edit")
        return result

    required, alternatives = {edit}, set()
    parent = edit.rsplit("/", 1)[0]
    for active, targets in ((True, refs), (False, options)):
        for index, target in enumerate(targets, 1):
            # Validate the literal without normalization, percent decoding or URL access.
            name = parent + "/" + target
            if not _portable(name) or PurePosixPath(name).suffix.lower() not in MEDIA:
                if active:
                    issues.append(f"Unsupported active media path or format at target {index}")
                else:
                    result["unlistedAlternatives"] = result.get("unlistedAlternatives", 0) + 1
                continue
            if not active:
                alternatives.add(name)
                continue
            required.add(name)
            path = PurePosixPath(name)
            if paired_xml and path.suffix.lower() in VIDEO:
                required.add(str(path.with_suffix(".XML")))

    result["required"] = sorted(required)
    result["alternatives"] = sorted(alternatives - required)
    if len({name.lower() for name in required}) != len(required):
        issues.append("Active paths collide under case folding")
    if declared is not None:
        result["undeclared"] = sorted(required.difference(declared))
    for name in sorted(required - {edit}):
        try:
            with oml.opened(Path(root), name) as stream:
                if not stream.read(1):
                    result["invalid"].append(name)
        except FileNotFoundError:
            result["missing"].append(name)
        except (ValueError, OSError):
            result["invalid"].append(name)
    result["ok"] = not any(result[k] for k in ("issues", "missing", "invalid", "undeclared"))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="trusted local directory containing data/")
    parser.add_argument("--select", required=True, help="data/...otio path inside the folder")
    parser.add_argument("--paired-xml", action="store_true",
                        help="also require a same-stem .XML for each active MP4 or MOV")
    args = parser.parse_args()
    result = audit(args.folder, args.select, paired_xml=args.paired_xml)
    print(json.dumps(result, indent=2))
    return 0 if result["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
