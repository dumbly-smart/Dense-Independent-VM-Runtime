import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("summarize.py")
sys.path.insert(0, str(SCRIPT.parent))
from summarize import summarize


def sample_result(offset: int, ksm_run: int = 0) -> dict:
    return {
        "experiment": "two-clone-cow-probe",
        "ksm_run": ksm_run,
        "qemu_version": "QEMU emulator version 11.1.2",
        "kernel_version": "7.2.11-test",
        "guest": {"kind": "prepared", "image_sha256": "abc123"},
        "host": {
            "kernel_version": "7.2.11-test",
            "page_size_bytes": 4096,
            "kvm": {"accessible": True},
        },
        "guest_ram_mib": 256,
        "ram_divergence_pages": 8192,
        "divergence_scope": "clone A only",
        "clones": {"count": 2},
        "baseline": {
            "cgroup_memory_at_measurement": {
                "status": "measured",
                "current_bytes": 900 + offset,
                "memory_peak_bytes": 1100 + offset,
                "memory_limit": "max",
                "memory_max_bytes": None,
                "memory_stat": {"anon": 450 + offset, "file": 350, "kernel": 70, "pagetables": 8, "sec_pagetables": 4},
                "memory_events": {"high": 0, "max": 0, "oom": 0, "oom_kill": 0, "oom_group_kill": 0},
            },
            "vms": [
                {
                    "memory": {"pss_kib": 100 + offset, "ksm_kib": 4 + offset},
                    "ksm_stat": {
                        "fields": {
                            "ksm_rmap_items": 2 + offset,
                            "ksm_merging_pages": 1 + offset,
                            "ksm_zero_pages": 0,
                            "ksm_process_profit": -2048 + offset,
                            "ksm_mergeable": False,
                            "ksm_merge_any": False,
                        }
                    },
                },
                {
                    "memory": {"pss_kib": 200 + offset, "ksm_kib": 6 + offset},
                    "ksm_stat": {
                        "fields": {
                            "ksm_rmap_items": 3 + offset,
                            "ksm_merging_pages": 2 + offset,
                            "ksm_zero_pages": 1,
                            "ksm_process_profit": -1024 + offset,
                            "ksm_mergeable": False,
                            "ksm_merge_any": False,
                        }
                    },
                },
            ]
        },
        "snapshots": {
            "before_divergence": {
                "cgroup_memory": {
                    "status": "measured",
                    "current_bytes": 1000 + offset,
                    "memory_peak_bytes": 1200 + offset,
                    "memory_limit": "max",
                    "memory_max_bytes": None,
                    "memory_stat": {"anon": 500 + offset, "file": 400, "kernel": 80, "pagetables": 10, "sec_pagetables": 4},
                    "memory_events": {"high": 0, "max": 0, "oom": 0, "oom_kill": 0, "oom_group_kill": 0},
                },
                "clones": [
                    {
                        "memory": {"pss_kib": 100 + offset, "ksm_kib": 4 + offset},
                        "ram_mapping": {"pss_kib": 40 + offset, "ksm_kib": 2 + offset},
                        "ksm_stat": {
                            "status": "available",
                            "fields": {
                                "ksm_merging_pages": 2 + offset,
                                "ksm_rmap_items": 8 + offset,
                                "ksm_zero_pages": 1,
                                "ksm_process_profit": -10 + offset,
                                "ksm_mergeable": True,
                                "ksm_merge_any": False,
                            },
                        },
                    },
                    {
                        "memory": {"pss_kib": 200 + offset, "ksm_kib": 6 + offset},
                        "ram_mapping": {"pss_kib": 60 + offset, "ksm_kib": 3 + offset},
                        "ksm_stat": {
                            "status": "available",
                            "fields": {
                                "ksm_merging_pages": 3 + offset,
                                "ksm_rmap_items": 9 + offset,
                                "ksm_zero_pages": 2,
                                "ksm_process_profit": -5 + offset,
                                "ksm_mergeable": False,
                                "ksm_merge_any": True,
                            },
                        },
                    },
                ]
            },
            "after_divergence": {
                "cgroup_memory": {
                    "status": "measured",
                    "current_bytes": 1200 + offset,
                    "memory_peak_bytes": 1300 + offset,
                    "memory_limit": "max",
                    "memory_max_bytes": None,
                    "memory_stat": {"anon": 550 + offset, "file": 500, "kernel": 100, "pagetables": 15, "sec_pagetables": 4},
                    "memory_events": {"high": 0, "max": 0, "oom": 0, "oom_kill": 0, "oom_group_kill": 0},
                },
                "clones": [
                    {
                        "memory": {"pss_kib": 130 + offset, "ksm_kib": 8 + offset},
                        "ram_mapping": {"pss_kib": 70 + offset, "ksm_kib": 5 + offset},
                        "ksm_stat": {
                            "status": "available",
                            "fields": {
                                "ksm_merging_pages": 4 + offset,
                                "ksm_rmap_items": 10 + offset,
                                "ksm_zero_pages": 1,
                                "ksm_process_profit": -4 + offset,
                                "ksm_mergeable": True,
                                "ksm_merge_any": True,
                            },
                        },
                    },
                    {
                        "memory": {"pss_kib": 230 + offset, "ksm_kib": 10 + offset},
                        "ram_mapping": {"pss_kib": 90 + offset, "ksm_kib": 7 + offset},
                        "ksm_stat": {
                            "status": "available",
                            "fields": {
                                "ksm_merging_pages": 5 + offset,
                                "ksm_rmap_items": 11 + offset,
                                "ksm_zero_pages": 2,
                                "ksm_process_profit": -3 + offset,
                                "ksm_mergeable": True,
                                "ksm_merge_any": False,
                            },
                        },
                    },
                ]
            },
        },
        "ksm_telemetry": {
            "scope": "host-global counters; other KSM workloads may affect deltas",
            "counters_before": {"pages_shared": 10 + offset, "pages_sharing": 20},
            "counters_after": {"pages_shared": 14 + offset, "pages_sharing": 26},
            "ksmd_cpu_ticks_before": 1,
            "ksmd_cpu_ticks_after": 5,
            "ksmd_cpu_ticks_delta": 4,
        },
    }


class KsmSummaryTests(unittest.TestCase):
    def summarize(self, control: dict, with_ksm: dict) -> dict:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            control_path = root / "control.json"
            ksm_path = root / "ksm.json"
            output_path = root / "summary.json"
            control_path.write_text(json.dumps(control))
            ksm_path.write_text(json.dumps(with_ksm))
            subprocess.run(
                [sys.executable, str(SCRIPT), str(control_path), str(ksm_path), str(output_path)],
                check=True,
                capture_output=True,
                text=True,
            )
            return json.loads(output_path.read_text())

    def summarize_directly(self, control: dict, with_ksm: dict) -> dict:
        with tempfile.TemporaryDirectory() as temporary:
            control_path = Path(temporary) / "control.json"
            ksm_path = Path(temporary) / "ksm.json"
            control_path.write_text(json.dumps(control))
            ksm_path.write_text(json.dumps(with_ksm))
            return summarize(control_path, ksm_path)

    def test_sums_clone_pss_and_reports_global_ksm_counter_deltas(self) -> None:
        summary = self.summarize(sample_result(0), sample_result(10, ksm_run=1))
        self.assertEqual(summary["status"], "paired")
        self.assertEqual(summary["control"]["clone_pss_kib"], {"before": 300, "after": 360})
        self.assertEqual(summary["control"]["baseline_process_pss_kib"], 300)
        self.assertEqual(summary["control"]["baseline_process_ksm_kib"], 10)
        self.assertEqual(summary["control"]["baseline_process_ksm_merging_pages"], 3)
        self.assertEqual(summary["control"]["baseline_process_ksm_mergeable_vms"], 0)
        self.assertEqual(summary["control"]["ram_mapping_pss_kib"], {"before": 100, "after": 160})
        self.assertEqual(summary["control"]["clone_ksm_kib"], {"before": 10, "after": 18})
        self.assertEqual(summary["control"]["ram_mapping_ksm_kib"], {"before": 5, "after": 12})
        self.assertEqual(summary["with_ksm"]["clone_pss_kib"], {"before": 320, "after": 380})
        self.assertEqual(summary["with_ksm"]["clone_ksm_kib"], {"before": 30, "after": 38})
        self.assertEqual(summary["control"]["process_ksm_merging_pages"], {"before": 5, "after": 9})
        self.assertEqual(summary["control"]["process_ksm_rmap_items"], {"before": 17, "after": 21})
        self.assertEqual(summary["control"]["process_ksm_profit_bytes"], {"before": -15, "after": -7})
        self.assertEqual(summary["control"]["process_ksm_mergeable_clones"], {"before": 1, "after": 2})
        self.assertEqual(summary["control"]["process_ksm_merge_any_clones"], {"before": 1, "after": 1})
        self.assertEqual(summary["with_ksm"]["ksm_counter_deltas"]["pages_shared"], 4)
        self.assertEqual(summary["with_ksm"]["ksm_counter_deltas"]["pages_sharing"], 6)
        self.assertEqual(summary["with_ksm"]["ksmd_cpu_ticks_delta"], 4)
        self.assertEqual(summary["control"]["cgroup_memory"]["divergence_phase_delta"]["current_bytes"], 200)
        self.assertEqual(summary["control"]["cgroup_memory"]["divergence_phase_delta"]["memory_peak_bytes"], 100)
        self.assertEqual(summary["control"]["cgroup_memory"]["divergence_phase_delta"]["memory_stat"]["anon"], 50)
        self.assertEqual(summary["paired_cgroup_memory_differences_bytes"]["baseline"]["current_bytes"], -10)
        self.assertEqual(summary["paired_cgroup_memory_differences_bytes"]["baseline"]["memory_peak_bytes"], -10)
        self.assertEqual(summary["paired_cgroup_memory_differences_bytes"]["baseline_to_clone_delta"]["current_bytes"], 0)
        self.assertEqual(summary["paired_cgroup_memory_differences_bytes"]["divergence_phase_delta"]["current_bytes"], 0)
        self.assertEqual(summary["paired_cgroup_memory_differences_bytes"]["divergence_phase_delta"]["memory_stat"]["file"], 0)
        self.assertIn("host-global", summary["counter_scope_warning"])

    def test_summarizes_cgroup_and_leaves_missing_accounting_unknown(self) -> None:
        summary = self.summarize(sample_result(0), sample_result(0, ksm_run=1))
        self.assertEqual(summary["control"]["cgroup_memory"]["status"], "measured")
        result = sample_result(0)
        del result["baseline"]["cgroup_memory_at_measurement"]
        del result["snapshots"]["before_divergence"]["cgroup_memory"]
        del result["snapshots"]["after_divergence"]["cgroup_memory"]
        summary = self.summarize(result, sample_result(0, ksm_run=1))
        self.assertEqual(summary["control"]["cgroup_memory"]["status"], "unavailable")
        self.assertEqual(summary["paired_cgroup_memory_differences_bytes"]["status"], "unavailable")

    def test_missing_pss_is_unknown_instead_of_zero(self) -> None:
        result = sample_result(0)
        del result["snapshots"]["before_divergence"]["clones"][0]["memory"]["pss_kib"]
        summary = self.summarize(result, sample_result(0, ksm_run=1))
        self.assertIsNone(summary["control"]["clone_pss_kib"]["before"])

    def test_missing_ksm_mapping_accounting_is_unknown(self) -> None:
        result = sample_result(0)
        del result["snapshots"]["before_divergence"]["clones"][0]["ram_mapping"]["ksm_kib"]
        summary = self.summarize(result, sample_result(0, ksm_run=1))
        self.assertIsNone(summary["control"]["ram_mapping_ksm_kib"]["before"])

    def test_unavailable_process_ksm_stat_stays_unknown(self) -> None:
        result = sample_result(0)
        del result["snapshots"]["before_divergence"]["clones"][1]["ksm_stat"]
        summary = self.summarize(result, sample_result(0, ksm_run=1))
        self.assertIsNone(summary["control"]["process_ksm_merging_pages"]["before"])

    def test_rejects_non_probe_input(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            bad = root / "bad.json"
            good = root / "good.json"
            bad.write_text("{}")
            good.write_text(json.dumps(sample_result(0)))
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(bad), str(good), str(root / "summary.json")],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("two-clone-cow-probe", result.stderr)

    def test_rejects_mismatched_probe_configurations(self) -> None:
        control = sample_result(0)
        ksm = sample_result(0, ksm_run=1)
        ksm["ram_divergence_pages"] = 4096
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            control_path = root / "control.json"
            ksm_path = root / "ksm.json"
            control_path.write_text(json.dumps(control))
            ksm_path.write_text(json.dumps(ksm))
            result = subprocess.run(
                [sys.executable, str(SCRIPT), str(control_path), str(ksm_path), str(root / "summary.json")],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("not comparable", result.stderr)

    def test_rejects_arms_with_different_content_or_settle(self) -> None:
        for field, value, message in (
            ("divergence_content", "shared", "divergence content"),
            ("settle_secs", 30, "settle seconds"),
        ):
            for changed_arm in (0, 1):
                with self.subTest(field=field, changed_arm=changed_arm):
                    arms = [sample_result(0), sample_result(0, ksm_run=1)]
                    for arm in arms:
                        arm.update(divergence_content="random", settle_secs=0)
                    arms[changed_arm][field] = value
                    with self.assertRaisesRegex(ValueError, message):
                        self.summarize_directly(*arms)

    def test_rejects_arms_with_different_divergence_all(self) -> None:
        for changed_arm in (0, 1):
            for change in ({"divergence_all": True}, {"divergence_scope": "all clones"}):
                with self.subTest(changed_arm=changed_arm, change=change):
                    arms = [sample_result(0), sample_result(0, ksm_run=1)]
                    arms[changed_arm].update(change)
                    with self.assertRaisesRegex(ValueError, "divergence all: "):
                        self.summarize_directly(*arms)

    def test_missing_divergence_all_follows_the_recorded_scope(self) -> None:
        for scope, expected in (("clone A only", False), ("all clones", True)):
            with self.subTest(scope=scope):
                arms = [sample_result(0), sample_result(0, ksm_run=1)]
                for arm in arms:
                    arm["divergence_scope"] = scope
                configuration = self.summarize_directly(*arms)["configuration"]
                self.assertIs(configuration["divergence_all"], expected)

    def test_records_matching_content_and_settle(self) -> None:
        arms = [sample_result(0), sample_result(0, ksm_run=1)]
        for arm in arms:
            arm.update(divergence_content="shared", settle_secs=30)
        configuration = self.summarize_directly(*arms)["configuration"]
        self.assertEqual(configuration["divergence_content"], "shared")
        self.assertEqual(configuration["settle_secs"], 30)

    def test_older_results_match_only_the_default_content_and_settle(self) -> None:
        old, new = sample_result(0), sample_result(0, ksm_run=1)
        configuration = self.summarize_directly(old, new)["configuration"]
        self.assertEqual(configuration["divergence_content"], "random")
        self.assertEqual(configuration["settle_secs"], 0)
        new["divergence_content"] = "shared"
        with self.assertRaisesRegex(ValueError, "divergence content"):
            self.summarize_directly(old, new)

    def test_rejects_invalid_content_and_settle_records(self) -> None:
        for field, value in (
            ("divergence_all", 1),
            ("divergence_all", None),
            ("divergence_content", "zero"),
            ("divergence_content", None),
            ("settle_secs", 301),
            ("settle_secs", -1),
            ("settle_secs", False),
            ("settle_secs", None),
        ):
            with self.subTest(field=field, value=value):
                arms = [sample_result(0), sample_result(0, ksm_run=1)]
                for arm in arms:
                    arm[field] = value
                with self.assertRaisesRegex(ValueError, f"invalid {field}"):
                    self.summarize_directly(*arms)

    def test_rejects_runs_with_different_guest_images(self) -> None:
        control = sample_result(0)
        ksm = sample_result(0, ksm_run=1)
        ksm["guest"]["image_sha256"] = "different"
        with self.assertRaisesRegex(ValueError, "guest provenance"):
            with tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                control_path = root / "control.json"
                ksm_path = root / "ksm.json"
                control_path.write_text(json.dumps(control))
                ksm_path.write_text(json.dumps(ksm))
                summarize(control_path, ksm_path)

    def test_rejects_runs_with_different_host_configuration(self) -> None:
        control = sample_result(0)
        ksm = sample_result(0, ksm_run=1)
        ksm["host"]["page_size_bytes"] = 65536
        with self.assertRaisesRegex(ValueError, "host configuration"):
            with tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                control_path = root / "control.json"
                ksm_path = root / "ksm.json"
                control_path.write_text(json.dumps(control))
                ksm_path.write_text(json.dumps(ksm))
                summarize(control_path, ksm_path)

    def test_rejects_missing_provenance(self) -> None:
        control = sample_result(0)
        del control["guest"]
        with self.assertRaisesRegex(ValueError, "provenance"):
            with tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                control_path = root / "control.json"
                ksm_path = root / "ksm.json"
                control_path.write_text(json.dumps(control))
                ksm_path.write_text(json.dumps(sample_result(0, ksm_run=1)))
                summarize(control_path, ksm_path)

    def test_rejects_ksm_run_values_that_do_not_match_pair_roles(self) -> None:
        for control_run, ksm_run in ((1, 0), (0, 0), (0, "2"), (True, 1)):
            with self.subTest(control_run=control_run, ksm_run=ksm_run):
                with self.assertRaisesRegex(ValueError, "ksm_run"):
                    with tempfile.TemporaryDirectory() as temporary:
                        root = Path(temporary)
                        control_path = root / "control.json"
                        ksm_path = root / "ksm.json"
                        control_path.write_text(json.dumps(sample_result(0, control_run)))
                        ksm_path.write_text(json.dumps(sample_result(0, ksm_run)))
                        summarize(control_path, ksm_path)

    def test_accepts_pre_enabled_host_ksm_pair(self) -> None:
        summary = self.summarize(sample_result(0, ksm_run=1), sample_result(0, ksm_run=1))
        self.assertEqual(summary["comparison_mode"], "host-pre-enabled")

    def test_normalizes_sysfs_string_ksm_run_values(self) -> None:
        control = sample_result(0, ksm_run="0")
        with_ksm = sample_result(0, ksm_run="1")
        summary = self.summarize(control, with_ksm)
        self.assertEqual(summary["control"]["ksm_run_at_result"], 0)
        self.assertEqual(summary["with_ksm"]["ksm_run_at_result"], 1)


if __name__ == "__main__":
    unittest.main()
