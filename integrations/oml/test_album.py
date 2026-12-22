"""Exercise direct exports against real catalogues and the standalone reader."""

import hashlib
import json
import os
import sqlite3
import subprocess
import sys
import unittest
from unittest.mock import patch

import test_gather as fixture

sys.path.insert(0, str(fixture.KIT / "tools"))
import oml


class Album(fixture.Catalogue):
    def export(self, folder, *flags, album="PrivateAlbum", ok=True):
        out = self.command(
            fixture.ENGINE, "library", "export-oml", album, folder, *flags, ok=ok
        )
        return json.loads(out) if ok else None

    def scan(self):
        self.library(
            "scan", "private_source", "--name", "PrivateDrive", "--depth", "deep"
        )

    def graph(self, folder):
        path = self.root / folder / "Project.ml"
        self.command(*fixture.PYTHON, fixture.KIT / "tools/oml.py", "verify", path)
        for private in (
            str(self.root),
            "private_source",
            "PrivateDrive",
            "PrivateAlbum",
            "catalog.sqlite3",
        ):
            self.assertNotIn(private, path.read_text())
        return oml.load(path)

    def test_upgrade_preview_rescan_and_replacement(self):
        db = sqlite3.connect(self.root / "catalog/catalog.sqlite3")
        self.addCleanup(db.close)
        db.executescript("DROP TABLE oml_members; DROP TABLE oml_albums;")
        first = self.export("a", "--dry-run")
        self.assertFalse((self.root / "a").exists())
        self.assertEqual(first, self.export("a", "--dry-run"))
        self.assertFalse(
            db.execute(
                "SELECT name FROM sqlite_schema WHERE name LIKE 'oml_%'"
            ).fetchall()
        )
        self.assertEqual(first["changes"]["firstExport"], 2)
        a = self.export("a", "--expect", first["planToken"])
        self.assertEqual(a["paths"], first["paths"])
        old = self.graph("a")
        (self.root / "a").rename(self.root / "unplugged")
        self.scan()
        b = self.export("b", album="privatealbum")
        new = self.graph("b")
        self.assertEqual(a["projectId"], b["projectId"])
        self.assertEqual(b["parent"], a["revision"])
        self.assertNotEqual(a["revision"], b["revision"])
        self.assertEqual(b["changes"]["sameFile"], 2)
        self.assertEqual(new[a["projectId"]]["parent"], [a["revision"]])
        for key, row in old.items():
            if row["kind"] in ("asset", "file"):
                self.assertEqual(new[key], row)
            elif row["kind"] == "copy":
                self.assertNotIn(key, new)
        f = next(r for r in old.values() if r.get("path") == "data/drive-1/frame1.png")
        src = self.root / "private_source/frame1.png"
        stamp = src.stat()
        payload = src.read_bytes()
        src.write_bytes(payload[:-1] + bytes([payload[-1] ^ 1]))
        os.utime(src, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
        self.export("c", ok=False)
        self.scan()
        self.export("c", ok=False)
        self.assertFalse((self.root / "c").exists())
        self.library(
            "pin",
            "PrivateAlbum",
            "1",
            "--digest",
            hashlib.sha256(src.read_bytes()).hexdigest(),
        )
        c = self.export("c")
        current = self.graph("c")
        self.assertEqual(c["parent"], b["revision"])
        self.assertEqual(c["changes"]["replacement"], 1)
        self.assertNotIn(f["id"], current)
        self.assertEqual(sum(r.get("asset") == f["asset"] for r in current.values()), 1)
        self.assertEqual(old, self.graph("unplugged"))

    def test_stale_selection_head_and_output(self):
        albums = json.loads(self.library("overview"))["albums"]
        self.assertEqual(albums, [{"name": "PrivateAlbum", "files": 2}])
        token = self.export("a", "--dry-run")["planToken"]
        self.export("b", "--expect", token, ok=False)
        self.library("label", "album", "PrivateAlbum", "2", "--remove")
        self.export("a", "--expect", token, ok=False)
        plan = self.export("a", "--dry-run")
        self.assertEqual(plan["files"], 1)
        b = self.export("b")
        self.export("a", "--expect", plan["planToken"], ok=False)
        self.assertFalse((self.root / "a").exists())
        self.assertEqual(self.export("a")["parent"], b["revision"])

    def test_duplicate_bytes_and_album_isolation(self):
        src = self.root / "private_source"
        (src / "frame3.png").write_bytes((src / "frame1.png").read_bytes())
        self.scan()
        self.library("label", "album", "PrivateAlbum", "3")
        self.library("label", "album", "Other", "1", "3")
        self.export("one")
        self.export("two", album="Other")
        a, b = self.graph("one"), self.graph("two")
        self.assertTrue(set(a).isdisjoint(b))
        self.assertEqual(sum(r["kind"] == "asset" for r in b.values()), 2)
        self.assertEqual(
            len({r["sha256"] for r in b.values() if r["kind"] == "file"}), 1
        )

    def test_competing_exports_do_not_fork_the_same_head(self):
        self.export("base")
        jobs = {}
        env = dict(
            os.environ, HOME=str(self.root), KEHPT_CATALOG=str(self.root / "catalog")
        )
        for name in ("first", "second"):
            token = self.export(name, "--dry-run")["planToken"]
            jobs[name] = [
                fixture.ENGINE,
                "library",
                "export-oml",
                "PrivateAlbum",
                name,
                "--expect",
                token,
            ]
        children = {
            name: subprocess.Popen(
                args,
                cwd=self.root,
                env=env,
                text=True,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            for name, args in jobs.items()
        }
        winners = []
        for name, child in children.items():
            out, err = child.communicate(timeout=30)
            if child.returncode == 0:
                self.graph(name)
                winners.append(json.loads(out)["revision"])
            else:
                self.assertIn("changed", err.lower())
                self.assertFalse((self.root / name).exists())
        self.assertEqual(len(winners), 1)
        self.assertEqual(self.export("last")["parent"], winners[0])

    def test_cancel_unplug_and_no_clobber(self):
        stop = self.root / "stop"
        stop.touch()
        with patch.dict(
            os.environ, KEHPT_IMPORT_CANCEL=str(stop), KEHPT_IMPORT_PROGRESS="1"
        ):
            self.export("out", ok=False)
        self.export("private_source/unsafe", ok=False)
        self.export("catalog/unsafe", ok=False)
        self.export("private_source", ok=False)
        (self.root / "private_source").rename(self.root / "offline")
        self.export("out", ok=False)
        self.assertFalse(self.media.exists())
        (self.root / "offline").rename(self.root / "private_source")
        self.assertIsNone(self.export("out")["parent"])
        self.export("out", ok=False)
        self.graph("out")


if __name__ == "__main__":
    unittest.main()
