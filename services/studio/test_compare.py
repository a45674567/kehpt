"""Local comparison grants, decision scope and review history on real packages."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from uuid import uuid4

import demo
import media
import policy
import review
import review_fixture
from store import HERE, Vault, sha
from test_studio import BIN


def event(kind, **kw):
    return dict(id=uuid4().hex, kind=kind, body=kind, start_ms=0, end_ms=0, **kw)


class Comparison(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.v = Vault(self.root / "vault")
        self.api = review_fixture.application(self, self.v)

    def login(self, grant):
        client = review_fixture.client(self.api, headers={"x-kehpt": "1"})
        self.addCleanup(client.close)
        res = client.post("/session", json={"token": grant["fragment"][1:]})
        self.assertEqual(res.json()["review"], grant["id"])
        return client

    def test_preview_only_and_revocation(self):
        rev, fid, old, ref = demo.comparison(self.v, self.root)
        grant = json.loads(
            subprocess.check_output(
                [
                    sys.executable,
                    HERE / "studio.py",
                    "--vault",
                    self.v.root,
                    "invite",
                    rev,
                    "--files",
                    fid,
                    "--compare",
                    fid,
                    old,
                    ref,
                    "--original",
                    "--proxy",
                ]
            )
        )
        viewer = self.login(grant)
        body = viewer.get("/collection")
        self.assertEqual(body.json()["items"][0]["references"], [old])
        for secret in (ref, "Sequence.mp4", "timing"):
            self.assertNotIn(secret, body.text)
        url = f"/reference/{fid}/0"
        response = viewer.get(url, headers={"Range": "bytes=3-22"})
        self.assertEqual((response.status_code, len(response.content)), (206, 20))
        self.assertNotEqual(
            viewer.get(url).content, viewer.get(f"/media/{fid}/video").content
        )
        for path in [
            f"/reference/{fid}/-1",
            f"/reference/{fid}/1",
            f"/reference/{ref}/0",
            f"/media/{ref}/original",
            f"/media/{ref}/download",
            f"/notes/{ref}",
        ]:
            self.assertEqual(viewer.get(path).status_code, 403, path)
        plain = self.login(review.invite(self.v, rev, [fid]))
        self.assertEqual(plain.get(url).status_code, 403)
        self.assertNotIn(old, plain.get("/collection").text)
        review.change(self.v, "grant", grant["id"], False)
        self.assertEqual(viewer.get(url).status_code, 403)
        review.change(self.v, "grant", grant["id"], True)
        self.assertEqual(viewer.get(url).status_code, 403)
        fresh = self.login(grant)
        with self.v.connect() as db:
            info = json.loads(
                db.execute(
                    "SELECT info FROM assets WHERE rev=? AND fid=?", (old, ref)
                ).fetchone()[0]
            )
        (self.v.root / "renders" / info["render"] / "proxy.mp4").write_bytes(b"changed")
        self.assertEqual(fresh.get(url).status_code, 403)

    def test_decision_survives_only_on_its_revision(self):
        rev, fid, old, ref = demo.comparison(self.v, self.root)
        before = self.login(review.invite(self.v, old, [ref], "approver"))
        for kind in ("comment", "approve"):
            self.assertEqual(
                before.post(f"/notes/{ref}", json=event(kind)).status_code, 200
            )
        after = self.login(
            review.invite(self.v, rev, [fid], "approver", comparisons=[(fid, old, ref)])
        )
        path = f"/notes/{fid}"
        self.assertEqual(after.get(path).json(), [])
        self.assertEqual(
            after.post(f"/notes/{ref}", json=event("approve")).status_code, 403
        )
        self.assertEqual(after.post(path, json=event("approve")).status_code, 200)
        master = self.v.folder(rev) / "data/Sequence.mp4"
        with self.v.connect() as db:
            row = db.execute(
                "SELECT rev,fid,digest FROM notes WHERE rev=?", (rev,)
            ).fetchone()
            self.assertEqual(tuple(row), (rev, fid, sha(master.read_bytes())))
        with self.v.connect() as db:
            info = json.loads(
                db.execute(
                    "SELECT info FROM assets WHERE rev=? AND fid=?", (rev, fid)
                ).fetchone()[0]
            )
        proxy = self.v.root / "renders" / info["render"] / "proxy.mp4"
        saved = proxy.read_bytes()
        proxy.write_bytes(b"bad preview")
        self.assertEqual(after.post(path, json=event("approve")).status_code, 412)
        proxy.write_bytes(saved)
        master.write_bytes(b"changed master")
        self.assertEqual(after.post(path, json=event("approve")).status_code, 412)
        self.assertEqual(len(after.get(path).json()), 1)
        self.assertEqual(
            [r["kind"] for r in before.get(f"/notes/{ref}").json()],
            ["comment", "approve"],
        )

    def test_photos_and_wrong_pairs(self):
        def publish(title, colour, parent=None):
            subprocess.run(
                [
                    "ffmpeg",
                    "-nostdin",
                    "-loglevel",
                    "error",
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    f"color={colour}:size=128x128",
                    "-frames:v",
                    "1",
                    "still.png",
                ],
                cwd=self.root,
                check=True,
            )
            (self.root / "job.json").write_text(
                json.dumps(
                    {
                        "purpose": "archive",
                        "files": [{"path": "still.png", "role": "original"}],
                    }
                )
            )
            args = [BIN, "oml", "export", "job.json", title]
            if parent:
                args.extend(["--parent", parent + "/Project.ml"])
            subprocess.run(args, cwd=self.root, check=True, capture_output=True)
            rev = self.v.publish(self.root / title / "Project.ml")["revision"]
            media.index(self.v, rev)
            return rev, media.search(self.v, rev, "still.png")[0]["fid"]

        a = publish("a", "blue")
        b = publish("b", "green", "a")
        rev, fid = publish("c", "red", "b")
        other = publish("separate", "yellow")
        for pairs in [
            [(fid, *other)],
            [(fid, rev, fid)],
            [(fid, *a)] * 2,
            [(a[1], *b)],
            [(fid, b[0], a[1])],
        ]:
            with self.assertRaises(ValueError):
                review.invite(self.v, rev, [fid], comparisons=pairs)
        grant = review.invite(self.v, rev, [fid], comparisons=[(fid, *b), (fid, *a)])
        client = self.login(grant)
        self.assertEqual(
            client.get("/collection").json()["items"][0]["references"], [b[0], a[0]]
        )
        for i, (prior, photo) in enumerate([b, a]):
            authorized = self.login(review.invite(self.v, prior, [photo]))
            response = client.get(f"/reference/{fid}/{i}")
            self.assertEqual(response.headers["content-type"], "image/jpeg")
            self.assertEqual(
                response.content, authorized.get(f"/media/{photo}/poster").content
            )

        project = next(
            row["project"] for row in self.v.revisions() if row["rev"] == rev
        )
        policy.add(self.v, "view", project=project, fid=b[1])
        visible = client.get("/collection").json()["items"][0]
        self.assertEqual(visible["references"], [a[0]])
        self.assertEqual(visible["referenceSlots"], [1])
        self.assertEqual(client.get(f"/reference/{fid}/0").status_code, 403)
        self.assertEqual(client.get(f"/reference/{fid}/1").content, response.content)

    def test_thread_visibility_and_session_switch(self):
        rev = self.v.publish(HERE.parents[1] / "examples/oml-review/Project.ml")[
            "revision"
        ]
        media.index(self.v, rev)
        fid = media.search(self.v, rev, "Sequence.mp4")[0]["fid"]
        staff_grant = review.invite(self.v, rev, [fid], "staff")
        staff = self.login(staff_grant)
        guest = self.login(review.invite(self.v, rev, [fid], "reviewer"))
        path = f"/notes/{fid}"
        root = event("comment", internal=True)
        self.assertEqual(staff.post(path, json=root).status_code, 200)
        for kind in ("reaction", "resolve", "reopen"):
            self.assertEqual(
                guest.post(path, json=event(kind, parent=root["id"])).status_code, 403
            )
            action = event(kind, parent=root["id"], internal=True)
            for _ in range(2):
                self.assertEqual(staff.post(path, json=action).status_code, 200)
            if kind != "reaction":
                self.assertEqual(
                    staff.post(path, json=dict(action, id=uuid4().hex)).status_code, 409
                )
        self.assertEqual(len(staff.get(path).json()), 4)
        self.assertEqual(guest.get(path).json(), [])
        self.assertEqual(
            review.export(self.v, rev, self.root / "out.json")["events"], 0
        )
        with self.v.connect() as db:
            self.assertEqual(db.execute("SELECT count(*) FROM outbox").fetchone()[0], 0)
        stale = "?review=" + staff_grant["id"]
        next_grant = review.invite(self.v, rev, [fid], "approver")
        staff.post("/session", json={"token": next_grant["fragment"][1:]})
        self.assertEqual(
            staff.post(path + stale, json=event("approve")).status_code, 403
        )
        self.assertEqual(staff.get(f"/media/{fid}/video" + stale).status_code, 403)
        self.assertEqual(staff.post("/logout" + stale, json={}).status_code, 403)
        self.assertEqual(staff.get(path).json(), [])


if __name__ == "__main__":
    unittest.main()
