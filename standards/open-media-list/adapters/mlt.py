"""Read-only, partial dependency scan for flat MLT XML. Never load MLT itself."""
from collections import Counter
import re
from xml.etree import ElementTree as ET


_ID = re.compile(r"[A-Za-z_][A-Za-z0-9_.-]{0,127}")
_UINT = re.compile(r"0|[1-9][0-9]{0,8}")
_PROFILE = {"width", "height", "progressive", "frame_rate_num", "frame_rate_den",
            "sample_aspect_num", "sample_aspect_den", "display_aspect_num",
            "display_aspect_den", "colorspace"}
_DECLARATION = re.compile(
    r"""<\?xml\s+version\s*=\s*(?:"1\.0"|'1\.0')"""
    r"""(?:\s+encoding\s*=\s*(?:"[Uu][Tt][Ff]-8"|'[Uu][Tt][Ff]-8'))?\s*\?>"""
)


def _parse(data):
    if not isinstance(data, bytes) or len(data) > 1_048_576:
        raise ValueError("Expected at most 1 MiB of MLT XML")
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        raise ValueError("Expected UTF-8 MLT XML") from None
    # Parse Unicode only. Block all declarations, references and processing
    # instructions except the optional XML 1.0 header before invoking Expat.
    header = _DECLARATION.match(text)
    body = text[header.end():] if header else text
    if any(token in body for token in ("\0", "<!", "<?", "&")):
        raise ValueError("Blocked XML construct")
    try:
        return ET.fromstring(text), bool(re.search(r"\sxmlns(?:\s*=|:)", body))
    except ET.ParseError:
        raise ValueError("Malformed MLT XML") from None


def scan(data: bytes) -> dict:
    """Return candidate resource strings and gaps, without resolving any paths.

    The caller must check every path, including when there are no issues.
    Gaps invalidate any claim of complete coverage. Labels never echo XML.
    """
    root, namespaces = _parse(data)
    refs, issues = [], set()
    if root.tag != "mlt":
        return {"refs": [], "issues": ["unsupported MLT document root"]}
    if namespaces or set(root.attrib) != {"producer"}:
        issues.add("unsupported MLT root attributes or namespaces")
    if any((node.tail or "").strip() or
           (node.tag != "property" and (node.text or "").strip()) for node in root.iter()):
        issues.add("unexpected MLT text")

    children = list(root)
    if children and children[0].tag == "profile":
        profile = children.pop(0)
        if (len(profile) or set(profile.attrib) != _PROFILE
                or profile.get("progressive") not in ("0", "1")
                or any(not _UINT.fullmatch(v) or (k != "progressive" and v == "0")
                       for k, v in profile.items())):
            issues.add("unsupported MLT profile")
    tractor = children.pop() if children and children[-1].tag == "tractor" else None
    if tractor is None:
        issues.add("missing final MLT tractor")
    if not children or any(c.tag != "producer" for c in children):
        issues.add("unsupported MLT top-level structure")

    ids, tracks, ends = [], [], set()
    for node in root:
        if node.tag not in ("producer", "tractor"):
            continue
        if set(node.attrib) != {"id", "in", "out"}:
            issues.add("unsupported MLT producer or tractor attributes")
        if not _ID.fullmatch(node.get("id", "")):
            issues.add("invalid MLT identifier")
        # This adapter only claims full coverage of aligned, untrimmed spans.
        if node.get("in") != "0" or not _UINT.fullmatch(node.get("out", "")):
            issues.add("unsupported MLT frame range")
        ends.add(node.get("out"))
        if node.tag != "producer":
            continue
        ids.append(node.get("id"))
        props = {}
        for child in node:
            name = child.get("name")
            if (child.tag != "property" or set(child.attrib) != {"name"} or len(child)
                    or name not in {"resource", "mlt_service", "audio_index", "video_index"}):
                issues.add("unsupported MLT producer child or property")
                continue
            props.setdefault(name, []).append(child.text or "")
        if any(len(values) != 1 for values in props.values()):
            issues.add("duplicate MLT property")
        for index in ("audio_index", "video_index"):
            if any(v != "-1" and not _UINT.fullmatch(v) for v in props.get(index, [])):
                issues.add("unsupported MLT stream index")
        if props.get("mlt_service") != ["avformat"]:
            issues.add("unsupported MLT producer service")
            continue
        if not props.get("resource"):
            issues.add("missing MLT resource")
        for raw in props.get("resource", []):
            # Only literal media filenames. Nested projects, sequences,
            # protocols and extensionless resources need a different scanner.
            if (not raw or raw != raw.strip() or raw.startswith("/")
                    or any(c in raw for c in ":?#%*[]{}$|\\")
                    or any(ord(c) < 32 for c in raw)
                    or not raw.lower().endswith((".mp4", ".mov", ".mkv", ".wav"))):
                issues.add("unsupported or empty MLT resource")
            else:
                refs.append(raw)

    if len(ends) > 1:
        issues.add("unaligned MLT frame ranges")
    if tractor is not None:
        if tractor.get("id") != root.get("producer") or tractor.get("id") in ids:
            issues.add("ambiguous MLT output tractor")
        for track in tractor:
            if (track.tag != "track" or len(track)
                    or set(track.attrib) - {"producer", "hide"}
                    or track.get("hide") not in (None, "audio", "video")):
                issues.add("unsupported MLT track or tractor child")
                continue
            tracks.append(track.get("producer"))
    if not ids or len(set(ids)) != len(ids) or Counter(ids) != Counter(tracks):
        issues.add("unresolved, duplicate or unused MLT producer")
    return {"refs": refs, "issues": sorted(issues)}
