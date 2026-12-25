import importlib.util
import tempfile
import unittest
from pathlib import Path

MODULE = Path(__file__).with_name("plot_divergence_sweep.py")
SPEC = importlib.util.spec_from_file_location("densevm_ksm_plot_sweep", MODULE)
plotter = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(plotter)


class DivergencePlotDataTests(unittest.TestCase):
    def test_partial_sweeps_keep_failed_and_not_run_points_distinct(self):
        with tempfile.TemporaryDirectory() as temporary:
            manifest = Path(temporary) / "sweep.json"
            manifest.write_text(
                '{"points": [{"divergence_percent": 0, "status": "complete", '
                '"runs_completed": 6, "statistics": {'
                '"paired_cgroup_baseline_to_clone_anon_delta_bytes": '
                '{"median": 10, "min": 5, "max": 15}, '
                '"paired_after_ram_mapping_pss_reduction_kib": '
                '{"median": 8, "min": 6, "max": 9}}}, '
                '{"divergence_percent": 50, "status": "failed", "runs_completed": 0}]}'
            )
            rows = plotter.read_point_data([manifest])
        self.assertEqual(rows[0]["status"], "complete")
        self.assertEqual(rows[0]["anon_median_bytes"], 10)
        self.assertEqual(rows[4]["status"], "failed")
        self.assertIsNone(rows[4]["anon_median_bytes"])
        self.assertEqual(rows[5]["status"], "not-run")

    def test_overlapping_sweep_points_are_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            first = Path(temporary) / "one.json"
            second = Path(temporary) / "two.json"
            first.write_text('{"points": [{"divergence_percent": 0, "status": "complete"}]}')
            second.write_text('{"points": [{"divergence_percent": 0, "status": "complete"}]}')
            with self.assertRaisesRegex(ValueError, "duplicate divergence point 0%"):
                plotter.read_point_data([first, second])


if __name__ == "__main__":
    unittest.main()
