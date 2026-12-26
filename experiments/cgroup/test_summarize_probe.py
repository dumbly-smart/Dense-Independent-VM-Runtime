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
            "memory_stat": {
                "anon": current - 30,
                "file": 20,
                "kernel": 10,
                "kernel_stack": 2,
                "pagetables": 3,
                "percpu": 4,
                "slab": 5,
                "slab_reclaimable": 6,
                "slab_unreclaimable": 7,
                "sock": 8,
                "sec_pagetables": 9,
                "vmalloc": 10,
            },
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
        self.assertEqual([row["kernel_stack_bytes"] for row in rows], [2, 2, 2])
        self.assertEqual([row["pagetables_bytes"] for row in rows], [3, 3, 3])
        self.assertEqual([row["percpu_bytes"] for row in rows], [4, 4, 4])
        self.assertEqual([row["slab_reclaimable_bytes"] for row in rows], [6, 6, 6])
        self.assertEqual([row["slab_unreclaimable_bytes"] for row in rows], [7, 7, 7])
        self.assertEqual([row["sock_bytes"] for row in rows], [8, 8, 8])
        self.assertEqual([row["sec_pagetables_bytes"] for row in rows], [9, 9, 9])
        self.assertEqual([row["vmalloc_bytes"] for row in rows], [10, 10, 10])

    def test_rejects_missing_cgroup_stage(self) -> None:
        data = sample_result()
        data["snapshots"]["after_divergence"]["cgroup_memory"]["status"] = "unavailable"
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "run-01.json"
            path.write_text(json.dumps(data))
            with self.assertRaisesRegex(ValueError, "missing at clones_after_divergence"):
                rows_for_result(path)

    def test_missing_kernel_subfields_remain_unknown(self) -> None:
        data = sample_result()
        for cgroup in (
            data["baseline"]["cgroup_memory_at_measurement"],
            data["snapshots"]["before_divergence"]["cgroup_memory"],
            data["snapshots"]["after_divergence"]["cgroup_memory"],
        ):
            cgroup["memory_stat"] = {"anon": 1, "file": 1, "kernel": 1}
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "run-01.json"
            path.write_text(json.dumps(data))
            rows = rows_for_result(path)
        self.assertTrue(all(row["kernel_stack_bytes"] is None for row in rows))
        self.assertTrue(all(row["pagetables_bytes"] is None for row in rows))
        self.assertTrue(all(row["sec_pagetables_bytes"] is None for row in rows))


if __name__ == "__main__":
    unittest.main()
