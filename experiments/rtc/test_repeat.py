import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from repeat import extract


class RtcRepeatTests(unittest.TestCase):
    def test_extract_preserves_alarm_and_sibling_observations(self) -> None:
        result = {
            "rtc_pause_diagnostic": {
                "paused_clone_classification": {
                    "result": "passed_without_observed_delivery",
                    "reason": "guest RTC passed deadline; no alarm pending",
                },
                "control_clone_classification": {"result": "delivered"},
                "control_sample_while_a_paused": {"ping_response": "PONG"},
                "qmp_timestamps_ms_from_diagnostic_start": {
                    "pause_confirmation": 20,
                    "resume_confirmation": 7035,
                },
                "a_before_pause": {"parsed": {"alarm_deadline_epoch_seconds": 1234}},
                "paused_clone_samples_after_resume": [{"sample": 1}, {"sample": 2}],
                "control_clone_samples": [{"sample": 1}],
            },
            "ram_isolation": True,
            "disk_isolation": True,
            "template_ram_unchanged": True,
        }

        summary = extract(result, "host", 2)

        self.assertEqual(summary["trial"], 2)
        self.assertEqual(summary["paused_clone"], "passed_without_observed_delivery")
        self.assertEqual(summary["control_clone"], "delivered")
        self.assertEqual(summary["control_ping_during_pause"], "PONG")
        self.assertEqual(summary["pause_duration_ms"], 7015)
        self.assertEqual(summary["a_deadline_epoch_seconds"], 1234)
        self.assertEqual(summary["a_samples"], 2)
        self.assertTrue(summary["ram_isolation"])
        self.assertTrue(summary["disk_isolation"])
        self.assertTrue(summary["template_ram_unchanged"])


if __name__ == "__main__":
    unittest.main()
