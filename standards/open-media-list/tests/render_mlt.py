"""Render and compare two copies of the exact bundled MLT fixture, offline."""
import argparse
from fractions import Fraction
from hashlib import sha256
import json
from pathlib import Path
import struct
import subprocess
import tempfile

CARD_A = "A/C0001.MP4"
CARD_B = "B/C0001.MP4"
TONE = "sound/tone.wav"
# Pin both the executable edit description and every decoded source independently
# of the input manifests. No arbitrary MLT XML or external URLs reach the renderer.
HASHES = {
    "cut.mlt": "32c4041adf29e3d118066c7bab0716b0f5dd4762e483ceaba030dca48c6e71f0",
    CARD_A: "5106227382dbba5ebc125d9e62496d8310b5109e7c8aaf57fbbd383b3d0c54e5",
    CARD_B: "88b4d9fd39b093b4b445c268d37ec3890f3bf15a0e0e4d0d3f3c1a40552c573c",
    TONE: "29064efa631f7dcaa1e429ecb662939c8528d85e5c066205b80bcf021e393adc",
}
FRAME = 320 * 180 * 3 // 2  # 8-bit planar YUV 4:2:0
SAMPLES = 48000


def require(condition, message):
    if not condition:
        raise ValueError(message)


def stage(source, dest, key):
    path = source / key
    require(path.is_file(), f"Missing regular file: {path}")
    with path.open("rb") as stream:
        data = stream.read(100001)  # All four fixtures are smaller than 100 KB.
    require(sha256(data).hexdigest() == HASHES[key], f"Unexpected fixture SHA-256: {path}")
    target = dest / key
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(data)


def run(root, *args):
    # Fixed tool path, no inherited MLT profiles, browser/display or user config.
    env = {"PATH": "/usr/bin:/bin", "LC_ALL": "C", "HOME": str(root),
           "XDG_CONFIG_HOME": str(root / "config"), "TMPDIR": str(root)}
    proc = subprocess.run(args, cwd=root, env=env, stdin=subprocess.DEVNULL,
                          capture_output=True, timeout=30)
    if proc.returncode:
        raise ValueError(f"{args[0]} failed: {proc.stderr.decode(errors='replace')[-1000:]}")
    return proc.stdout


def decode(root, source, kind):
    options = (["-map", "0:v:0", "-fps_mode", "passthrough", "-pix_fmt", "yuv420p",
                "-f", "rawvideo"] if kind == "video" else ["-map", "0:a:0", "-f", "s16le"])
    return run(root, "ffmpeg", "-nostdin", "-v", "error", "-xerror",
               "-protocol_whitelist", "file", "-i", source, *options, "pipe:1")


def render(root, label):
    movie = f"{label}.mkv"
    run(root, "melt", "-silent", "-loglevel", "error", f"{label}/cut.mlt",
        "-consumer", f"avformat:{movie}", "vcodec=ffv1", "pix_fmt=yuv420p",
        "acodec=pcm_s16le", "channels=1", "frequency=48000", "real_time=-1", "threads=1")
    info = json.loads(run(root, "ffprobe", "-v", "error", "-of", "json",
                          "-show_streams", "-show_format", movie))
    video, audio = info["streams"]
    require((video["codec_name"], video["width"], video["height"]) == ("ffv1", 320, 180)
            and Fraction(video["avg_frame_rate"]) == 24, f"{label}: wrong video profile")
    require((audio["codec_name"], audio["channels"], int(audio["sample_rate"]))
            == ("pcm_s16le", 1, SAMPLES), f"{label}: wrong audio profile")
    require(Fraction(info["format"]["duration"]) == 1
            and all(Fraction(s["start_time"]) == 0 for s in (video, audio)),
            f"{label}: expected one second starting at zero")
    frames = decode(root, movie, "video")
    pcm = decode(root, movie, "audio")
    require(len(frames) == 24 * FRAME and len(pcm) == 2 * SAMPLES,
            f"{label}: incorrect frame or sample count")
    print(f"PASS {label}: 24 frames at 24 fps, 320x180, 48000 mono samples, 1 second")
    return frames, pcm


def frame_errors(frames, source):
    require(len(frames) == len(source), "Unexpected reference duration")
    for i in range(0, len(frames), FRAME):
        pairs = zip(frames[i:i + FRAME], source[i:i + FRAME])
        yield sum(abs(x - y) for x, y in pairs) / FRAME


def cycles(pcm):
    # Ignore the AAC encoder's trailing padding on the camera reference.
    samples = struct.unpack_from("<48000h", pcm)
    return sum(a <= 0 < b for a, b in zip(samples, samples[1:]))


def verify(root, original, restored):
    require(not original.samefile(restored), "Supply two distinct data directories")
    for label, directory in [("original", original), ("restored", restored)]:
        for key in ("cut.mlt", CARD_B, TONE):
            stage(directory, root / label, key)
    bundled = Path(__file__).resolve().parents[1] / "examples/complete/data"
    stage(bundled, root / "control", CARD_A)
    frames, pcm = render(root, "original")
    recovered, sound = render(root, "restored")
    require(frames == recovered, "Restored frame bytes differ")
    require(pcm == sound, "Restored audio samples differ")
    print(f"PASS identical decoded YUV420p SHA-256 {sha256(frames).hexdigest()}")
    print(f"PASS identical decoded PCM16LE SHA-256 {sha256(pcm).hexdigest()}")

    # MLT may convert chroma, so test image similarity to each input separately.
    worst_b = max(frame_errors(frames, decode(root, "original/" + CARD_B, "video")))
    best_a = min(frame_errors(frames, decode(root, "control/" + CARD_A, "video")))
    require(worst_b < 1 and best_a > 50, "Unexpected image source")
    print(f"PASS per-frame mean absolute error: B max {worst_b:.4f}, A min {best_a:.4f}")
    camera = decode(root, "original/" + CARD_B, "audio")
    require(pcm == decode(root, "original/" + TONE, "audio") and cycles(pcm) == 220,
            "Sound differs from the external 220 Hz WAV")
    require(870 <= cycles(camera) <= 890, "Invalid camera audio control")
    print(f"PASS exact WAV samples, 220 rising zero crossings versus {cycles(camera)} on camera B")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("original_data_dir", type=Path)
    cli.add_argument("restored_data_dir", type=Path)
    args = cli.parse_args()
    try:
        with tempfile.TemporaryDirectory(prefix="mlt-check-") as work:
            verify(Path(work), args.original_data_dir, args.restored_data_dir)
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired, struct.error) as error:
        cli.exit(1, f"FAIL: {error}\n")
