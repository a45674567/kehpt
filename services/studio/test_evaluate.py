"""Search accuracy and fixture checks without a hosted service."""

import tempfile
import unittest
from pathlib import Path

import evaluate
import media
from store import HERE, Vault


class Evaluation(unittest.TestCase):
    def test_precision_denominator_and_deduplication(self):
        a, b = ("first", 10), ("second", 20)
        metrics = evaluate.score([a, a, b], {b})
        self.assertEqual(metrics["precisionAt5"], 0.2)
        self.assertEqual(metrics["recallAt5"], 1)
        self.assertEqual(metrics["firstRelevantRank"], 2)
        self.assertEqual(evaluate.percentile(list(range(1, 21)), 0.95), 19)

    def test_boundary_order_and_invalid_labels(self):
        with tempfile.TemporaryDirectory() as tmp:
            v = Vault(Path(tmp) / "workspace")
            rev = v.publish(HERE.parents[1] / "examples/oml-review/Project.ml")[
                "revision"
            ]
            self.assertEqual(media.index(v, rev)["failed"], [])
            fid = media.search(v, rev, "Sequence.mp4")[0]["fid"]
            with v.connect() as db:
                db.executemany(
                    "INSERT INTO spans VALUES(?,?,?,?,?,?)",
                    [
                        (rev, fid, 100, 150, "caption", "Seasonal"),
                        (rev, fid, 200, 250, "speech", "The open SEA."),
                        (rev, fid, 300, 350, "tag", "see the sea"),
                    ],
                )
            case = {"query": "sea", "relevant": [{"file": fid, "start_ms": 200}]}
            self.assertEqual(
                [r["start_ms"] for r in media.search(v, rev, "SEA")], [200, 300, 100]
            )
            labels = {"revision": rev, "queries": [case]}
            result = evaluate.evaluate(v, labels, 2)
            self.assertEqual(result["cases"][0]["mappedMoments"], 3)
            self.assertEqual(result["cases"][0]["firstRelevantRank"], 1)
            self.assertEqual(result["methods"]["text"]["samples"], 2)
            for invalid in (
                [],
                [{"file": "unknown", "start_ms": 0}],
                [{"file": fid, "start_ms": 9000}],
                case["relevant"] * 2,
            ):
                case["relevant"] = invalid
                with self.assertRaises(ValueError):
                    evaluate.evaluate(v, labels, 1)


if __name__ == "__main__":
    unittest.main()
