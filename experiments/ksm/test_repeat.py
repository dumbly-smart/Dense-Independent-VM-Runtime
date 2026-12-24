import importlib.util
import unittest
from pathlib import Path

MODULE = Path(__file__).with_name("repeat.py")
SPEC = importlib.util.spec_from_file_location("densevm_ksm_repeat", MODULE)
repeat = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(repeat)


class RepeatSummaryTests(unittest.TestCase):
    def test_summarizes_median_and_range_for_each_trial(self):
        def comparison(delta, shared):
            return {
                "control": {
                    "clone_pss_kib": {"before": 100, "after": 110 + delta},
                    "ram_mapping_pss_kib": {"before": 80, "after": 90 + delta},
                },
                "with_ksm": {
                    "clone_pss_kib": {"before": 100, "after": 120 + delta},
                    "ram_mapping_pss_kib": {"before": 70, "after": 80 + delta},
                    "ksm_counter_deltas": {"pages_shared": shared, "pages_sharing": shared // 2},
                    "ksmd_cpu_ticks_delta": 3,
                },
            }
        summary = repeat.summarize_trials([
            {"comparison": comparison(0, 10)},
            {"comparison": comparison(10, 20)},
            {"comparison": comparison(20, 30)},
        ])
        self.assertEqual(summary["control_pss_delta_kib"]["median"], 20)
        self.assertEqual(summary["control_pss_delta_kib"]["min"], 10)
        self.assertEqual(summary["control_pss_delta_kib"]["max"], 30)
        self.assertEqual(summary["ksm_pages_shared_delta"]["median"], 20)
        self.assertEqual(summary["paired_after_pss_reduction_kib"]["per_trial"], [-10.0, -10.0, -10.0])

    def test_empty_trial_set_keeps_statistics_unknown(self):
        summary = repeat.summarize_trials([])
        self.assertIsNone(summary["ksm_pss_delta_kib"]["median"])
        self.assertEqual(summary["ksm_pss_delta_kib"]["known_count"], 0)


if __name__ == "__main__":
    unittest.main()
