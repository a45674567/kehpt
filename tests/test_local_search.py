"""No network or model downloads. Exercise indexing, inference boundaries and replay."""

from types import SimpleNamespace
import wave

import numpy as np
import pytest
from click.testing import CliRunner
from PIL import Image

from kehpt import catalog, models, semantic, speech
from kehpt.cli import cli
from kehpt.ui.library import create_library


def run(store, *args):
    return CliRunner().invoke(cli, ["library", "--store", str(store), *args])


@pytest.fixture
def library(tmp_path):
    root, store = tmp_path / "drive", tmp_path / "store"
    root.mkdir()
    for name, color in (("a", "blue"), ("b", "red"), ("c", "red")):
        Image.new("RGB", (20, 40), color).save(root / f"{name}.jpg")
    (root / "d.wav").write_bytes(b"test sound")
    catalog.scan(store, root, "Archive", "light")
    return store, root


@pytest.fixture
def encoder(monkeypatch):
    axes = np.eye(2, semantic.DIM, dtype=semantic.DTYPE)

    class Encoder:
        def run(self, outputs, inputs):
            if "input_ids" in inputs:
                assert inputs["input_ids"].tolist() == [[7, 9]]
                return [axes[0] * 2]
            pixels = inputs["pixel_values"]
            assert pixels.shape == (1, 3, 224, 224)
            return [axes[int(pixels[0, 2, 0, 0] > 0)]]

    monkeypatch.setattr(semantic, "_session", lambda name: Encoder())
    monkeypatch.setattr(
        semantic,
        "_tokenizer",
        lambda: SimpleNamespace(encode=lambda text: SimpleNamespace(ids=[7, 9])),
    )


def test_semantic_offline_and_saved_mode(library, encoder):
    store, root = library
    root.rename(root.with_name("disconnected"))
    assert semantic.index_photos(store) == {"added": 3, "photos": 3, "indexed": 3}
    assert semantic.index_photos(store)["added"] == 0
    result = run(store, "find", "sunset", "--semantic", "--save", "Trip")
    assert result.exit_code == 0, result.output
    assert "b.jpg" in result.output.splitlines()[0]
    assert run(store, "find", "--bin", "trip").output == result.output
    with catalog.connect(store) as db:
        ranked = catalog.search(db, similar=2, semantic=True)
        assert [(r["id"], r["relevance"]) for r in ranked] == [(3, 1), (1, 0)]
        catalog.label(db, [1], "album", "Blue")
        assert [
            r["id"] for r in catalog.search(db, "sky", album="Blue", semantic=True)
        ] == [1]
        assert not catalog.search(db, "sunset", drive="Other", semantic=True)
        with pytest.raises(semantic.SearchError):
            catalog.search(db, "sky", similar=1, semantic=True)
        catalog.save_search(db, "trip", "a.jpg")
        assert catalog.saved_searches(db, "TRIP")[0]["mode"] is None
    assert "b.jpg" not in run(store, "find", "--bin", "Trip").output


def test_browser_saves_search_mode(library, encoder):
    store, _ = library
    client = create_library(store).test_client()
    assert "index-photos" in client.get("/?mode=semantic&q=sunset").text
    assert run(store, "index-photos", "--drive", "Archive").exit_code == 0
    response = client.post(
        "/organize",
        data=dict(kind="search", name="Trip", q="sunset", mode="semantic"),
        follow_redirects=True,
    )
    assert "q=sunset&amp;mode=semantic" in response.text
    assert "Similar subjects" in response.text
    assert response.text.index("b.jpg") < response.text.index("a.jpg")
    assert "1 to 500" in client.get("/?mode=semantic").text


def test_rescan_only_rebuilds_changed_photos(library, encoder):
    store, root = library
    semantic.index_photos(store)
    Image.new("RGB", (61, 20), "red").save(root / "a.jpg")
    catalog.scan(store, root, "Archive", "light")
    with catalog.connect(store) as db:
        assert semantic.coverage(db)["indexed"] == 2
        with pytest.raises(semantic.SearchError):
            catalog.search(db, similar=1, semantic=True)
    assert semantic.index_photos(store)["added"] == 1
    with catalog.connect(store) as db:
        db.execute("UPDATE photo_vectors SET version='old'")
    assert semantic.index_photos(store)["added"] == 3
    catalog.scan(store, root, "Archive", "metadata")
    with pytest.raises(semantic.SearchError, match="light or deep"):
        semantic.index_photos(store)


def test_interrupted_index_resumes_at_last_commit(library, encoder):
    store, root = library
    for i in range(30):
        (root / f"z{i}.jpg").write_bytes((root / "a.jpg").read_bytes())
    catalog.scan(store, root, "Archive", "light")

    def stop(done, total):
        assert (done, total) == (32, 33)
        raise KeyboardInterrupt

    with pytest.raises(KeyboardInterrupt):
        semantic.index_photos(store, progress=stop)
    assert semantic.index_photos(store)["added"] == 1


def test_rescan_during_inference(library, encoder, monkeypatch):
    store, root = library
    original = semantic.image_vector

    def replace(path):
        monkeypatch.setattr(semantic, "image_vector", original)
        (root / "a.jpg").write_bytes(b"broken")
        catalog.scan(store, root, "Archive", "light")
        return original(path)

    monkeypatch.setattr(semantic, "image_vector", replace)
    assert semantic.index_photos(store)["added"] == 2


def test_missing_models_and_bad_encoders(library, monkeypatch):
    store, root = library
    monkeypatch.setattr(models, "MODEL_DIR", root / "models")
    with pytest.raises(semantic.SearchError, match="setup --search"):
        semantic._verified("clip_tokenizer")
    assert (
        run(store, "scan", str(root), "--name", "Archive", "--semantic").exit_code != 0
    )
    monkeypatch.setattr(
        semantic, "_session", lambda _: SimpleNamespace(run=lambda *_: [np.zeros(512)])
    )
    with pytest.raises(semantic.SearchError, match="Invalid encoder"):
        semantic.image_vector(root / "a.jpg")
    monkeypatch.setattr(
        semantic,
        "_tokenizer",
        lambda: SimpleNamespace(encode=lambda text: SimpleNamespace(ids=[1] * 78)),
    )
    with pytest.raises(semantic.SearchError, match="too long"):
        semantic.text_vector("sunsets")


@pytest.mark.parametrize(
    "args,expected",
    [
        ([], ("face_landmarker",)),
        (["--search"], models.SEARCH_MODELS),
        (["--speech"], models.SPEECH_MODELS),
        (["--speech", "--search"], models.SEARCH_MODELS + models.SPEECH_MODELS),
    ],
)
def test_explicit_setup(monkeypatch, args, expected):
    seen = []
    monkeypatch.setattr(models, "is_downloaded", lambda name: seen.append(name) or True)
    assert CliRunner().invoke(cli, ["setup", *args]).exit_code == 0
    assert tuple(seen) == expected


@pytest.fixture
def voice(monkeypatch):
    monkeypatch.setattr(
        speech, "load_model", lambda: SimpleNamespace(supported_languages=["fr", "en"])
    )
    monkeypatch.setattr(
        speech,
        "transcribe_file",
        lambda *_: ("fr", [[4.25, "Été <script>test</script>"]]),
    )


def test_transcript_offline_playback_and_html(library, voice):
    store, root = library
    result = run(store, "transcribe", "Archive", "4", "--language", "fr")
    assert result.exit_code == 0, result.output
    assert "00:00:04" in run(store, "transcript", "4").output
    assert speech.timestamp(3702.6) == "01:01:42"
    client = create_library(store).test_client()
    assert client.get("/transcript/1").status_code == 404
    assert 'data-seconds="4.25"' in client.get("/transcript/4").text
    root.rename(root.with_name("offline"))
    assert "d.wav" in run(store, "find", "ÉTÉ").output
    assert "View transcript" in client.get("/?q=test").text
    response = client.get("/transcript/4?q=test")
    assert 'id="player"' not in response.text
    assert "&lt;script&gt;test" in response.text
    assert response.headers["Cache-Control"] == "no-store"


def test_cached_changed_and_failed_transcript(library, voice, monkeypatch):
    store, root = library
    assert speech.transcribe(store, "Archive")["transcribed"] == 1
    assert speech.transcribe(store, "Archive")["cached"] == 1
    with pytest.raises(ValueError, match="language"):
        speech.transcribe(store, "Archive", language="xx")
    with pytest.raises(ValueError, match="file IDs"):
        speech.transcribe(store, "Archive", [1, 4])

    def fail(*args):
        raise OSError("decoder error")

    monkeypatch.setattr(speech, "transcribe_file", fail)
    assert speech.transcribe(store, "Archive", force=True)["errors"]
    assert "d.wav" in run(store, "find", "été").output
    (root / "d.wav").write_bytes(b"changed")
    assert (
        "changed"
        in speech.transcribe(store, "Archive", force=True)["errors"][0]["error"]
    )
    assert (
        "original changed"
        in create_library(store).test_client().get("/transcript/4").text
    )
    catalog.scan(store, root, "Archive", "light")
    assert "d.wav" not in run(store, "find", "été").output
    assert run(store, "transcript", "4").exit_code != 0


def test_time_offsets_across_silence(monkeypatch):
    monkeypatch.setattr(
        speech,
        "audio_windows",
        lambda path: [np.zeros(32000), np.ones(16000), np.ones(16000)],
    )

    def decode(samples, **settings):
        return [SimpleNamespace(start=0.5, text=" Words ")], SimpleNamespace(
            language="en"
        )

    assert speech.transcribe_file(None, SimpleNamespace(transcribe=decode), None) == (
        "en",
        [[2.5, "Words"], [3.5, "Words"]],
    )


def test_optional_real_audio_decoder(tmp_path, monkeypatch):
    pytest.importorskip("av")
    monkeypatch.setattr(speech, "WINDOW_SECONDS", 1)
    path = tmp_path / "test.wav"
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, 8000, 0, "NONE", "uncompressed"))
        out.writeframes(bytes(8000 * 4 * 3))
    assert [len(x) for x in speech.audio_windows(path)] == [16000] * 3
    assert speech.transcribe_file(path, None, None) == (None, [])
