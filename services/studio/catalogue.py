"""Resolve operator metadata and project only explicitly reviewed values into shared views."""

import json
import math
import re
from uuid import uuid4

from store import audit, require, sha

# ExifTool -G1 families. Order is per property, never the extractor's dictionary order.
SOURCES = {
    "title": ("XMP-dc:Title", "IPTC:ObjectName", "IFD0:XPTitle"),
    "creator": ("XMP-dc:Creator", "IPTC:By-line", "IFD0:Artist"),
    "description": (
        "XMP-dc:Description",
        "IPTC:Caption-Abstract",
        "IFD0:ImageDescription",
    ),
    "rights": ("XMP-dc:Rights", "IPTC:CopyrightNotice", "IFD0:Copyright"),
    "credit": ("XMP-photoshop:Credit", "IPTC:Credit"),
    "rating": ("XMP-xmp:Rating", "IFD0:Rating"),
    "captured": (
        "ExifIFD:DateTimeOriginal",
        "XMP-exif:DateTimeOriginal",
        "XMP-photoshop:DateCreated",
    ),
    "camera": ("IFD0:Model", "XMP-tiff:Model"),
    "timecode": ("ffprobe.video", "ffprobe.format", "XMP-xmpDM:StartTimecodeTimeValue"),
}
# Even explicit approval cannot expose the database row, path, raw tags or spans.
SHAREABLE = {
    "meta." + key
    for key in ("title", "description", "rights", "credit", "rating", "timecode")
}
CUSTOM = re.compile(r"custom\.[A-Za-z][A-Za-z0-9_-]{0,63}")
TECHNICAL = {"width", "height", "duration", "codec_name", "avg_frame_rate", "mode"}


def scalar(value):
    return type(value) in (str, int, bool) or (
        type(value) is float and math.isfinite(value)
    )


def overrides(data):
    require(
        isinstance(data, dict) and data.keys() <= SOURCES.keys(),
        "Unknown metadata property",
    )
    for key, val in data.items():
        if key == "rating":
            require(
                type(val) is int and -1 <= val <= 5,
                "Use an integer rating from -1 to 5",
            )
        else:
            require(isinstance(val, str) and val.strip(), "Use nonempty metadata text")
    return data


def resolve(info):
    raw = dict(info.get("embedded", {}))
    raw["ffprobe.video"] = info.get("stream_timecode", info.get("timecode"))
    raw["ffprobe.format"] = info.get("format_timecode")
    result = {}
    for key, sources in SOURCES.items():
        candidates = {}
        if key in info.get("overrides", {}):
            candidates["operator"] = info["overrides"][key]
        for source in sources:
            value = raw.get(source)
            if isinstance(value, list) and all(isinstance(s, str) for s in value):
                value = " / ".join(value)
            if scalar(value) and str(value).strip():
                candidates[source] = value
        if candidates:
            origin = next(iter(candidates))
            value = candidates[origin]
            result[key] = {
                "value": value,
                "source": origin,
                "conflict": any(v != value for v in candidates.values()),
                "candidates": candidates,
            }
    return result


def columns(info):
    result = {"custom." + k: v for k, v in info.get("custom", {}).items()}
    for name, record in resolve(info).items():
        for prefix, prop in (
            ("meta", "value"),
            ("source", "source"),
            ("conflict", "conflict"),
        ):
            result[prefix + "." + name] = record[prop]
    return result


def check_fields(fields):
    require(
        isinstance(fields, list)
        and fields
        and all(isinstance(k, str) and k.strip() for k in fields)
        and len(set(fields)) == len(fields),
        "Select distinct nonempty field names",
    )


def shareable(key):
    return key in SHAREABLE or key in TECHNICAL or CUSTOM.fullmatch(key) is not None


def projection(info, fields):
    flat = columns(info)
    result = {}
    for key in fields:
        require(shareable(key), "Restricted field in sharing request")
        value = info.get(key) if key in TECHNICAL else flat.get(key)
        require(scalar(value), "Missing or unsupported field in sharing request")
        origin = (
            flat.get("source." + key[5:])
            if key.startswith("meta.")
            else ("operator" if key.startswith("custom.") else "ffprobe")
        )
        result[key] = {"value": value, "source": origin}
    return result


def token(rev, fid, approved):
    return sha(
        json.dumps(
            [rev, fid, approved], sort_keys=True, allow_nan=False, separators=(",", ":")
        ).encode()
    )


def approved_values(rev, fid, info):
    saved = info.get("sharing")
    if not saved:
        return {}
    try:
        values = projection(info, saved["fields"])
    except ValueError:
        return {}
    if saved["token"] != token(rev, fid, values):
        return {}
    return {field: entry["value"] for field, entry in values.items()}


def refresh(rev, fid, info):
    if "sharing" in info and not approved_values(rev, fid, info):
        del info["sharing"]


def metadata(vault, rev, fid):
    with vault.connect() as db:
        row = db.execute(
            "SELECT info FROM assets WHERE rev=? AND fid=?", (rev, fid)
        ).fetchone()
        require(row, "Unknown file")
        info = json.loads(row[0])
        return {
            "resolved": resolve(info),
            "custom": info.get("custom", {}),
            "shared": sorted(approved_values(rev, fid, info)),
        }


def share(vault, rev, fid, fields=None, expect=None, clear=False):
    """Local two-step approval. Nothing is sent. Replace approvals for this file only."""
    with vault.exclusive(), vault.connect() as db:
        db.execute("BEGIN IMMEDIATE")
        row = db.execute(
            "SELECT info FROM assets WHERE rev=? AND fid=?", (rev, fid)
        ).fetchone()
        require(row, "Unknown file")
        info = json.loads(row[0])
        if clear:
            require(
                fields is None and expect is None,
                "Clear cannot be combined with other options",
            )
            info.pop("sharing", None)
        else:
            check_fields(fields)
            approved = projection(info, fields)
            current = token(rev, fid, approved)
            if expect is None:
                return {
                    "revision": rev,
                    "file": fid,
                    "preview": approved,
                    "planToken": current,
                }
            require(expect == current, "Values changed. Preview the fields again")
            info["sharing"] = {
                "fields": fields,
                "token": current,
                "approval": uuid4().hex,
            }
        db.execute(
            "UPDATE assets SET info=? WHERE rev=? AND fid=?",
            (json.dumps(info), rev, fid),
        )
        result = {"revision": rev, "file": fid, "shared": fields or []}
        audit(db, "operator", "share-fields", result)
        return result


def shared_rows(db, rev, query, fields):
    """Filter before matching. Hidden text, rows and unapproved field names stay private."""
    if fields is not None:
        check_fields(fields)
        require(
            all(k == "fid" or shareable(k) for k in fields),
            "Restricted shared view column",
        )
    rows = []
    available = set()
    for row in db.execute(
        "SELECT fid,info FROM assets WHERE rev=? ORDER BY fid", (rev,)
    ):
        values = approved_values(rev, row["fid"], json.loads(row["info"]))
        if values:
            available.update(values)
            rows.append({"fid": row["fid"], **values})
    ids_only = fields == ["fid"]
    if fields is None:
        fields = ["fid", *sorted(available)]
    else:
        fields = [k for k in fields if k == "fid" or k in available]
    require(fields, "No approved columns in this selection")
    found = []
    for row in rows:
        # A file with no approved value in the requested columns must not reveal its ID.
        if not ids_only and not any(k != "fid" and k in row for k in fields):
            continue
        projected = {k: row.get(k) for k in fields}
        if any(
            query.casefold() in str(v).casefold()
            for v in projected.values()
            if v is not None
        ):
            found.append(projected)
    return fields, found
