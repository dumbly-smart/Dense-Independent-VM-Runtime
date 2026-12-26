import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from plot_divergence import summarize_repeats, summarize_result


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
        self.assertEqual(row["baseline_pss_kib_median"], 1600)
        self.assertEqual(row["clone_pss_delta_kib_median"], 25)
        self.assertEqual(row["clone_a_private_dirty_delta_kib_median"], 25)
        self.assertEqual(row["clone_a_private_dirty_delta_kib_min"], 25)
        self.assertEqual(row["clone_a_private_dirty_delta_kib_max"], 25)

    def test_rejects_mismatched_divergence_percentage(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "result.json"
            path.write_text(json.dumps({"effective_ram_divergence_percent": 10}))
            with self.assertRaisesRegex(ValueError, "does not match 25%"):
                summarize_result(path, 25)

    def test_summarizes_repeated_ranges_and_checks_sample_consistency(self) -> None:
        data = {
            "divergence_percent": 5,
            "runs": [
                {"status": "passed", "measurements": {"divergence_bytes": 1_677_721, "clone_pss_delta_kib": 1779, "clone_ram_private_dirty_delta_kib": 1740}},
                {"status": "passed", "measurements": {"divergence_bytes": 1_677_721, "clone_pss_delta_kib": 1805, "clone_ram_private_dirty_delta_kib": 1768}},
            ],
            "aggregate": {"successful_run_count": 2, "metrics": {
                "baseline_pss_kib": {"count": 2, "median": 1_600_000.0},
                "clone_pss_delta_kib": {"count": 2, "min": 1779, "median": 1792.0, "max": 1805},
                "clone_ram_private_dirty_delta_kib": {"count": 2, "min": 1740, "median": 1754.0, "max": 1768},
            }},
        }
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "summary.json"
            path.write_text(json.dumps(data))
            row = summarize_repeats(path, 5)

        self.assertEqual(row["sample_count"], 2)
        self.assertEqual(row["divergence_bytes"], 1_677_721)
        self.assertEqual(row["clone_pss_delta_kib_median"], 1792.0)
        self.assertEqual(row["clone_pss_delta_kib_min"], 1779)
        self.assertEqual(row["clone_a_private_dirty_delta_kib_max"], 1768)

    def test_repeated_summary_rejects_divergence_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "summary.json"
            path.write_text(json.dumps({"divergence_percent": 10}))
            with self.assertRaisesRegex(ValueError, "does not match 25%"):
                summarize_repeats(path, 25)

    def test_repeated_summary_rejects_aggregate_sample_count_mismatch(self) -> None:
        data = {
            "divergence_percent": 5,
            "runs": [{"status": "passed", "measurements": {"divergence_bytes": 100}}],
            "aggregate": {
                "successful_run_count": 2,
                "metrics": {
                    "baseline_pss_kib": {"count": 2, "median": 1000},
                    "clone_pss_delta_kib": {
                        "count": 2,
                        "min": 10,
                        "median": 11,
                        "max": 12,
                    },
                    "clone_ram_private_dirty_delta_kib": {
                        "count": 2,
                        "min": 9,
                        "median": 10,
                        "max": 11,
                    },
                },
            },
        }
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "summary.json"
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "successful run count"):
                summarize_repeats(path, 5)


if __name__ == "__main__":
    unittest.main()
