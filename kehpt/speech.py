"""Optional on-device speech indexing for local audio and video."""

import itertools
import json
from pathlib import Path

import numpy as np

from . import catalog, models
from .delivery import sha256_file
from .media import AV_FORMATS
from .storage import confined

RATE = 16000
WINDOW_SECONDS = 120


def load_model():
    try:
        from faster_whisper import WhisperModel
    except ImportError as exc:
        raise ValueError(
            "Install Kehpt with the [speech] extra to transcribe media."
        ) from exc
    if not all(models.is_downloaded(name) for name in models.SPEECH_MODELS):
        raise ValueError("Missing or damaged speech model. Run kehpt setup --speech.")
    try:
        return WhisperModel(
            str(models.model_path("speech_weights").parent),
            device="cpu",
            compute_type="int8",
            cpu_threads=4,
            local_files_only=True,
        )
    except Exception as exc:
        raise ValueError(f"Could not load the local Whisper model: {exc}") from exc


def audio_windows(path):
    """Decode the first audio stream in bounded windows instead of loading a whole shoot."""
    import av

    resampler = av.AudioResampler(format="fltp", layout="mono", rate=RATE)
    with av.open(path, options={"protocol_whitelist": "file"}) as media:
        if not media.streams.audio:
            return
        block = np.empty(WINDOW_SECONDS * RATE, dtype=np.float32)
        used = 0
        for frame in itertools.chain(media.decode(audio=0), [None]):
            if frame is not None:
                frame.pts = None
            for mono in resampler.resample(frame):
                samples = mono.to_ndarray().ravel()
                while samples.size:
                    n = min(block.size - used, samples.size)
                    block[used : used + n] = samples[:n]
                    samples = samples[n:]
                    used += n
                    if used == block.size:
                        yield block
                        used = 0
        if used:
            yield block[:used]


def transcribe_file(path, model, language):
    records = []
    offset = 0.0
    detected = language
    for samples in audio_windows(path):
        if np.max(np.abs(samples)) > 0.0001:
            segments, info = model.transcribe(
                samples,
                language=detected,
                beam_size=3,
                vad_filter=True,
                condition_on_previous_text=False,
            )
            for segment in segments:
                text = segment.text.strip()
                if text:
                    detected = info.language
                    records.append([round(offset + segment.start, 2), text])
        offset += len(samples) / RATE
    return detected, records


def transcribe(folder, drive, ids=(), language=None, force=False, progress=None):
    """Commit each finished file independently. A failure never replaces a good transcript."""
    result = {"transcribed": 0, "cached": 0, "silent": 0, "errors": []}
    with catalog.connect(folder) as db:
        rows = db.execute(
            """
            SELECT a.*,d.root,t.version,t.requested FROM assets a
            JOIN drives d ON a.drive=d.id LEFT JOIN speech t ON t.asset=a.id
            WHERE d.name=? AND a.present=1 ORDER BY a.id
        """,
            (drive,),
        ).fetchall()
        selected = set(ids)
        files = [
            r
            for r in rows
            if (not selected or r["id"] in selected)
            and Path(r["path"]).suffix.lower() in AV_FORMATS
        ]
        if not files or (selected and len(files) != len(selected)):
            raise ValueError(
                "Choose indexed audio or video file IDs on the named drive."
            )
        model = None
        for position, row in enumerate(files, 1):
            if progress:
                progress(position, len(files), row["path"])
            if (
                not force
                and row["version"] == models.WHISPER_REVISION
                and row["requested"] == language
            ):
                result["cached"] += 1
                continue
            if model is None:
                model = load_model()
                if language and language not in model.supported_languages:
                    raise ValueError(f"Unsupported speech language code: {language}")
            try:
                root = Path(row["root"])
                path = confined(root, root / row["path"])
                if not path.is_file():
                    raise OSError("Reconnect the drive and check the file")
                before = path.stat()
                expected = (row["size"], row["mtime"])
                if (before.st_size, before.st_mtime_ns) != expected or (
                    row["digest"] and sha256_file(path) != row["digest"]
                ):
                    raise OSError("File changed since indexing. Rescan the source")
                detected, segments = transcribe_file(path, model, language)
                after = path.stat()
                if (after.st_size, after.st_mtime_ns) != expected:
                    raise OSError("File changed during transcription")
                with db:
                    written = db.execute(
                        """
                        INSERT OR REPLACE INTO speech(asset,version,requested,language,body,segments)
                        SELECT id,?,?,?,?,? FROM assets WHERE id=? AND present=1 AND size=? AND mtime=?
                        """,
                        (
                            models.WHISPER_REVISION,
                            language,
                            detected,
                            " ".join(text for _, text in segments).casefold(),
                            json.dumps(segments, ensure_ascii=False),
                            row["id"],
                            *expected,
                        ),
                    )
                    if not written.rowcount:
                        raise OSError("Catalogue changed. Rescan before retrying")
                result["transcribed" if segments else "silent"] += 1
            except (ValueError, RuntimeError, OSError) as exc:
                result["errors"].append(
                    {"id": row["id"], "path": row["path"], "error": str(exc)}
                )
    return result


def read_transcript(db, asset):
    row = db.execute(
        """SELECT a.path, t.language, t.segments FROM speech t
                     JOIN assets a ON t.asset=a.id WHERE a.id=?""",
        (asset,),
    ).fetchone()
    if row is None:
        raise ValueError(
            "No transcript for this file. Run kehpt library transcribe first."
        )
    return row["path"], row["language"], json.loads(row["segments"])


def timestamp(seconds):
    minutes, seconds = divmod(int(seconds), 60)
    hours, minutes = divmod(minutes, 60)
    return f"{hours:02d}:{minutes:02d}:{seconds:02d}"
