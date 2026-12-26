import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from plot_divergence import summarize_result


class DivergencePlotTests(unittest.TestCase):
    def test_summarizes_process_pss_and_target_private_dirty_delta(self) -> None:
        before = [
            {"memory": {"pss_kib": 100}, "ram_mapping": {"private_dirty_kib": 20}}
            for _ in range(8)
        ]
        after = [
            {"memory": {"pss_kib": 125}, "ram_mapping": {"private_dirty_kib": 45}},
            *[
                {"memory": {"pss_kib": 100}, "ram_mapping": {"private_dirty_kib": 21}}
                for _ in range(7)
            ],
        ]
        data = {
            "effective_ram_divergence_percent": 100,
            "divergence_scope": "clone A only",
            "ram_divergence_bytes": 32 * 1024 * 1024,
            "baseline": {"vms": [{"memory": {"pss_kib": 200}} for _ in range(8)]},
            "snapshots": {
                "before_divergence": {"clones": before},
                "after_divergence": {"clones": after},
            },
        }
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "result.json"
            path.write_text(json.dumps(data))
            row = summarize_result(path, 100)

        self.assertEqual(row["divergence_bytes"], 32 * 1024 * 1024)
        self.assertEqual(row["baseline_pss_kib"], 1600)
        self.assertEqual(row["clone_pss_delta_kib"], 25)
        self.assertEqual(row["clone_a_private_dirty_delta_kib"], 25)
        self.assertEqual(row["max_abs_sibling_private_dirty_delta_kib"], 1)

    def test_rejects_mismatched_divergence_percentage(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "result.json"
            path.write_text(json.dumps({"effective_ram_divergence_percent": 10}))
            with self.assertRaisesRegex(ValueError, "does not match 25%"):
                summarize_result(path, 25)


if __name__ == "__main__":
    unittest.main()
