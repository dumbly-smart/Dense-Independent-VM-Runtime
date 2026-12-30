import argparse
import ast
import json
import shutil
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import write_drop_trials as wdt  # noqa: E402

REAL_PROBE = HERE.parent / "template-tree" / "probe.py"


class _TempCheckerTest(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory(prefix="write-drop-test-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.parent = self.root / "parent"
        self.ack = self.root / "ack.txt"
        self.attempts = self.root / "attempts.txt"

    def publish_artifacts(self, count: int, seed: int = 7) -> None:
        args = argparse.Namespace(
            probe=str(REAL_PROBE),
            parent=str(self.parent),
            ack=str(self.ack),
            attempts=str(self.attempts),
            seed=seed,
            max_artifacts=count,
        )
        self.assertEqual(wdt.publish(args), 0)

    def check(self, cut_ns: int) -> dict:
        args = argparse.Namespace(
            parent=str(self.parent),
            ack=str(self.ack),
            attempts=str(self.attempts),
            cut_ns=str(cut_ns),
        )
        return wdt.check(args)

    def read_acks(self) -> list[dict]:
        return [json.loads(line) for line in self.ack.read_text().splitlines() if line]

    @staticmethod
    def violation_types(result: dict) -> list[str]:
        return [violation["type"] for violation in result["violations"]]


class MakeControlTests(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory(prefix="write-drop-control-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_real_probe_has_exactly_two_fsync_calls_replaced(self) -> None:
        destination = self.root / "probe_nofsync.py"
        diff_out = self.root / "probe_nofsync.diff"
        source_before = REAL_PROBE.read_text()

        info = wdt.make_control(REAL_PROBE, destination, diff_out)

        self.assertEqual(info["replaced_fsync_calls"], 2)
        patched = destination.read_text()
        self.assertNotIn("os.fsync(", patched)
        self.assertEqual(patched.count("(lambda _fd: None)("), 2)
        ast.parse(patched)  # the patched copy must still be valid Python
        self.assertEqual(info["destination_sha256"], wdt.sha256_file(destination))
        self.assertIn("-        os.fsync(", diff_out.read_text())
        # The repo probe is never edited.
        self.assertEqual(REAL_PROBE.read_text(), source_before)

    def test_refuses_source_with_other_fsync_count(self) -> None:
        for count in (0, 1, 3):
            with self.subTest(fsync_calls=count):
                source = self.root / f"source_{count}.py"
                body = "import os\n" + "".join(f"os.fsync({i})\n" for i in range(count))
                source.write_text(body)
                destination = self.root / f"dest_{count}.py"

                with self.assertRaises(SystemExit):
                    wdt.make_control(source, destination, None)
                self.assertFalse(destination.exists())


class PublishAndCheckTests(_TempCheckerTest):
    def test_clean_publish_gives_no_violations(self) -> None:
        self.publish_artifacts(3)
        cut_ns = time.time_ns()

        result = self.check(cut_ns)

        self.assertEqual(result["violation_count"], 0, result["violations"])
        self.assertEqual(result["acks_recorded"], 3)
        self.assertEqual(result["acks_pre_cut"], 3)
        self.assertEqual(result["pre_cut_acks_verified_intact"], 3)
        self.assertEqual(result["visible_final_names"], 3)
        self.assertEqual(result["staging_leftovers"], [])
        self.assertFalse(result["acks_partial_line"])

    def test_deleted_acknowledged_artifact_is_acked_missing(self) -> None:
        self.publish_artifacts(3)
        name = self.read_acks()[1]["name"]
        self.assertEqual(name, "artifact-00001")
        shutil.rmtree(self.parent / name)

        result = self.check(time.time_ns())

        self.assertEqual(self.violation_types(result), ["acked_missing"])
        self.assertEqual(result["violations"][0]["name"], name)
        self.assertEqual(result["pre_cut_acks_verified_intact"], 2)

    def test_truncated_payload_is_acked_incomplete_and_invalid_final_name(self) -> None:
        self.publish_artifacts(3)
        name = "artifact-00001"
        payload = self.parent / name / wdt.PAYLOAD_NAME
        payload.write_bytes(payload.read_bytes()[: payload.stat().st_size // 2])

        result = self.check(time.time_ns())

        types = self.violation_types(result)
        self.assertIn("acked_incomplete", types)
        self.assertIn("partial_or_invalid_final_name", types)
        self.assertEqual(result["violation_count"], 2)
        incomplete = [v for v in result["violations"] if v["type"] == "acked_incomplete"]
        self.assertEqual(incomplete[0]["name"], name)
        self.assertEqual(incomplete[0]["reason"], "payload size mismatch")
        self.assertEqual(result["pre_cut_acks_verified_intact"], 2)

    def test_missing_artifact_acked_after_cut_is_informational(self) -> None:
        self.publish_artifacts(2)
        acks = self.read_acks()
        late = acks[1]
        self.assertEqual(late["name"], "artifact-00001")
        shutil.rmtree(self.parent / late["name"])
        # The cut is the late ack's own timestamp, so that ack is post-cut (ack_ns >= cut_ns).
        cut_ns = late["ack_ns"]

        result = self.check(cut_ns)

        self.assertEqual(result["violation_count"], 0, result["violations"])
        self.assertEqual(result["acks_pre_cut"], 1)
        self.assertEqual(result["acks_post_cut"], 1)
        self.assertEqual(result["post_cut_acks_not_durable_informational"], 1)
        self.assertEqual(result["pre_cut_acks_verified_intact"], 1)

    def test_trailing_partial_ack_line_is_reported_and_not_counted(self) -> None:
        self.publish_artifacts(3)
        with self.ack.open("ab") as handle:
            handle.write(b'{"index": 3, "name": "artifact-00003"')

        result = self.check(time.time_ns())

        self.assertTrue(result["acks_partial_line"])
        self.assertEqual(result["acks_recorded"], 3)
        self.assertEqual(result["acks_pre_cut"], 3)
        self.assertEqual(result["violation_count"], 0, result["violations"])


if __name__ == "__main__":
    unittest.main()
