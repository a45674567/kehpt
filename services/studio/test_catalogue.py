"""Regression checks for operator metadata, review and privacy across process boundaries."""

import csv
import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import catalogue
import media
from store import HERE, Vault
from test_studio import BIN


class Catalogue(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.v = Vault(self.root / "vault")
        self.rev = self.v.publish(HERE.parents[1] / "examples/oml-review/Project.ml")[
            "revision"
        ]
        self.fid = media.search(self.v, self.rev, "Sequence.mp4")[0]["fid"]
        self.other = media.search(self.v, self.rev, "Captions.srt")[0]["fid"]

    def cli(self, *args):
        return json.loads(
            subprocess.check_output(
                [sys.executable, HERE / "studio.py", "--vault", self.v.root, *args],
                text=True,
            )
        )

    def annotate(self, title, amount=4, secret="staffOnly"):
        file = self.root / "notes.json"
        file.write_text(
            json.dumps(
                {
                    "metadata": {"title": title, "creator": "privateAuthor"},
                    "custom": {"amount": amount, "secret": secret, "ready": False},
                    "segments": [{"start": 0.1, "end": 1.2, "text": "hiddenWords"}],
                }
            )
        )
        media.annotate(self.v, self.rev, self.fid, file)

    def approve(self, *keys):
        fields = list(keys)
        token = catalogue.share(self.v, self.rev, self.fid, fields)["planToken"]
        catalogue.share(self.v, self.rev, self.fid, fields, token)
        return token

    def test_save_reopen_and_revoke_in_separate_processes(self):
        self.annotate("  =1+1")
        review = [
            "share-fields",
            self.rev,
            self.fid,
            "--fields",
            "meta.title",
            "custom.amount",
            "custom.ready",
        ]
        token = self.cli(*review)["planToken"]
        self.assertEqual(media.search(self.v, self.rev, shared=True), [])
        self.cli(*review, "--expect", token)
        expected = [
            {
                "fid": self.fid,
                "meta.title": "  =1+1",
                "custom.amount": 4,
                "custom.ready": False,
            }
        ]
        self.assertEqual(
            self.cli("search", self.rev, "--shared", "--save", "Customer"), expected
        )
        path = self.root / "release.csv"
        self.assertEqual(
            self.cli("search", self.rev, "--view", "Customer", "--csv", path), expected
        )
        with path.open() as f:
            rows = list(csv.DictReader(f))
        self.assertEqual(rows[0]["meta.title"], "'  =1+1")
        self.assertEqual(set(rows[0]), set(expected[0]))
        for blocked in (
            "staffOnly",
            "hiddenWords",
            "privateAuthor",
            "Sequence.mp4",
            self.other,
        ):
            self.assertNotIn(blocked, path.read_text())
            self.assertEqual(media.search(self.v, self.rev, blocked, shared=True), [])
        with self.assertRaises(FileExistsError):
            media.search(self.v, self.rev, view="Customer", output=path)
        with self.assertRaises(ValueError):
            media.search(self.v, self.rev, fields=["path"], save="Customer")
        self.cli("share-fields", self.rev, self.fid, "--clear")
        self.assertEqual(self.cli("search", self.rev, "--view", "Customer"), [])

    def test_restricted_names_and_saved_local_view(self):
        self.annotate("Shared")
        for key in [
            "path",
            "digest",
            "info",
            "embedded",
            "name",
            "meta.creator",
            "body",
            "source.title",
            "custom.secret\n",
        ]:
            with self.assertRaises(ValueError):
                catalogue.share(self.v, self.rev, self.fid, [key])
            with self.assertRaises(ValueError):
                media.search(self.v, self.rev, fields=[key], shared=True)
        media.search(
            self.v, self.rev, save="Internal", fields=["path", "custom.secret"]
        )
        with self.assertRaises(ValueError):
            media.search(self.v, self.rev, shared=True, view="Internal")
        self.approve("meta.title")
        self.assertEqual(
            media.search(
                self.v, self.rev, shared=True, fields=["fid", "custom.secret"]
            ),
            [],
        )
        self.assertEqual(
            media.search(
                self.v,
                self.rev,
                shared=True,
                fields=["fid", "meta.title", "custom.secret"],
            ),
            [{"fid": self.fid, "meta.title": "Shared"}],
        )

    def test_value_type_source_and_file_binding(self):
        self.annotate("Shared")
        token = self.approve("custom.amount")
        self.annotate("New", secret="edited")
        self.assertEqual(len(media.search(self.v, self.rev, shared=True)), 1)
        self.annotate("New", amount="4")
        self.assertFalse(media.search(self.v, self.rev, shared=True))
        with self.assertRaises(ValueError):
            catalogue.share(self.v, self.rev, self.fid, ["custom.amount"], token)
        self.annotate("Shared")
        self.assertFalse(media.search(self.v, self.rev, shared=True))
        with self.v.connect() as db:
            info = json.loads(
                db.execute(
                    "SELECT info FROM assets WHERE rev=? AND fid=?",
                    (self.rev, self.fid),
                ).fetchone()[0]
            )
            db.execute(
                "UPDATE assets SET info=? WHERE rev=? AND fid=?",
                (json.dumps(info), self.rev, self.other),
            )
        with self.assertRaises(ValueError):
            catalogue.share(self.v, self.rev, self.other, ["custom.amount"], token)
        self.approve("meta.title")
        with self.v.connect() as db:
            info = json.loads(
                db.execute(
                    "SELECT info FROM assets WHERE rev=? AND fid=?",
                    (self.rev, self.fid),
                ).fetchone()[0]
            )
            del info["overrides"]
            info["embedded"] = {"XMP-dc:Title": "Shared"}
            db.execute(
                "UPDATE assets SET info=? WHERE rev=? AND fid=?",
                (json.dumps(info), self.rev, self.fid),
            )
        self.assertFalse(media.search(self.v, self.rev, shared=True))

    def test_precedence_and_typed_inputs(self):
        data = {
            "stream_timecode": "01:00:00:00",
            "format_timecode": "02:00:00:00",
            "embedded": {
                "IPTC:By-line": "wire",
                "IFD0:Artist": "camera",
                "XMP-dc:Creator": ["A", "B"],
                "ExifIFD:DateTimeOriginal": "2025:01:01",
                "XMP-exif:DateTimeOriginal": "2022:01:01",
            },
        }
        meta = catalogue.resolve(data)
        self.assertEqual(meta["timecode"]["value"], "01:00:00:00")
        self.assertTrue(meta["timecode"]["conflict"])
        self.assertEqual(meta["creator"]["value"], "A / B")
        self.assertEqual(meta["captured"]["source"], "ExifIFD:DateTimeOriginal")
        self.assertEqual(
            catalogue.resolve(
                {"embedded": {"IPTC:By-line": "wire", "IFD0:Artist": "camera"}}
            )["creator"]["value"],
            "wire",
        )
        with self.assertRaises(ValueError):
            self.annotate("Bad", float("nan"))
        for values in (
            {"rating": True},
            {"rating": 9},
            {"title": ""},
            {"path": "file"},
        ):
            with self.assertRaises(ValueError):
                catalogue.overrides(values)

    @unittest.skipUnless(
        shutil.which("exiftool"), "Install ExifTool for the real embedded-tag fixture"
    )
    def test_embedded_conflicts_reindex_and_image_privacy(self):
        photo = self.root / "sensitive.jpg"
        subprocess.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=blue:size=192x128",
                "-frames:v",
                "1",
                photo,
            ],
            check=True,
        )
        subprocess.run(
            [
                "exiftool",
                "-overwrite_original",
                "-IFD0:Artist=CameraName",
                "-IPTC:By-line=WireName",
                "-XMP-dc:Creator=XmpName",
                "-XMP-dc:Title=OurTitle",
                "-EXIF:GPSLatitude=12",
                "-EXIF:GPSLatitudeRef=N",
                photo,
            ],
            check=True,
            capture_output=True,
        )
        (self.root / "photo.json").write_text(
            json.dumps(
                {
                    "purpose": "inventory",
                    "files": [{"path": photo.name, "role": "original"}],
                }
            )
        )
        subprocess.run(
            [BIN, "oml", "export", "photo.json", "Album"],
            cwd=self.root,
            capture_output=True,
            check=True,
        )
        self.rev = self.v.publish(self.root / "Album/Project.ml")["revision"]
        self.fid = media.search(self.v, self.rev)[0]["fid"]
        media.index(self.v, self.rev)
        details = catalogue.metadata(self.v, self.rev, self.fid)["resolved"]["creator"]
        render = media.search(self.v, self.rev, "sensitive.jpg", fields=["render"])[0][
            "render"
        ]
        poster = self.v.root / "renders" / render / "poster.jpg"
        tags = json.loads(
            subprocess.check_output(
                [
                    "exiftool",
                    "-json",
                    "-G1",
                    "-EXIF:All",
                    "-IPTC:All",
                    "-XMP:All",
                    poster,
                ]
            )
        )[0]
        self.assertEqual(set(tags), {"SourceFile"})
        self.assertEqual(details["value"], "XmpName")
        self.assertEqual(
            set(details["candidates"].values()), {"CameraName", "WireName", "XmpName"}
        )
        self.assertTrue(details["conflict"])
        self.approve("meta.title")
        with patch("media.shutil.which", return_value=None):
            media.index(self.v, self.rev)
        self.assertFalse(media.search(self.v, self.rev, shared=True))
        self.annotate("Reviewed")
        media.index(self.v, self.rev)
        self.assertEqual(
            media.search(
                self.v,
                self.rev,
                "sensitive.jpg",
                fields=["source.title", "meta.title", "conflict.title"],
            ),
            [
                {
                    "source.title": "operator",
                    "meta.title": "Reviewed",
                    "conflict.title": True,
                }
            ],
        )
        self.approve("meta.title")
        result = self.root / "safe.csv"
        media.search(self.v, self.rev, save="Safe", shared=True)
        self.assertEqual(
            media.search(Vault(self.v.root), self.rev, view="Safe", output=result),
            [{"fid": self.fid, "meta.title": "Reviewed"}],
        )
        self.assertNotIn("GPS", result.read_text())
        self.assertEqual(self.v.check(self.rev)["verified"], 1)


if __name__ == "__main__":
    unittest.main()
