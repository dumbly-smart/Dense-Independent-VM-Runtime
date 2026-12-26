import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from summarize_density import summarize


class DensitySummaryTests(unittest.TestCase):
    def test_summarizes_ratios_and_requires_complete_metric_samples(self) -> None:
        metrics = {
            "baseline_ready_ms": {"count": 2, "median": 1000},
            "baseline_pss_kib": {"count": 2, "median": 400},
            "clone_resume_ms": {"count": 2, "median": 250},
            "clone_pss_before_kib": {"count": 2, "median": 100},
            "clone_pss_after_kib": {"count": 2, "median": 132},
            "clone_pss_delta_kib": {"count": 2, "median": 32},
            "clone_ram_private_dirty_delta_kib": {"count": 2, "median": 30},
            "baseline_disk_bytes": {"count": 2, "median": 200_000},
            "clone_overlay_bytes": {"count": 2, "median": 68_000_000},
        }
        data = {
            "count": 4,
            "vcpus": 1,
            "ram_mib": 128,
            "aggregate": {"successful_run_count": 2, "metrics": metrics},
        }
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "summary.json"
            path.write_text(json.dumps(data))
            row = summarize(path)

        self.assertEqual(row["baseline_over_clone_pss_ratio"], 4)
        self.assertEqual(row["process_pss_reduction_percent"], 75)
        self.assertEqual(row["clone_overlay_bytes_median"], 68_000_000)

    def test_rejects_metric_count_mismatch(self) -> None:
        data = {
            "count": 2,
            "vcpus": 1,
            "ram_mib": 128,
            "aggregate": {
                "successful_run_count": 2,
                "metrics": {"baseline_ready_ms": {"count": 1, "median": 100}},
            },
        }
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "summary.json"
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "sample count"):
                summarize(path)


if __name__ == "__main__":
    unittest.main()
