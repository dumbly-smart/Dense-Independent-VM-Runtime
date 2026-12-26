import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from summarize_probe import rows_for_result


def sample_result() -> dict:
    def cgroup(current: int) -> dict:
        return {
            "status": "measured",
            "current_bytes": current,
            "memory_stat": {"anon": current - 30, "file": 20, "kernel": 10},
            "memory_events": {"high": 0, "max": 0, "oom": 0, "oom_kill": 0},
        }

    return {
        "guest_ram_mib": 128,
        "baseline": {
            "count": 1,
            "vms": [{"memory": {"pss_kib": 100}}],
            "cgroup_memory_at_measurement": cgroup(1000),
        },
        "snapshots": {
            "before_divergence": {
                "cgroup_memory": cgroup(500),
                "clones": [{"memory": {"pss_kib": 50}}],
            },
            "after_divergence": {
                "cgroup_memory": cgroup(550),
                "clones": [{"memory": {"pss_kib": 55}}],
            },
        },
    }


class CgroupProbeSummaryTests(unittest.TestCase):
    def test_emits_three_stages_with_aggregate_qemu_pss(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "run-01.json"
            path.write_text(json.dumps(sample_result()))
            rows = rows_for_result(path)

        self.assertEqual([row["stage"] for row in rows], [
            "baseline",
            "clones_before_divergence",
            "clones_after_divergence",
        ])
        self.assertEqual([row["pss_kib"] for row in rows], [100, 50, 55])
        self.assertEqual([row["memory_current_bytes"] for row in rows], [1000, 500, 550])

    def test_rejects_missing_cgroup_stage(self) -> None:
        data = sample_result()
        data["snapshots"]["after_divergence"]["cgroup_memory"]["status"] = "unavailable"
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "run-01.json"
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "missing at clones_after_divergence"):
                rows_for_result(path)


if __name__ == "__main__":
    unittest.main()
