"""Private frame map. Match presentation order and clock deltas, never nominal fps."""

import hashlib
import json
import struct
import subprocess
import tempfile
from contextlib import contextmanager
from fractions import Fraction
from functools import lru_cache
from itertools import zip_longest

from store import require

PAIR = struct.Struct(">qq")


def digest(path):
    require(
        path.is_file() and not path.is_symlink(), "Missing or unsafe render artifact"
    )
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


@lru_cache(maxsize=256)
def _hash_at(path, stamp):
    return digest(path)


def verified(path, expected):
    """Reuse a verification across range requests while filesystem identity is unchanged."""
    try:
        if not expected or path.parent.is_symlink() or path.is_symlink():
            return False
        st = path.stat()
        return (
            _hash_at(
                path, (st.st_dev, st.st_ino, st.st_size, st.st_ctime_ns, st.st_mtime_ns)
            )
            == expected
        )
    except (OSError, ValueError):
        return False


def stream(probe, kind):
    return next((s for s in probe["streams"] if s["codec_type"] == kind), None)


def probe(path):
    return json.loads(
        subprocess.run(
            [
                "ffprobe",
                "-v",
                "error",
                "-of",
                "json",
                "-show_streams",
                "-show_format",
                "-protocol_whitelist",
                "file,pipe",
                "-i",
                str(path),
            ],
            check=True,
            capture_output=True,
            timeout=3600,
        ).stdout
    )


@contextmanager
def timestamps(path):
    # Spool to disk, keeping memory independent of programme length.
    with tempfile.TemporaryFile() as pts:
        result = subprocess.run(
            [
                "ffprobe",
                "-v",
                "error",
                "-err_detect",
                "explode",
                "-select_streams",
                "v:0",
                "-show_entries",
                "frame=best_effort_timestamp",
                "-of",
                "default=nk=1:nw=1",
                "-protocol_whitelist",
                "file,pipe",
                "-i",
                str(path),
            ],
            check=True,
            stdout=pts,
            stderr=subprocess.PIPE,
            timeout=3600,
        )
        require(not result.stderr, "Decoder errors in video frames")
        pts.seek(0)
        yield (int(line) for line in pts if line.strip())


def audio_offset(probe, first):
    audio = stream(probe, "audio")
    if not audio:
        return None
    require("start_time" in audio, "Unknown audio offset")
    return Fraction(audio["start_time"]) - first


def build(source, original, stage):
    proxy = stage / "proxy.mp4"
    rendered = probe(proxy)
    before, after = stream(original, "video"), stream(rendered, "video")
    require(before and after, "Missing video stream")
    src_unit, dst_unit = Fraction(before["time_base"]), Fraction(after["time_base"])
    require(src_unit > 0 and dst_unit > 0, "Invalid video clock")
    frame_path = stage / "frames.bin"
    count = 0
    last_src = last_dst = None
    drift = Fraction(0)
    with timestamps(source) as a, timestamps(proxy) as b, frame_path.open("xb") as out:
        for src, dst in zip_longest(a, b):
            require(
                src is not None and dst is not None, "Frame count changed during encode"
            )
            if count:
                require(
                    src > last_src and dst > last_dst,
                    "Non-increasing presentation timestamp",
                )
            else:
                first_src, first_dst = src, dst
            delta = abs((src - first_src) * src_unit - (dst - first_dst) * dst_unit)
            require(delta <= dst_unit, "Proxy drift exceeds one proxy clock tick")
            drift = max(drift, delta)
            out.write(PAIR.pack(src, dst))
            last_src, last_dst = src, dst
            count += 1
    require(count, "No decodable frames")
    # Check the first frame against the container's origin as well as inter-frame spacing.
    origin = Fraction(original["format"].get("start_time", "0"))
    require(
        abs(first_src * src_unit - origin - first_dst * dst_unit)
        <= max(Fraction(1, 1000), dst_unit),
        "Proxy start differs from source timeline",
    )
    end = (int(after["duration_ts"]) + first_dst) * dst_unit
    require(end > last_dst * dst_unit, "Invalid final frame duration")
    a = audio_offset(original, first_src * src_unit)
    b = audio_offset(rendered, first_dst * dst_unit)
    require((a is None) == (b is None), "Audio track changed")
    audio = None
    if a is not None:
        # AAC priming can move the first packet by one AAC frame plus MP4 timescale rounding.
        tolerance = Fraction(
            1024, int(stream(rendered, "audio")["sample_rate"])
        ) + Fraction(2, 1000)
        require(
            abs(a - b) <= tolerance,
            "Audio offset changed beyond one AAC frame plus 2 ms",
        )
        audio = {
            "sourceOffset": str(a),
            "proxyOffset": str(b),
            "tolerance": str(tolerance),
        }
    return {
        "frames": count,
        "sourceTimeBase": str(src_unit),
        "proxyTimeBase": str(dst_unit),
        "firstSourcePts": first_src,
        "firstProxyPts": first_dst,
        "proxyEnd": str(end),
        "maxDrift": str(drift),
        "audio": audio,
        "duration": rendered["format"]["duration"],
    }


def locate(vault, rev, fid, ms):
    require(type(ms) is int and ms >= 0, "Choose a non-negative time in milliseconds")
    with vault.connect() as db:
        row = db.execute(
            "SELECT info,digest FROM assets WHERE rev=? AND fid=?", (rev, fid)
        ).fetchone()
        require(row, "Unknown file")
        info = json.loads(row["info"])
    require(
        "render" in info and "timeline" in info,
        "Index the video before looking up a frame",
    )
    clock = info["timeline"]
    path = vault.root / "renders" / info["render"] / "frames.bin"
    require(
        verified(path, info["artifacts"]["frames.bin"])
        and verified(path.with_name("proxy.mp4"), info["artifacts"]["proxy.mp4"])
        and path.stat().st_size == clock["frames"] * PAIR.size,
        "Proxy or frame map changed. Reindex this revision",
    )
    when = Fraction(ms, 1000)
    unit = Fraction(clock["proxyTimeBase"])
    require(
        clock["firstProxyPts"] * unit <= when < Fraction(clock["proxyEnd"]),
        "Outside video frame range",
    )
    with path.open("rb") as handle:

        def read(index):
            handle.seek(index * PAIR.size)
            return PAIR.unpack(handle.read(PAIR.size))

        lo, hi = 0, clock["frames"]
        while lo + 1 < hi:
            mid = (lo + hi) // 2
            if read(mid)[1] * unit <= when:
                lo = mid
            else:
                hi = mid
        src, dst = read(lo)
    return {
        "file": fid,
        "revision": rev,
        "sourceDigest": row["digest"],
        "proxyDigest": info["artifacts"]["proxy.mp4"],
        "frame": lo,
        "proxyMs": ms,
        "proxyPts": dst,
        "proxyTimeBase": str(unit),
        "sourcePts": src,
        "sourceTimeBase": clock["sourceTimeBase"],
        "sourceSeconds": str(src * Fraction(clock["sourceTimeBase"])),
    }


def save_frame(vault, hit, output):
    """Decode in presentation order to avoid keyframe rounding and container offsets."""
    require(
        output.suffix.lower() == ".png"
        and not output.exists()
        and not output.is_symlink()
        and not output.resolve().is_relative_to(vault.root.resolve()),
        "Choose a new external PNG",
    )
    rev = hit["revision"]
    vault.check(rev)
    with vault.connect() as db:
        row = db.execute(
            "SELECT path,digest FROM assets WHERE rev=? AND fid=?", (rev, hit["file"])
        ).fetchone()
        require(
            row and row["digest"] == hit["sourceDigest"], "Different source version"
        )
    source = vault.folder(rev) / row["path"]
    frame = int(hit["frame"])
    raw = subprocess.run(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            str(source),
            "-map",
            "0:v:0",
            "-map_metadata",
            "-1",
            "-map_metadata:s",
            "-1",
            "-vf",
            f"select=eq(n\\,{frame})",
            "-frames:v",
            "1",
            "-c:v",
            "png",
            "-f",
            "image2pipe",
            "-",
        ],
        capture_output=True,
        check=True,
        timeout=3600,
    ).stdout
    require(raw.startswith(b"\x89PNG\r\n\x1a\n"), "No frame at that moment")
    with output.open("xb") as stream:
        stream.write(raw)
