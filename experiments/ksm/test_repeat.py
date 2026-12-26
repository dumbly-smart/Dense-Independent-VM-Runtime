import contextlib
import importlib.util
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

MODULE = Path(__file__).with_name("repeat.py")
SPEC = importlib.util.spec_from_file_location("densevm_ksm_repeat", MODULE)
repeat = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(repeat)


class RepeatSummaryTests(unittest.TestCase):
    def test_runner_transcript_is_streamed_and_saved(self):
        with tempfile.TemporaryDirectory() as temporary:
            log = Path(temporary) / "runner.log"
            terminal = io.StringIO()
            with contextlib.redirect_stdout(terminal):
                code = repeat.run_logged(
                    [sys.executable, "-c", "import sys; print('out'); print('err', file=sys.stderr)"],
                    Path.cwd(),
                    log,
                )
            self.assertEqual(code, 0)
            self.assertEqual(set(terminal.getvalue().splitlines()), {"out", "err"})
            self.assertEqual(log.read_text(), terminal.getvalue())

    def test_partial_probe_results_are_kept_when_the_pair_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            temp_out = root / "temporary"
            trial_dir = root / "trial"
            (temp_out / "template-cow").mkdir(parents=True)
            trial_dir.mkdir()
            source = temp_out / "template-cow" / "result.json"
            source.write_text(json.dumps({"partial": True}))
            repeat.copy_available_probe_results(temp_out, trial_dir)
            self.assertEqual(
                json.loads((trial_dir / "template-cow-result.json").read_text()),
                {"partial": True},
            )
            self.assertFalse((trial_dir / "template-cow-plus-ksm-result.json").exists())

    def test_arm_order_can_alternate_to_balance_fixed_order_effects(self):
        self.assertEqual(
            [repeat.trial_arm_order(i, True) for i in range(1, 7)],
            ["control-first", "ksm-first", "control-first", "ksm-first", "control-first", "ksm-first"],
        )
        self.assertEqual(
            [repeat.trial_arm_order(i, False) for i in range(1, 4)],
            ["control-first", "control-first", "control-first"],
        )

    def test_content_and_settle_reach_each_pair(self):
        def options(*extra):
            args = repeat.build_parser().parse_args(["--out", "unused", *extra])
            command = repeat.build_pair_command(args, Path("pair"), "control-first")
            return {
                flag: command[command.index(flag) + 1]
                for flag in ("--divergence-content", "--settle-secs")
            }

        self.assertEqual(options(), {"--divergence-content": "random", "--settle-secs": "0"})
        self.assertEqual(
            options("--divergence-content", "shared", "--settle-secs", "30"),
            {"--divergence-content": "shared", "--settle-secs": "30"},
        )

    def test_invalid_content_and_settle_are_rejected_before_output(self):
        with tempfile.TemporaryDirectory() as temporary:
            out = Path(temporary) / "out"
            for option in (("--divergence-content", "zero"), ("--settle-secs", "301"), ("--settle-secs", "-1")):
                for command in ([sys.executable, "-B", str(MODULE)], [str(repeat.RUNNER)]):
                    with self.subTest(option=option, command=command[-1]):
                        result = subprocess.run(
                            [*command, "--out", str(out), *option],
                            capture_output=True, text=True, check=False,
                        )
                        self.assertEqual(result.returncode, 2)
                        self.assertIn(option[0], result.stderr)
                        self.assertFalse(out.exists())

    def test_read_only_preflight_reports_content_and_settle(self):
        result = subprocess.run(
            [str(repeat.RUNNER), "--check-only", "--divergence-content", "shared", "--settle-secs", "30"],
            capture_output=True, text=True, check=True,
        )
        preflight = json.loads(result.stdout)
        self.assertEqual(preflight["divergence_content"], "shared")
        self.assertEqual(preflight["settle_secs"], 30)

    def test_summarizes_median_and_range_for_each_trial(self):
        def comparison(delta, shared):
            return {
                "control": {
                    "baseline_process_pss_kib": 300 + delta,
                    "baseline_process_ksm_kib": 0,
                    "baseline_process_ksm_rmap_items": 0,
                    "baseline_process_ksm_merging_pages": 2,
                    "baseline_process_ksm_profit_bytes": 0,
                    "baseline_process_ksm_mergeable_vms": 0,
                    "clone_pss_kib": {"before": 100, "after": 110 + delta},
                    "ram_mapping_pss_kib": {"before": 80, "after": 90 + delta},
                    "clone_ksm_kib": {"before": 4, "after": 5 + delta},
                    "ram_mapping_ksm_kib": {"before": 2, "after": 3 + delta},
                    "process_ksm_merging_pages": {"before": 1, "after": 2 + delta},
                    "process_ksm_rmap_items": {"before": 11, "after": 12 + delta},
                    "process_ksm_profit_bytes": {"before": -10, "after": -5 + delta},
                    "process_ksm_mergeable_clones": {"before": 1, "after": 2},
                },
                "with_ksm": {
                    "baseline_process_pss_kib": 310 + delta,
                    "baseline_process_ksm_kib": 4,
                    "baseline_process_ksm_rmap_items": 7,
                    "baseline_process_ksm_merging_pages": 4,
                    "baseline_process_ksm_profit_bytes": 4096,
                    "baseline_process_ksm_mergeable_vms": 1,
                    "clone_pss_kib": {"before": 100, "after": 120 + delta},
                    "ram_mapping_pss_kib": {"before": 70, "after": 80 + delta},
                    "clone_ksm_kib": {"before": 6, "after": 8 + delta},
                    "ram_mapping_ksm_kib": {"before": 3, "after": 4 + delta},
                    "process_ksm_merging_pages": {"before": 3, "after": 4 + delta},
                    "process_ksm_rmap_items": {"before": 13, "after": 14 + delta},
                    "process_ksm_profit_bytes": {"before": 6, "after": 7 + delta},
                    "process_ksm_mergeable_clones": {"before": 0, "after": 1},
                    "ksm_counter_deltas": {"pages_shared": shared, "pages_sharing": shared // 2},
                    "ksmd_cpu_ticks_delta": 3,
                },
                "paired_cgroup_memory_differences_bytes": {
                        "baseline": {"current_bytes": 800 + delta, "memory_peak_bytes": 900 + delta, "memory_stat": {"anon": 100 + delta, "file": 400}},
                        "clones_before_divergence": {"current_bytes": 900 + delta, "memory_peak_bytes": 1000 + delta, "memory_stat": {"anon": 150 + delta, "file": 450}},
                        "clones_after_divergence": {"current_bytes": 1000 + delta, "memory_peak_bytes": 1100 + delta, "memory_stat": {"anon": 200 + delta, "file": 500}},
                        "baseline_to_clone_delta": {"current_bytes": 100, "memory_peak_bytes": 100, "memory_stat": {"anon": 50, "file": 50}},
                        "divergence_phase_delta": {"current_bytes": 20 + delta, "memory_peak_bytes": 30 + delta, "memory_stat": {"anon": 10 + delta, "file": 15}},
                },
            }
        summary = repeat.summarize_trials([
            {"arm_order": "control-first", "comparison": comparison(0, 10)},
            {"arm_order": "ksm-first", "comparison": comparison(10, 20)},
            {"arm_order": "control-first", "comparison": comparison(20, 30)},
        ])
        self.assertEqual(summary["control_pss_delta_kib"]["median"], 20)
        self.assertEqual(summary["control_baseline_process_pss_kib"]["median"], 310)
        self.assertEqual(summary["with_ksm_baseline_process_ksm_merging_pages"]["median"], 4)
        self.assertEqual(summary["with_ksm_baseline_process_ksm_rmap_items"]["median"], 7)
        self.assertEqual(summary["with_ksm_baseline_process_ksm_mergeable_vms"]["median"], 1)
        self.assertEqual(summary["control_pss_delta_kib"]["min"], 10)
        self.assertEqual(summary["control_pss_delta_kib"]["max"], 30)
        self.assertEqual(summary["ksm_pages_shared_delta"]["median"], 20)
        self.assertEqual(summary["paired_after_pss_reduction_kib"]["per_trial"], [-10.0, -10.0, -10.0])
        self.assertEqual(summary["control_process_ksm_kib_after"]["median"], 15)
        self.assertEqual(summary["with_ksm_ram_mapping_ksm_kib_after"]["per_trial"], [4.0, 14.0, 24.0])
        self.assertEqual(summary["control_process_ksm_merging_pages_after"]["median"], 12)
        self.assertEqual(summary["with_ksm_process_ksm_rmap_items_after"]["median"], 24)
        self.assertEqual(summary["with_ksm_process_ksm_profit_bytes_after"]["median"], 17)
        self.assertEqual(summary["with_ksm_process_ksm_mergeable_clones_after"]["median"], 1)
        self.assertEqual(summary["paired_baseline_cgroup_current_bytes"]["median"], 810)
        self.assertEqual(summary["paired_baseline_cgroup_peak_bytes"]["median"], 910)
        self.assertEqual(summary["paired_clones_after_cgroup_current_bytes"]["median"], 1010)
        self.assertEqual(summary["paired_clones_after_cgroup_peak_bytes"]["median"], 1110)
        self.assertEqual(summary["paired_cgroup_baseline_to_clone_current_delta_bytes"]["median"], 100)
        self.assertEqual(summary["paired_cgroup_divergence_current_delta_bytes"]["median"], 30)
        self.assertEqual(summary["paired_cgroup_divergence_peak_delta_bytes"]["median"], 40)
        self.assertEqual(summary["paired_cgroup_divergence_anon_delta_bytes"]["median"], 20)
        self.assertEqual(summary["paired_cgroup_divergence_file_delta_bytes"]["median"], 15)
        self.assertIsNone(summary["paired_cgroup_divergence_kernel_delta_bytes"]["median"])
        by_order = repeat.summarize_by_arm_order([
            {"arm_order": "control-first", "comparison": comparison(0, 10)},
            {"arm_order": "ksm-first", "comparison": comparison(10, 20)},
            {"arm_order": "control-first", "comparison": comparison(20, 30)},
        ])
        self.assertEqual(by_order["control-first"]["control_pss_delta_kib"]["median"], 20)
        self.assertEqual(by_order["ksm-first"]["control_pss_delta_kib"]["median"], 20)

    def test_empty_trial_set_keeps_statistics_unknown(self):
        summary = repeat.summarize_trials([])
        self.assertIsNone(summary["ksm_pss_delta_kib"]["median"])
        self.assertEqual(summary["ksm_pss_delta_kib"]["known_count"], 0)
        self.assertIsNone(summary["with_ksm_process_ksm_kib_after"]["median"])
        self.assertIsNone(summary["paired_cgroup_divergence_current_delta_bytes"]["median"])
        self.assertIsNone(summary["with_ksm_process_ksm_merging_pages_after"]["median"])
        self.assertIsNone(summary["with_ksm_process_ksm_rmap_items_after"]["median"])
        self.assertIsNone(summary["with_ksm_process_ksm_mergeable_clones_after"]["median"])

    def test_older_comparisons_without_process_ksm_fields_remain_unknown(self):
        comparison = {
            "control": {
                "clone_pss_kib": {"before": 100, "after": 110},
                "ram_mapping_pss_kib": {"before": 50, "after": 60},
            },
            "with_ksm": {
                "clone_pss_kib": {"before": 100, "after": 105},
                "ram_mapping_pss_kib": {"before": 50, "after": 55},
                "ksm_counter_deltas": {"pages_shared": 0, "pages_sharing": 0},
                "ksmd_cpu_ticks_delta": 0,
            },
        }
        summary = repeat.summarize_trials([{"comparison": comparison}])
        self.assertIsNone(summary["control_process_ksm_rmap_items_after"]["median"])
        self.assertEqual(summary["control_process_ksm_rmap_items_after"]["known_count"], 0)

if __name__ == "__main__":
    unittest.main()
