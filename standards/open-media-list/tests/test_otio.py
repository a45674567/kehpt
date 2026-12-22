"""Regression cases for dependency discovery, independent of OTIO libraries."""
import json
from pathlib import Path
import unittest

from adapters.otio import scan


CUT = Path(__file__).resolve().parents[1] / "examples/complete/data/cut.otio"


def external(url):
    return {"OTIO_SCHEMA": "ExternalReference.1", "target_url": url}


def clip(url):
    return {"OTIO_SCHEMA": "Clip.1", "media_reference": external(url)}


def timeline(*items):
    track = {"OTIO_SCHEMA": "Track.1", "children": list(items)}
    return {"OTIO_SCHEMA": "Timeline.1",
            "tracks": {"OTIO_SCHEMA": "Stack.1", "children": [track]}}


def inspect(*items):
    return scan(json.dumps(timeline(*items)).encode())


class TestOTIO(unittest.TestCase):
    def test_fixture(self):
        self.assertEqual(scan(CUT.read_bytes()), {
            "refs": ["B/C0001.MP4", "sound/tone.wav"], "issues": []})

    def test_nested_stacks_gap_repeated_clips_and_raw_targets(self):
        raw = "file:///Some%20Folder/héllo.wav"
        nested = timeline(clip(raw), clip("A/C0001.MP4"))["tracks"]
        result = inspect(clip("B/C0001.MP4"), {"OTIO_SCHEMA": "Gap.1"},
                         nested, clip(raw), clip("B/C0001.MP4"))
        self.assertEqual(result, {"refs": ["B/C0001.MP4", raw, "A/C0001.MP4"],
                                  "issues": []})

    def test_change_of_key_changes_only_selected_media(self):
        item = {"OTIO_SCHEMA": "Clip.2", "active_media_reference_key": "main",
                "media_references": {"b": external("second"), "main": external("first")}}
        self.assertEqual(inspect(item), {"refs": ["first"], "alternatives": ["second"], "issues": []})
        item["active_media_reference_key"] = "b"
        self.assertEqual(inspect(item), {"refs": ["second"], "alternatives": ["first"], "issues": []})

    def test_unresolved_selection_does_not_promote_an_alternative(self):
        item = {"OTIO_SCHEMA": "Clip.2",
                "media_references": {"b": external("second"), "a": external("first")}}
        self.assertEqual(inspect(item)["refs"], [])
        for key in ("unknown", "", " ", None, [], {}, 0):
            item["active_media_reference_key"] = key
            result = inspect(item)
            self.assertEqual(result["refs"], [])
            self.assertEqual(result["alternatives"], ["first", "second"])
            self.assertTrue(any("active" in label for label in result["issues"]))
        result = inspect(item, clip("second"))
        self.assertEqual(result["refs"], ["second"])
        self.assertEqual(result["alternatives"], ["first"])
        self.assertTrue(result["issues"])

    def test_active_wins_globally_in_either_order(self):
        item = {"OTIO_SCHEMA": "Clip.2", "active_media_reference_key": "a",
                "media_references": {"a": external("first"), "b": external("second"),
                                     "c": external("first"), "d": external("unused.mov"),
                                     "e": external("unused.mov")}}
        for clips, expected in [([item, clip("second")], ["first", "second"]),
                                ([clip("second"), item], ["second", "first"])]:
            self.assertEqual(inspect(*clips), {"refs": expected,
                                              "alternatives": ["unused.mov"], "issues": []})
        self.assertEqual(inspect(item, clip("second"), clip("unused.mov")),
                         {"refs": ["first", "second", "unused.mov"], "issues": []})

    def test_broken_active_does_not_switch_to_backup(self):
        item = {"OTIO_SCHEMA": "Clip.2", "active_media_reference_key": "chosen",
                "media_references": {"chosen": {"OTIO_SCHEMA": "MissingReference.1"},
                                     "other": external("available.mp4")}}
        result = inspect(item)
        self.assertEqual(result["refs"], [])
        self.assertEqual(result["alternatives"], ["available.mp4"])
        self.assertTrue(result["issues"])

    def test_unsupported_items_do_not_hide_other_clips_or_leak_labels(self):
        secret = "sensitive-value"
        for item in (
            {"OTIO_SCHEMA": secret + ".2", "target_url": secret},
            {"OTIO_SCHEMA": []}, None, 4,
            {"OTIO_SCHEMA": "Track.1", "children": {}},
            {"OTIO_SCHEMA": "Clip.2", "media_references": []},
            {"OTIO_SCHEMA": "Clip.1", "media_reference": {"OTIO_SCHEMA": "MissingReference.1"}},
            {"OTIO_SCHEMA": "Clip.1", "media_reference": {"OTIO_SCHEMA": "ImageSequenceReference.1"}},
            clip(None), clip(" "), clip(5),
            {**clip("B"), "effects": [external(secret)]},
            {**clip("B"), "enabled": False},
            {**clip("B"), "metadata": {"comment": secret}},
            {**clip("B"), "source_range": {"OTIO_SCHEMA": "TimeRange.1"}},
            {**clip("B"), "extension": secret},
        ):
            with self.subTest(item=item):
                result = inspect(item, clip("B"))
                self.assertTrue(result["issues"])
                self.assertNotIn(secret, str(result))
                self.assertEqual(result["refs"], ["B"])

    def test_disabled_clip_still_discovered(self):
        result = inspect({**clip("optional.mov"), "enabled": False})
        self.assertEqual(result["refs"], ["optional.mov"])
        self.assertTrue(result["issues"])

    def test_empty_and_unsupported_documents(self):
        for data in (b'null', b'{}', b'[]', b'{"OTIO_SCHEMA":"Timeline.9"}',
                     json.dumps(timeline()).encode()):
            self.assertEqual(scan(data)["refs"], [])
            self.assertTrue(scan(data)["issues"])

    def test_inadmissible_inputs_raise(self):
        for data in (
            b'', b'{}{}', b'{"a":1,"a":2}', b'{"x":{"a":1,"\\u0061":2}}',
            b'{"x":"\xff"}', b'{"x":"\\ud800"}', b'{"\\udfff":0}',
            b'\xef\xbb\xbf{}', b'Infinity', b'NaN', b'1e500', b'9' * 129,
            b'[' * 70 + b'0' + b']' * 70, b'[' * 2000 + b']' * 2000,
            b'[0' + b',0' * 250000 + b']', b' ' * (8 * 1024 * 1024) + b'{}',
            json.dumps(timeline(clip("invalid\x00path"))).encode(),
        ):
            with self.subTest(length=len(data)), self.assertRaises(ValueError):
                scan(data)


if __name__ == "__main__":
    unittest.main()
