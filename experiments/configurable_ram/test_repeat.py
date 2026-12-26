import argparse
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from experiments.configurable_ram.repeat import (
    aggregate_runs,
    build_command,
    divergence_percent,
    main,
    parse_mem_available_kib,
    required_mem_available_kib,
    required_probe_disk_free_bytes,
    summarize_result,
)


class RepeatRunnerTests(unittest.TestCase):
    def test_aggregates_only_successful_run_metrics(self):
        aggregate = aggregate_runs(
            [
                {"status": "passed", "measurements": {"baseline_pss_kib": 100}},
                {"status": "passed", "measurements": {"baseline_pss_kib": 200}},
                {"status": "failed", "measurements": {"baseline_pss_kib": 999}},
            ]
        )
        self.assertEqual(aggregate["successful_run_count"], 2)
        self.assertEqual(
            aggregate["metrics"]["baseline_pss_kib"],
            {"count": 2, "min": 100, "median": 150.0, "max": 200},
        )

    def test_preflight_mirrors_floor_scale_and_vcpu_allowance(self):
        self.assertEqual(required_mem_available_kib(2, 1, 128), 2 * 1024 * 1024)
        self.assertEqual(required_mem_available_kib(16, 1, 128), 3_342_336)
        self.assertEqual(required_mem_available_kib(32, 1, 128), 6_160_384)
        self.assertEqual(required_mem_available_kib(2, 2, 128), 2 * 1024 * 1024)

    def test_disk_budget_scales_per_vm_and_ram(self):
        self.assertEqual(required_probe_disk_free_bytes(16, 128), 1_476_395_008)

    def test_parses_available_memory_and_rejects_missing_values(self):
        self.assertEqual(
            parse_mem_available_kib("MemTotal: 8000 kB\nMemAvailable: 4321 kB\n"), 4321
        )
        with self.assertRaises(ValueError):
            parse_mem_available_kib("MemTotal: 8000 kB\n")

    def test_builds_direct_probe_command_with_requested_options(self):
        command = build_command(
            binary=Path("densevm"),
            guest=Path("guest"),
            out=Path("run-01"),
            count=8,
            vcpus=2,
            ram_mib=512,
            skip_guest_oom=True,
            divergence_percent=25,
        )
        self.assertEqual(command[1], "probe")
        self.assertIn("--count", command)
        self.assertIn("--vcpus", command)
        self.assertIn("--ram-mib", command)
        self.assertEqual(command[command.index("--divergence-percent") + 1], "25")
        self.assertIn("--skip-guest-oom", command)

    def test_uses_synthetic_guest_when_no_fixture_is_supplied(self):
        command = build_command(
            binary=Path("densevm"),
            guest=None,
            out=Path("run"),
            count=8,
            vcpus=1,
            ram_mib=256,
            skip_guest_oom=True,
            divergence_percent=100,
        )
        self.assertNotIn("--guest", command)
        self.assertEqual(command[command.index("--divergence-percent") + 1], "100")

    def test_validates_divergence_percentage_range(self):
        self.assertEqual(divergence_percent("0"), 0)
        self.assertEqual(divergence_percent("100"), 100)
        with self.assertRaisesRegex(argparse.ArgumentTypeError, "from 0 through 100"):
            divergence_percent("101")

    def test_summarizes_aggregate_metrics_without_guest_identity_values(self):
        result = {
            "guest_ram_mib": 128,
            "clones": {"count": 2, "time_to_count_resumed_ms": 2000},
            "baseline": {
                "time_to_count_ready_ms": 3000,
                "vms": [
                    {"memory": {"pss_kib": 100}, "disk_allocated_bytes": 1000},
                    {"memory": {"pss_kib": 120}, "disk_allocated_bytes": 1100},
                ],
            },
            "snapshots": {
                "before_divergence": {
                    "clones": [
                        {
                            "memory": {"pss_kib": 50},
                            "ram_mapping": {"private_dirty_kib": 10},
                        },
                        {
                            "memory": {"pss_kib": 55},
                            "ram_mapping": {"private_dirty_kib": 12},
                        },
                    ]
                },
                "after_divergence": {
                    "clones": [
                        {
                            "memory": {"pss_kib": 82},
                            "ram_mapping": {"private_dirty_kib": 42},
                        },
                        {
                            "memory": {"pss_kib": 55},
                            "ram_mapping": {"private_dirty_kib": 12},
                        },
                    ]
                },
            },
            "template": {"memory_file_resident_bytes": 4096},
            "disk_storage": {"total_clone_overlay_allocated_bytes": 2000},
            "identity_unique": True,
            "mac_unique": True,
            "dhcp_identity": {"status": "VERIFIED"},
            "ssh_host_keys": {"unique": True},
            "vmgenid_guest_reaction": {"status": "VERIFIED"},
            "ram_isolation": True,
            "disk_isolation": True,
            "template_ram_unchanged": True,
            "b_survives_a_kill": True,
        }
        summary = summarize_result(result)
        self.assertEqual(summary["baseline_pss_kib"], 220)
        self.assertEqual(summary["clone_pss_before_kib"], 105)
        self.assertEqual(summary["clone_pss_after_kib"], 137)
        self.assertEqual(summary["clone_ram_private_dirty_after_kib"], 54)
        self.assertNotIn("identity_responses", summary)
        self.assertTrue(summary["checks"]["sibling_survival"])

    def test_runner_does_not_pass_when_densevm_omits_result_json(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            guest = root / "guest"
            guest.mkdir()
            binary = root / "densevm"
            binary.write_text("placeholder", encoding="utf-8")
            binary.chmod(0o755)
            output = root / "output"
            argv = [
                "--guest",
                str(guest),
                "--binary",
                str(binary),
                "--count",
                "2",
                "--ram-mib",
                "128",
                "--repeats",
                "1",
                "--out",
                str(output),
            ]
            completed = subprocess.CompletedProcess([str(binary)], 0)
            with (
                patch(
                    "experiments.configurable_ram.repeat.parse_mem_available_kib",
                    return_value=9_000_000,
                ),
                patch(
                    "experiments.configurable_ram.repeat.subprocess.run",
                    return_value=completed,
                ),
            ):
                self.assertEqual(main(argv), 1)
            summary = json.loads((output / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["runs"][0]["status"], "missing-result")

    def test_runner_blocks_without_starting_densevm_below_memory_gate(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            guest = root / "guest"
            guest.mkdir()
            binary = root / "densevm"
            binary.write_text("placeholder", encoding="utf-8")
            binary.chmod(0o755)
            output = root / "output"
            argv = [
                "--guest",
                str(guest),
                "--binary",
                str(binary),
                "--count",
                "32",
                "--ram-mib",
                "128",
                "--repeats",
                "1",
                "--out",
                str(output),
            ]
            with (
                patch(
                    "experiments.configurable_ram.repeat.parse_mem_available_kib",
                    return_value=5_000_000,
                ),
                patch("experiments.configurable_ram.repeat.subprocess.run") as run,
            ):
                self.assertEqual(main(argv), 2)
            run.assert_not_called()
            summary = json.loads((output / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["runs"][0]["status"], "blocked-memory-preflight")

    def test_runner_blocks_without_starting_densevm_below_disk_gate(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            guest = root / "guest"
            guest.mkdir()
            binary = root / "densevm"
            binary.write_text("placeholder", encoding="utf-8")
            binary.chmod(0o755)
            output = root / "output"
            argv = [
                "--guest",
                str(guest),
                "--binary",
                str(binary),
                "--count",
                "2",
                "--ram-mib",
                "128",
                "--repeats",
                "1",
                "--out",
                str(output),
            ]
            with (
                patch(
                    "experiments.configurable_ram.repeat.parse_mem_available_kib",
                    return_value=9_000_000,
                ),
                patch(
                    "experiments.configurable_ram.repeat.shutil.disk_usage",
                    return_value=SimpleNamespace(free=1),
                ),
                patch("experiments.configurable_ram.repeat.subprocess.run") as run,
            ):
                self.assertEqual(main(argv), 2)
            run.assert_not_called()
            summary = json.loads((output / "summary.json").read_text(encoding="utf-8"))
            self.assertEqual(summary["runs"][0]["status"], "blocked-disk-preflight")

    def test_runner_can_discard_only_large_artifacts_after_a_successful_result(self):
        result = {
            "effective_ram_divergence_percent": 50,
            "ram_divergence_bytes": 16 * 1024 * 1024,
            "clones": {"count": 2, "time_to_count_resumed_ms": 500},
            "baseline": {
                "time_to_count_ready_ms": 800,
                "vms": [{"memory": {"pss_kib": 100}}, {"memory": {"pss_kib": 100}}],
            },
            "snapshots": {
                "before_divergence": {
                    "clones": [
                        {"memory": {"pss_kib": 50}, "ram_mapping": {"private_dirty_kib": 10}},
                        {"memory": {"pss_kib": 50}, "ram_mapping": {"private_dirty_kib": 10}},
                    ]
                },
                "after_divergence": {
                    "clones": [
                        {"memory": {"pss_kib": 80}, "ram_mapping": {"private_dirty_kib": 40}},
                        {"memory": {"pss_kib": 50}, "ram_mapping": {"private_dirty_kib": 10}},
                    ]
                },
            },
        }
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            guest = root / "guest"
            guest.mkdir()
            binary = root / "densevm"
            binary.write_text("placeholder", encoding="utf-8")
            binary.chmod(0o755)
            output = root / "output"
            argv = [
                "--guest", str(guest), "--binary", str(binary), "--count", "2",
                "--ram-mib", "128", "--repeats", "1", "--divergence-percent", "50",
                "--discard-run-artifacts", "--out", str(output),
            ]

            def fake_run(command, **_kwargs):
                run_dir = Path(command[command.index("--out") + 1])
                run_dir.mkdir()
                (run_dir / "result.json").write_text(json.dumps(result), encoding="utf-8")
                (run_dir / "memory.img").write_bytes(b"large")
                (run_dir / "machine-state").write_bytes(b"state")
                return subprocess.CompletedProcess(command, 0)

            with (
                patch(
                    "experiments.configurable_ram.repeat.parse_mem_available_kib",
                    return_value=9_000_000,
                ),
                patch("experiments.configurable_ram.repeat.subprocess.run", side_effect=fake_run),
            ):
                self.assertEqual(main(argv), 0)

            run_dir = output / "repeat-01"
            self.assertEqual([path.name for path in run_dir.iterdir()], ["result.json"])
            summary = json.loads((output / "summary.json").read_text(encoding="utf-8"))
            run = summary["runs"][0]
            self.assertEqual(run["status"], "passed")
            self.assertTrue(run["artifacts_discarded"])
            self.assertEqual(run["measurements"]["divergence_percent"], 50)
            self.assertEqual(run["measurements"]["clone_pss_delta_kib"], 30)
            self.assertEqual(
                summary["aggregate"]["metrics"]["clone_ram_private_dirty_delta_kib"]["median"],
                30,
            )


if __name__ == "__main__":
    unittest.main()
