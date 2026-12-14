"""Offline CLIP inference and incremental photo indexing from catalogue previews."""

import functools
import threading
from pathlib import Path

import numpy as np
from PIL import Image, ImageOps

from . import models
from .storage import confined

# Include preprocessing in the identity so changed encoders never share vectors.
INDEX_VERSION = f"clip-b32:{models.CLIP_REVISION}:crop224-v1"
DIM = 512
DTYPE = np.dtype("<f4")
MEAN = np.array([0.48145466, 0.4578275, 0.40821073], dtype=np.float32)
STD = np.array([0.26862954, 0.26130258, 0.27577711], dtype=np.float32)
MODEL_LOCK = threading.Lock()


class SearchError(ValueError):
    """Recoverable setup, input or index problem."""


def _verified(name):
    if not models.is_downloaded(name):
        raise SearchError("Search model missing or damaged. Run kehpt setup --search.")
    return str(models.model_path(name))


@functools.lru_cache(maxsize=2)
def _session(name):
    try:
        import onnxruntime as ort
    except ImportError as exc:
        raise SearchError(
            "Install Kehpt with the [search] extra to use photo search."
        ) from exc
    path = _verified(name)
    options = ort.SessionOptions()
    options.intra_op_num_threads = 2
    try:
        return ort.InferenceSession(path, options, providers=["CPUExecutionProvider"])
    except Exception as exc:
        raise SearchError(
            f"Could not load {name}. Check your ONNX Runtime installation."
        ) from exc


@functools.lru_cache(maxsize=1)
def _tokenizer():
    try:
        from tokenizers import Tokenizer
    except ImportError as exc:
        raise SearchError(
            "Install Kehpt with the [search] extra to search by description."
        ) from exc
    return Tokenizer.from_file(_verified("clip_tokenizer"))


def _encode(name, inputs):
    # First access can involve hashing and loading a large model. Serialise
    # the cache miss, then release the lock before inference.
    with MODEL_LOCK:
        session = _session(name)
    try:
        vector = np.asarray(session.run(None, inputs)[0], dtype=DTYPE).reshape(-1)
    except Exception as exc:
        raise SearchError("Local photo search inference failed.") from exc
    norm = np.linalg.norm(vector)
    if vector.size != DIM or not np.isfinite(norm) or norm <= 1e-8:
        raise SearchError(
            "Invalid encoder output. Check the photo search installation."
        )
    return (vector / norm).astype(DTYPE)


def text_vector(query):
    query = query.strip()
    if not query or len(query) > 500:
        raise SearchError("Describe the photo in 1 to 500 characters.")
    with MODEL_LOCK:
        tokens = _tokenizer().encode(query).ids
    if len(tokens) > 77:
        raise SearchError("The description is too long for CLIP. Try a shorter phrase.")
    return _encode("clip_text", {"input_ids": np.array([tokens], dtype=np.int64)})


def image_vector(path):
    with Image.open(path) as im:
        crop = ImageOps.fit(
            im.convert("RGB"), (224, 224), method=Image.Resampling.BICUBIC
        )
    pixels = (np.asarray(crop, dtype=np.float32) / 255 - MEAN) / STD
    tensor = np.ascontiguousarray(pixels.transpose(2, 0, 1)[None])
    return _encode("clip_vision", {"pixel_values": tensor})


def coverage(db, drive=None):
    row = db.execute(
        """
        SELECT count(*) AS photos, count(v.asset) AS indexed
        FROM assets a JOIN drives d ON d.id=a.drive
        LEFT JOIN photo_vectors v ON v.asset=a.id AND v.version=? AND v.preview=a.preview
        WHERE a.present=1 AND a.preview IS NOT NULL AND (? IS NULL OR d.name=?)
    """,
        (INDEX_VERSION, drive, drive),
    ).fetchone()
    return dict(row)


def index_photos(folder, drive=None, progress=None):
    """Encode cached previews in short transactions, including disconnected drives."""
    from .catalog import connect

    folder = Path(folder).expanduser().resolve()
    previews = confined(folder, folder / "previews")
    with connect(folder) as db:
        counts = coverage(db, drive)
        if not counts["photos"]:
            raise SearchError(
                "No photo previews found. Scan the drive with --depth light or deep."
            )
        pending = counts["photos"] - counts["indexed"]
        last = done = 0
        while True:
            rows = db.execute(
                """
                SELECT a.id,a.preview FROM assets a JOIN drives d ON d.id=a.drive
                WHERE a.id>? AND a.present=1 AND a.preview IS NOT NULL
                AND (? IS NULL OR d.name=?) AND NOT EXISTS(
                    SELECT 1 FROM photo_vectors v WHERE v.asset=a.id
                    AND v.preview=a.preview AND v.version=?)
                ORDER BY a.id LIMIT 32
            """,
                (last, drive, drive, INDEX_VERSION),
            ).fetchall()
            if not rows:
                break
            encoded = []
            for row in rows:
                path = confined(previews, previews / row["preview"])
                if path.suffix.lower() != ".jpg" or not path.is_file():
                    raise SearchError(
                        f"Missing preview for file {row['id']}. Rescan the drive."
                    )
                vector = image_vector(path)
                encoded.append(
                    (INDEX_VERSION, vector.tobytes(), row["id"], row["preview"])
                )
                last = row["id"]
            # Inference does not block tag edits or rescans. A concurrent
            # rescan may replace a preview, in which case discard its old vector.
            with db:
                cursor = db.executemany(
                    """
                    INSERT OR REPLACE INTO photo_vectors(asset,preview,version,vector)
                    SELECT id,preview,?,? FROM assets WHERE id=? AND preview=? AND present=1
                """,
                    encoded,
                )
                done += cursor.rowcount
            if progress:
                progress(done, pending)
        return {**coverage(db, drive), "added": done}


def prepare_ranking(db, query, similar):
    """Register a per-connection cosine ranker for a text or image query."""
    if similar is not None:
        if query.strip():
            raise SearchError(
                "Choose a reference photo or a description, one at a time."
            )
        row = db.execute(
            """
            SELECT v.vector FROM photo_vectors v JOIN assets a ON v.asset=a.id
            WHERE v.asset=? AND v.preview=a.preview AND v.version=? AND a.present=1
        """,
            (similar, INDEX_VERSION),
        ).fetchone()
        if not row:
            raise SearchError(
                "Run kehpt library index-photos to index that photo first."
            )
        reference = np.frombuffer(row[0], dtype=DTYPE)
        if reference.size != DIM:
            raise SearchError("Invalid reference photo vector.")
    else:
        if not coverage(db)["indexed"]:
            raise SearchError(
                "Run kehpt library index-photos before searching by description."
            )
        reference = text_vector(query)

    def cosine(blob):
        return float(np.dot(reference, np.frombuffer(blob, dtype=DTYPE)))

    db.create_function("photo_similarity", 1, cosine, deterministic=True)
