"""Bounded JSON-only discovery of candidate media in a subset of OTIO.

No file access, media linker, plugins or URL resolution. The caller must treat
refs as untrusted, potentially private strings. Issues are fixed safe labels.
A clean result concerns reference discovery only, never playback or validity.
"""
import json
import math


_MAX_BYTES = 8 * 1024 * 1024
_MAX_DEPTH = 64
_MAX_VALUES = 250_000


def _unique(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError("Duplicate JSON member")
        out[key] = value
    return out


def _number(token):
    if len(token) > 128:
        raise ValueError("Excessive numeric precision")
    value = float(token)
    if not math.isfinite(value):
        raise ValueError("Nonfinite JSON number")
    return value


def _decode(data):
    if not isinstance(data, bytes) or len(data) > _MAX_BYTES:
        raise ValueError("Expected OTIO bytes within size limit")
    try:
        root = json.loads(data.decode("utf-8"), object_pairs_hook=_unique,
                          parse_int=_number, parse_float=_number, parse_constant=_number)
    except (ValueError, RecursionError):
        raise ValueError("Invalid or excessive OTIO JSON") from None

    # Include opaque metadata and ignored constructs in all resource checks.
    count = 0

    def check(value, depth):
        nonlocal count
        count += 1
        if depth > _MAX_DEPTH or count > _MAX_VALUES:
            raise ValueError("OTIO structure exceeds limits")
        if isinstance(value, dict):
            for key, child in value.items():
                check(key, depth + 1)
                check(child, depth + 1)
        elif isinstance(value, list):
            for child in value:
                check(child, depth + 1)
        elif isinstance(value, str):
            try:
                value.encode("utf-8")
            except UnicodeEncodeError:
                raise ValueError("Invalid Unicode in OTIO JSON") from None

    check(root, 1)
    return root


def _valid_time(value):
    return (isinstance(value, dict) and value.get("OTIO_SCHEMA") == "RationalTime.1"
            and set(value) == {"OTIO_SCHEMA", "rate", "value"}
            and type(value["rate"]) is float and value["rate"] > 0
            and type(value["value"]) is float)


def _valid_range(value):
    return (isinstance(value, dict) and value.get("OTIO_SCHEMA") == "TimeRange.1"
            and set(value) == {"OTIO_SCHEMA", "start_time", "duration"}
            and _valid_time(value["start_time"]) and _valid_time(value["duration"])
            and value["duration"]["value"] >= 0)


_COMMON = {"OTIO_SCHEMA", "metadata", "name"}
_ITEM = {"source_range", "effects", "markers", "enabled", "color"}
_FIELDS = {
    "Timeline.1": {"tracks", "global_start_time"},
    "Stack.1": _ITEM | {"children"},
    "Track.1": _ITEM | {"children", "kind"},
    "Gap.1": _ITEM,
    "Clip.1": _ITEM | {"media_reference"},
    "Clip.2": _ITEM | {"media_references", "active_media_reference_key"},
    "ExternalReference.1": {"available_range", "available_image_bounds", "target_url"},
}


def scan(data: bytes) -> dict:
    """Return distinct raw targets and uncertainty labels, in discovery order.

    A Clip.2 contributes its selected media to refs. Other literal paths are
    offered separately, with active usage anywhere in the edit taking priority.
    An unresolved selection contributes candidates only and raises an issue.
    Disabled items stay in the scan and are flagged for review.
    """
    targets = {}
    candidates = {}
    issues = {}

    def warn(label):
        issues[label] = None

    def inspect(node, schema):
        if node.keys() - _COMMON - _FIELDS[schema]:
            warn("OTIO contains unsupported fields")
        if any(node.get(key) is not None and not isinstance(node[key], str)
               for key in ("name", "color")):
            warn("OTIO unsupported descriptive fields")
        if node.get("metadata", {}) != {}:
            warn("OTIO custom metadata requires review")
        if node.get("effects", []) != []:
            warn("OTIO effects require review")
        if node.get("markers", []) != []:
            warn("OTIO markers require review")
        if node.get("enabled", True) is not True:
            warn("OTIO disabled or ambiguous item included")
        for key in ("source_range", "available_range"):
            if node.get(key) is not None and not _valid_range(node[key]):
                warn("OTIO time range requires review")
        if node.get("available_image_bounds") is not None:
            warn("OTIO image bounds require review")

    def reference(ref, *, active=True):
        kind = ref.get("OTIO_SCHEMA") if isinstance(ref, dict) else None
        if kind == "MissingReference.1" or kind is None:
            warn("OTIO missing media reference")
        elif kind != "ExternalReference.1":
            warn("OTIO unsupported media reference")
        else:
            inspect(ref, kind)
            url = ref.get("target_url")
            if isinstance(url, str) and any(ord(ch) < 32 or 127 <= ord(ch) <= 159 for ch in url):
                raise ValueError("Invalid control character in OTIO target")
            if not isinstance(url, str) or not url.strip():
                warn("OTIO missing media target")
            elif active:
                targets[url] = None
            else:
                candidates[url] = None

    def variants(clip):
        refs = clip.get("media_references")
        if not isinstance(refs, dict) or not refs:
            warn("OTIO missing media references")
            return
        key = clip.get("active_media_reference_key")
        if not isinstance(key, str) or not key.strip() or key not in refs:
            warn("OTIO active media selection unresolved")
            key = None
        else:
            reference(refs[key])
        for other in sorted(refs):
            if other != key:
                reference(refs[other], active=False)

    def visit(node, allowed):
        schema = node.get("OTIO_SCHEMA") if isinstance(node, dict) else None
        if schema not in allowed:
            warn("OTIO unsupported or misplaced timeline item")
            return
        inspect(node, schema)
        if schema == "Timeline.1":
            if node.get("global_start_time") is not None and not _valid_time(node["global_start_time"]):
                warn("OTIO start time requires review")
            visit(node.get("tracks"), ("Stack.1",))
        elif schema in ("Stack.1", "Track.1"):
            if schema == "Track.1" and node.get("kind", "Video") not in ("Video", "Audio"):
                warn("OTIO track kind requires review")
            children = node.get("children")
            if not isinstance(children, list):
                warn("OTIO missing timeline children")
                return
            for child in children:
                visit(child, ("Track.1", "Stack.1", "Clip.1", "Clip.2", "Gap.1"))
        elif schema == "Clip.1":
            reference(node.get("media_reference"))
        elif schema == "Clip.2":
            variants(node)
        # A Gap.1 has no media of its own.

    visit(_decode(data), ("Timeline.1",))
    if not targets and not candidates:
        warn("OTIO no external media targets found")
    result = {"refs": list(targets), "issues": list(issues)}
    alternatives = [url for url in candidates if url not in targets]
    if alternatives:
        result["alternatives"] = alternatives
    return result
