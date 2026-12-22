"""Live restrictions, explicit metadata approvals and protected collection delivery."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import catalogue
import demo
import media
import policy
import review
import review_fixture
from store import HERE, Vault
from test_feedback import comment, upload


class Delivery(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.v = Vault(self.root / "vault")
        self.project, self.rev, self.files = demo.collection(self.v, self.root)
        self.video, self.opening, self.closing = self.files
        self.api = review_fixture.application(self, self.v)

    def cli(self, *args):
        return json.loads(
            subprocess.check_output(
                [sys.executable, HERE / "studio.py", "--vault", self.v.root, *args]
            )
        )

    def login(self, grant):
        client = review_fixture.client(self.api, headers={"x-kehpt": "1"})
        self.addCleanup(client.close)
        response = client.post("/session", json={"token": grant["fragment"][1:]})
        self.assertEqual(response.status_code, 200)
        return client

    def invite(self, **options):
        return self.login(review.invite(self.v, self.rev, self.files, **options))

    def test_drive_membership_tracks_projects_and_revisions(self):
        rev, fid, older, old_fid = demo.comparison(self.v, self.root)
        other = next(r["project"] for r in self.v.revisions() if r["rev"] == rev)
        clients = [
            self.invite(original=True),
            self.login(review.invite(self.v, rev, [fid], original=True)),
            self.login(review.invite(self.v, older, [old_fid], original=True)),
        ]

        def originals():
            return [c.get("/collection").json()["original"] for c in clients]

        self.cli("policy", "assign", "Agency", self.project)
        self.cli("policy", "deny", "original", "--drive", "Agency")
        self.assertEqual(originals(), [False, True, True])
        self.cli("policy", "assign", "Agency", other)
        self.assertEqual(len(self.cli("policy", "drives")), 2)
        self.assertEqual(originals(), [False, False, False])
        with self.assertRaises(ValueError):
            policy.assign(self.v, "Other", other)
        with self.assertRaises(ValueError):
            policy.assign(self.v, "Other", other, remove=True)
        self.v.backup(self.root / "drive-copy")
        with Vault(self.root / "drive-copy").connect() as db:
            self.assertIn("original", policy.denied(db, older, old_fid, None))
        self.cli("policy", "unassign", "Agency", other)
        self.assertEqual(originals(), [False, True, True])

    def test_hierarchy_and_restore(self):
        client = self.invite(proxy=True, original=True, metadata=["meta.title"])
        plain = self.invite()
        cut = f"/media/{self.video}/"
        self.assertEqual(client.get(cut + "original").status_code, 200)
        self.assertEqual(client.get(cut + "download").status_code, 200)
        workspace = self.cli("policy", "deny", "original")
        project = self.cli("policy", "deny", "proxy", "--project", self.project)
        folder = self.cli(
            "policy",
            "deny",
            "view",
            "--project",
            self.project,
            "--folder",
            "data/Proof",
        )
        self.assertEqual(len(self.cli("policy", "list")), 3)
        rules = self.cli("policy", "explain", self.rev, self.opening)
        self.assertEqual(set(rules["denied"]), set(policy.RIGHTS))
        self.assertEqual(
            {r["id"] for r in rules["rules"]},
            {r["id"] for r in (workspace, project, folder)},
        )
        self.assertEqual(
            [r["id"] for r in client.get("/collection").json()["items"]],
            [self.video, self.closing],
        )
        self.assertNotIn(self.opening, client.get("/collection").text)
        self.assertEqual(client.get("/collection?q=Opening").json()["items"], [])
        for path in (
            cut + "original",
            cut + "download",
            f"/media/{self.opening}/poster",
            f"/notes/{self.opening}",
        ):
            self.assertEqual(client.get(path).status_code, 403)
        self.assertEqual(client.get(cut + "video").status_code, 200)
        self.assertEqual(client.get(f"/media/{self.closing}/poster").status_code, 200)
        file_rule = policy.add(self.v, "original", project=self.project, fid=self.video)
        self.cli("policy", "remove", workspace["id"])
        self.assertEqual(client.get(cut + "original").status_code, 403)
        self.assertEqual(client.get(f"/media/{self.closing}/original").status_code, 200)
        self.assertFalse(client.get("/collection").json()["original"])
        self.v.backup(self.root / "backup")
        recovered = Vault(self.root / "backup")
        with recovered.connect() as db:
            self.assertIn("view", policy.denied(db, self.rev, self.opening, None))
            self.assertEqual(
                policy.denied(db, self.rev, self.video, None), {"original", "proxy"}
            )
        policy.remove(self.v, file_rule["id"])
        self.assertEqual(client.get(cut + "original").status_code, 200)
        self.assertEqual(plain.get(cut + "original").status_code, 403)
        self.assertIn("policy-remove", [r["action"] for r in self.cli("audit")])

    def test_metadata_approval_is_pinned_and_search_is_filtered(self):
        grant = self.cli(
            "invite",
            self.rev,
            "--files",
            *self.files,
            "--title",
            "Proof review",
            "--theme",
            "clay",
            "--message",
            "Check the grade.",
            "--metadata",
            "meta.title",
        )
        client = self.login(grant)
        result = client.get("/collection").json()
        self.assertEqual(
            (result["title"], result["theme"], result["message"]),
            ("Proof review", "clay", "Check the grade."),
        )
        self.assertEqual(result["items"][0]["metadata"], {"meta.title": "Colour study"})
        self.assertEqual(len(client.get("/collection?q=frame").json()["items"]), 2)
        for term in (
            "Field Studio",
            "Internal estimate",
            "First review",
            "Sequence.mp4",
            "Local operator",
        ):
            self.assertEqual(
                client.get("/collection", params={"q": term}).json()["items"], []
            )
        self.assertNotIn("Opening frame", self.invite().get("/collection").text)
        for field in ("meta.creator", "custom.private", "path"):
            with self.assertRaises(ValueError):
                self.invite(metadata=[field])
        with self.assertRaises(ValueError):
            self.invite(theme="external")
        catalogue.share(self.v, self.rev, self.video, clear=True)
        args = (
            self.v,
            self.rev,
            self.video,
            ["meta.title", "meta.credit", "custom.stage"],
        )
        catalogue.share(*args, expect=catalogue.share(*args)["planToken"])
        self.assertEqual(client.get("/collection?q=colour").json()["items"], [])
        fresh = self.invite(metadata=["meta.title"])
        self.assertEqual(len(fresh.get("/collection?q=colour").json()["items"]), 1)
        self.assertNotIn("Colour study", json.dumps(self.cli("audit")))
        policy.add(self.v, "metadata", project=self.project, fid=self.opening)
        self.assertEqual(fresh.get("/collection?q=Opening").json()["items"], [])
        self.assertEqual(fresh.get(f"/media/{self.opening}/poster").status_code, 200)
        self.assertFalse(fresh.get("/collection").json()["items"][1]["metadata"])
        metadata = self.root / "edit.json"
        metadata.write_text(json.dumps({"metadata": {"title": "Do not share"}}))
        media.annotate(self.v, self.rev, self.video, metadata)
        self.assertEqual(fresh.get("/collection").json()["items"][0]["metadata"], {})

    def test_guest_account_and_mention_isolation(self):
        review.change(self.v, "person", "worker", True)
        staff = self.invite(role="staff", subject="worker", attachments=True)
        guest = self.invite(role="reviewer", handle="client", attachments=True)
        notes = f"/notes/{self.video}"
        msg = comment(mention="client", attachment=upload())
        self.assertEqual(staff.post(notes, json=msg).status_code, 200)
        link = f"/attachments/{self.video}/" + msg["id"]
        self.assertEqual(guest.get(link).status_code, 200)
        policy.add(self.v, "attachments", guests=True)
        self.assertNotIn("attachment", guest.get(notes).text)
        self.assertEqual(guest.get(link).status_code, 403)
        self.assertEqual(
            guest.post(notes, json=comment(attachment=upload())).status_code, 403
        )
        self.assertEqual(staff.get(link).status_code, 200)
        policy.add(self.v, "view", guests=True, project=self.project, fid=self.video)
        self.assertEqual(guest.get("/mentions").json(), [])
        self.assertEqual(guest.post(notes, json=comment()).status_code, 403)
        self.assertEqual(
            staff.post(notes, json=comment(mention="client")).status_code, 422
        )
        self.assertEqual(staff.get(notes).status_code, 200)
        policy.add(self.v, "view", subject="worker")
        self.assertEqual(staff.get("/collection").status_code, 403)
        self.assertEqual(staff.get(link).status_code, 403)
        self.assertEqual(staff.post("/logout", json={}).status_code, 200)
        self.assertEqual(guest.get("/collection").status_code, 200)

    def test_hidden_reference_slots_do_not_shift(self):
        rev, fid, old, ref = demo.comparison(self.v, self.root)
        client = self.login(
            review.invite(self.v, rev, [fid], comparisons=[(fid, old, ref)])
        )
        url = f"/reference/{fid}/0"
        self.assertEqual(client.get(url).status_code, 200)
        project = next(r["project"] for r in self.v.revisions() if r["rev"] == rev)
        policy.add(self.v, "view", project=project, fid=ref)
        self.assertEqual(client.get(url).status_code, 403)
        self.assertNotIn(old, client.get("/collection").text)
        self.assertEqual(client.get(f"/media/{fid}/video").status_code, 200)
        # This project reuses the demo source ID. A project rule cannot affect the other project.
        self.assertEqual(self.video, ref)
        self.assertEqual(self.invite().get(f"/media/{ref}/video").status_code, 200)

    def test_password_expiry_reenable_and_rule_validation(self):
        for options in (
            {"folder": "data"},
            {"project": self.project, "folder": "data/Pro"},
            {"project": self.project, "folder": "data/Proof/"},
            {"project": "unknown"},
            {"project": self.project, "fid": "unknown"},
            {"subject": "unknown"},
        ):
            with self.assertRaises(ValueError):
                policy.add(self.v, "view", **options)
        grant = review.invite(
            self.v,
            self.rev,
            self.files,
            password="sample-only",
            hours=1,
            theme="indigo",
        )
        req = {"token": grant["fragment"][1:], "password": "sample-only"}
        with review_fixture.client(self.api, headers={"x-kehpt": "1"}) as client:

            def login():
                return client.post("/session", json=req).status_code

            self.assertEqual(
                client.post("/session", json=dict(req, password="wrong")).status_code,
                403,
            )
            self.assertEqual(login(), 200)
            review.change(self.v, "grant", grant["id"], False)
            self.assertEqual(login(), 403)
            review.change(self.v, "grant", grant["id"], True)
            self.assertEqual(client.get("/collection").status_code, 403)
            rule = policy.add(self.v, "view")
            self.assertEqual(login(), 403)
            policy.remove(self.v, rule["id"])
            self.assertEqual(login(), 200)
            with self.v.connect() as db:
                db.execute("UPDATE grants SET expires=0 WHERE id=?", (grant["id"],))
            self.assertEqual(client.get("/collection").status_code, 403)
            self.assertEqual(login(), 403)
        log = json.dumps(self.cli("audit"))
        self.assertIn("policy-deny", log)
        self.assertNotIn(req["password"], log)
        self.assertNotIn(req["token"], log)


if __name__ == "__main__":
    unittest.main()
