"""Optional offline metadata and closed captions for deep library scans."""

import json
import re
import shutil
import subprocess
from fractions import Fraction

PLAYABLE = {".mp4", ".webm", ".mov", ".mp3", ".wav", ".ogg", ".m4a", ".flac"}
AV_FORMATS = PLAYABLE | {".avi", ".mkv", ".mxf", ".m4v", ".mpg", ".mpeg"}


def probe(path):
    """Ask a locally installed FFprobe for bounded stream metadata only."""
    executable = shutil.which("ffprobe")
    if not executable:
        return {}
    try:
        result = subprocess.run(
            [
                executable,
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-show_entries",
                "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,sample_rate:stream_tags=timecode:format=bit_rate,duration:format_tags=timecode",
                "-of",
                "json",
                str(path.resolve()),
            ],
            capture_output=True,
            timeout=12,
            check=True,
        )
        details = json.loads(result.stdout)
        fmt = details.get("format", {})
        data = {}
        if fmt.get("duration"):
            data["Duration"] = f"{float(fmt['duration']):.2f} s"
        if fmt.get("bit_rate"):
            data["Bitrate"] = f"{int(fmt['bit_rate']) / 1000:,.0f} kbps"
        for stream in details.get("streams", []):
            if stream.get("codec_type") == "video" and "Video" not in data:
                data["Video"] = stream.get("codec_name", "unknown")
                if stream.get("width") and stream.get("height"):
                    data["Dimensions"] = f"{stream['width']} × {stream['height']}"
                if stream.get("pix_fmt"):
                    data["Pixel format"] = stream["pix_fmt"]
                if stream.get("avg_frame_rate") not in (None, "0/0"):
                    data["Frame rate"] = (
                        f"{float(Fraction(stream['avg_frame_rate'])):.3f} fps"
                    )
            elif stream.get("codec_type") == "audio" and "Audio" not in data:
                data["Audio"] = stream.get("codec_name", "unknown")
                if stream.get("sample_rate"):
                    data["Sample rate"] = f"{stream['sample_rate']} Hz"
            code = stream.get("tags", {}).get("timecode") or fmt.get("tags", {}).get(
                "timecode"
            )
            if code:
                data["Timecode"] = code
        return data
    except (OSError, subprocess.SubprocessError, ValueError, ZeroDivisionError):
        return {}


def captions(path):
    """Index adjacent SRT or WebVTT text without executing or fetching anything."""
    for extension in (".srt", ".vtt", ".SRT", ".VTT"):
        sidecar = path.with_suffix(extension)
        if not sidecar.is_symlink() and sidecar.is_file():
            with sidecar.open("rb") as source:
                text = source.read(2 * 1024 * 1024).decode(
                    "utf-8-sig", errors="replace"
                )
            return " ".join(
                re.sub(r"<[^>]*>", "", line.strip())
                for line in text.splitlines()
                if line.strip()
                and not line.strip().isdigit()
                and "-->" not in line
                and line.strip() != "WEBVTT"
            )
    return ""
