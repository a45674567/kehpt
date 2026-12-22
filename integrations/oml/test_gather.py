"""Linux smoke test with the real Kehpt CLI, temporary media and two OML readers."""
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

HERE = Path(__file__).resolve().parent
KIT = HERE.parents[1] / "standards/open-media-list"
ENGINE = Path(os.environ.get("KEHPT_BIN", HERE.parents[1] / "target/debug/kehpt")).resolve()
PYTHON = [sys.executable, "-B", "-S"]


def png(level):
    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data
                + struct.pack(">I", zlib.crc32(name + data)))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 32, 32, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + bytes([level, 80, 50]) * 32) * 32))
            + chunk(b"IEND", b""))


class Catalogue(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        albums = self.root / "private_source"
        albums.mkdir()
        for n in (1, 2):
            (albums / f"frame{n}.png").write_bytes(png(n * 70))
        self.media = self.root / "out"
        self.listing = self.root / "album.ml"
        self.library("scan", albums, "--name", "PrivateDrive", "--depth", "deep")
        self.library("label", "album", "PrivateAlbum", "1", "2")

    def command(self, *args, ok=True):
        result = subprocess.run(args, capture_output=True, text=True, cwd=self.root,
                                env=dict(os.environ, HOME=str(self.root),
                                         KEHPT_CATALOG=str(self.root / "catalog")))
        self.assertEqual(result.returncode == 0, ok, result.stderr + result.stdout)
        return result.stdout

    def library(self, *args):
        return self.command(ENGINE, "library", *args)


class Gather(Catalogue):
    def setUp(self):
        super().setUp()
        self.library("gather", "PrivateAlbum", self.media, "--dry-run")
        self.assertFalse(self.media.exists())
        self.library("gather", "PrivateAlbum", self.media)
        self.receipt, = self.media.glob("kehpt-gather-*.json")
        self.first = self.media / "drive-1/frame1.png"

    def export(self, ok=True):
        return self.command(*PYTHON, HERE / "gather.py", self.receipt, self.listing, ok=ok)

    def test_native_export_is_also_readable_without_kehpt(self):
        (self.root / "private_source").rename(self.root / "unplugged")
        (self.media / "drive-1/extra.png").write_bytes(png(180))
        package = self.root / "package"
        result = json.loads(self.command(ENGINE, "oml", "export", self.receipt, package))
        self.assertEqual(result["purpose"], "inventory")
        self.assertEqual(result["files"], 2)
        manifest = package / "Project.ml"
        self.command(*PYTHON, KIT / "tools/oml.py", "verify", manifest)
        self.assertNotIn("extra.png", manifest.read_text())
        self.assertNotIn(str(self.root), manifest.read_text())
        self.assertFalse((package / "data/drive-1/extra.png").exists())

    def test_offline_round_trip(self):
        (self.root / "private_source").rename(self.root / "unplugged")
        (self.media / "drive-1/extra.png").write_bytes(png(180))
        self.assertEqual(json.loads(self.export())["files_checked"], 2)
        data = self.listing.read_text()
        for private in (str(self.root), "private_source", "PrivateAlbum", "PrivateDrive",
                        "extra.png", self.receipt.name):
            self.assertNotIn(private, data)
        plan = json.loads(self.command("node", KIT / "node/read.mjs", self.listing))
        self.assertEqual(len(plan["selected"]), 2)
        self.media.rename(self.root / "moved")
        cmd = [*PYTHON, KIT / "tools/oml.py"]
        args = [self.listing, "--store", "gathered=moved"]
        self.command(*cmd, "verify", *args)
        self.command(*cmd, "recover", *args, "--out", "restored")
        for path in ("frame1.png", "frame2.png"):
            self.assertEqual((self.root / "restored/data/drive-1" / path).read_bytes(),
                             (self.root / "moved/drive-1" / path).read_bytes())
        photo = self.root / "moved/drive-1/frame2.png"
        photo.write_bytes(b"x" * photo.stat().st_size)
        self.command(*cmd, "verify", *args, ok=False)

    def test_reused_gather_and_no_overwrite(self):
        self.library("gather", "PrivateAlbum", self.media)
        self.receipt, = set(self.media.glob("kehpt-gather-*.json")) - {self.receipt}
        self.assertEqual(json.loads(self.receipt.read_text())["already_present"], 2)
        self.export()
        previous = self.listing.read_bytes()
        self.export(ok=False)
        self.assertEqual(previous, self.listing.read_bytes())

    def test_reject_changed_missing_and_linked(self):
        raw = self.first.read_bytes()
        self.first.write_bytes(b"x" * len(raw))
        self.export(ok=False)
        self.first.unlink()
        self.export(ok=False)
        self.first.symlink_to(self.root / "private_source/frame1.png")
        self.export(ok=False)
        self.assertFalse(self.listing.exists())

    def test_reject_bad_receipts(self):
        initial = json.loads(self.receipt.read_text())
        for change in ({"completed": False}, {"copied": 1}, {"manifest": "elsewhere"},
                       {"entries": initial["entries"][:1] * 2}):
            self.receipt.write_text(json.dumps({**initial, **change}))
            self.export(ok=False)
        for name in ("drive-1/../../private_source/frame1.png", "../private_source/frame1.png",
                     "/outside.png", "drive-1/../drive-1/frame1.png"):
            initial["entries"][0]["dest"] = str(self.media / name)
            self.receipt.write_text(json.dumps(initial))
            self.export(ok=False)
        self.assertFalse(self.listing.exists())


if __name__ == "__main__":
    unittest.main()
