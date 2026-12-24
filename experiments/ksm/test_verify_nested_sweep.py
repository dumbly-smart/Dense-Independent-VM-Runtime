import hashlib
import json
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("verify_nested_sweep.py")
SUMMARIZER = Path(__file__).with_name("summarize.py")
sys.path.insert(0, str(SCRIPT.parent))
from verify_nested_sweep import verify_sweep

PILOT_SHA256 = "925ee9242f81acc464bb4dcd7bb70cf05b5113d1c8ddf61a00b2e0289a8e83ce"


def sample_probe(ksm_run: int, divergence_pages: int) -> dict:
    return {
        "experiment": "two-clone-cow-probe",
        "ksm_run": ksm_run,
        "qemu_version": "QEMU emulator version 11.0.5",
        "kernel_version": "6.18.68-1-lts",
        "guest": {"kind": "synthetic-initramfs"},
        "host": {
            "kernel_version": "6.18.68-1-lts",
            "page_size_bytes": 4096,
            "kvm": {"accessible": True},
        },
        "guest_ram_mib": 256,
        "ram_divergence_pages": divergence_pages,
        "divergence_region_bytes": 32 * 1024 * 1024,
        "divergence_scope": "clone A only",
        "clones": {"count": 2},
        "template": {
            "memory_file_bytes": 256 * 1024 * 1024,
            "memory_file_allocated_bytes": 128 * 1024 * 1024,
            "memory_file_resident_bytes": 128 * 1024 * 1024,
        },
        "snapshots": {
            "before_divergence": {
                "clones": [
                    {"memory": {"pss_kib": 100}, "ram_mapping": {"pss_kib": 40}},
                    {"memory": {"pss_kib": 200}, "ram_mapping": {"pss_kib": 60}},
                ]
            },
            "after_divergence": {
                "clones": [
                    {"memory": {"pss_kib": 120}, "ram_mapping": {"pss_kib": 60}},
                    {"memory": {"pss_kib": 220}, "ram_mapping": {"pss_kib": 80}},
                ]
            },
        },
        "ksm_telemetry": {
            "scope": "host-global counters; other KSM workloads may affect deltas",
            "counters_before": {
                "pages_shared": 0,
                "pages_sharing": 0,
                "pages_unshared": 0,
                "pages_volatile": 0,
                "full_scans": 0,
                "run": ksm_run,
            },
            "counters_after": {
                "pages_shared": 1,
                "pages_sharing": 2,
                "pages_unshared": 0,
                "pages_volatile": 0,
                "full_scans": 1,
                "run": ksm_run,
            },
            "ksmd_cpu_ticks_delta": 1,
        },
        "divergence_all_verified": True,
        "template_ram_unchanged": True,
        "surviving_clones_verified": True,
        "backing_verified": True,
        "ram_isolation": True,
        "disk_isolation": True,
        "full_disk_isolation": True,
    }


def make_fixture(root: Path, *, actual_pages: int = 8192) -> Path:
    run_dir = root / "attempts" / "attempt-001-pct-100"
    pair_dir = run_dir / "artifacts" / "paired"
    pair_dir.mkdir(parents=True)
    context = {
        "kind": "nested-kvm-guest-only",
        "kernel": "6.18.68-1-lts",
        "qemu": "QEMU emulator version 11.0.5",
        "densevm_sha256": PILOT_SHA256,
        "runner_exit_code": 0,
        "attempt_id": "001",
        "divergence_percent": 100,
        "guest_ksm_before": {"run": 0, "pages_to_scan": 100, "sleep_millisecs": 20},
        "guest_ksm_after": {"run": 0, "pages_to_scan": 100, "sleep_millisecs": 20},
        "guest_run_restored": True,
    }
    status = {
        "status": "complete",
        "ksm_run_before": 0,
        "ksm_run_after_control": 0,
        "ksm_run_after_ksm": 0,
        "ksm_run_after_exit": 0,
        "restored_to_initial": True,
        "clone_count": 2,
        "divergence_percent": 100,
    }
    preflight = {"status": "ready", "ksm_run_before": 0}
    control = sample_probe(0, actual_pages)
    with_ksm = sample_probe(1, actual_pages)
    files = {
        run_dir / "artifacts" / "context.json": context,
        run_dir / "artifacts" / "guest-ksm-before.json": context["guest_ksm_before"],
        pair_dir / "preflight.json": preflight,
        pair_dir / "run-status.json": status,
        pair_dir / "template-cow" / "result.json": control,
        pair_dir / "template-cow-plus-ksm" / "result.json": with_ksm,
    }
    for path, value in files.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(value, indent=2) + "\n")
    summary_path = pair_dir / "comparison.json"
    subprocess.run(
        [
            sys.executable,
            str(SUMMARIZER),
            str(pair_dir / "template-cow" / "result.json"),
            str(pair_dir / "template-cow-plus-ksm" / "result.json"),
            str(summary_path),
        ],
        check=True,
        capture_output=True,
        text=True,
    )
    host_run = {
        "status": "guest-paired-probe-completed",
        "outer_completed_marker": True,
        "outer_exit_code": 0,
        "host_ksm_run_before": "0",
        "host_ksm_run_after": "0",
        "pilot_wrote_host_ksm": False,
        "elapsed_seconds": 10.0,
    }
    (run_dir / "host-run.json").write_text(json.dumps(host_run, indent=2) + "\n")
    archive = run_dir / "guest-artifacts.tar.gz"
    archive_paths = [
        run_dir / "artifacts" / "context.json",
        run_dir / "artifacts" / "guest-ksm-before.json",
        pair_dir / "preflight.json",
        pair_dir / "run-status.json",
        pair_dir / "comparison.json",
        pair_dir / "template-cow" / "result.json",
        pair_dir / "template-cow-plus-ksm" / "result.json",
    ]
    with tarfile.open(archive, "w:gz") as tar:
        for path in archive_paths:
            tar.add(path, arcname=path.relative_to(run_dir / "artifacts"))
    manifest = {
        str(path.relative_to(run_dir)): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in [*archive_paths, archive, run_dir / "host-run.json"]
    }
    (run_dir / "sha256.json").write_text(json.dumps(manifest, indent=2) + "\n")
    comparison = json.loads(summary_path.read_text())
    entry = {
        "divergence_percent": 100,
        "attempt_id": "001",
        "status": "complete",
        "divergence_pages": 8192,
        "divergence_region_bytes": 32 * 1024 * 1024,
        "guest_ram_mib": 256,
        "clone_count": 2,
        "elapsed_seconds": 10.0,
        "artifact_dir": "attempts/attempt-001-pct-100",
        "host_ksm_run_before": 0,
        "host_ksm_run_after": 0,
        "qemu": "QEMU emulator version 11.0.5",
        "kernel": "6.18.68-1-lts",
        "control_clone_pss_kib": comparison["control"]["clone_pss_kib"],
        "ksm_clone_pss_kib": comparison["with_ksm"]["clone_pss_kib"],
        "control_ram_pss_kib": comparison["control"]["ram_mapping_pss_kib"],
        "ksm_ram_pss_kib": comparison["with_ksm"]["ram_mapping_pss_kib"],
        "control_ksm_counter_deltas": comparison["control"]["ksm_counter_deltas"],
        "ksm_counter_deltas": comparison["with_ksm"]["ksm_counter_deltas"],
        "control_ksmd_cpu_ticks_delta": comparison["control"]["ksmd_cpu_ticks_delta"],
        "ksmd_cpu_ticks_delta": comparison["with_ksm"]["ksmd_cpu_ticks_delta"],
        "control_run": 0,
        "ksm_run": 1,
        "guest_ksm_restored": True,
        "host_ksm_unchanged": True,
        "control_ksm_full_scans_delta": 1,
        "ksm_full_scans_delta": 1,
        "guest_ksm_before": {"run": 0, "pages_to_scan": 100, "sleep_millisecs": 20},
        "guest_ksm_after": {"run": 0, "pages_to_scan": 100, "sleep_millisecs": 20},
    }
    index = {
        "status": "completed",
        "pilot_binary_sha256": PILOT_SHA256,
        "inner_qemu": "QEMU emulator version 11.0.5",
        "accepted_runs": [entry],
        "failed_or_missing_attempts": [],
        "non_primary_attempts": [],
    }
    (root / "index.json").write_text(json.dumps(index, indent=2) + "\n")
    return run_dir


class NestedSweepVerifierTests(unittest.TestCase):
    def test_accepts_consistent_sweep_fixture(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            make_fixture(root)
            report = verify_sweep(root, required_percentages=(100,))
            self.assertEqual(
                report["status"], "valid-with-preserved-nonaccepted-attempts"
            )

    def test_rejects_stale_zero_percent_pair_claimed_as_full_divergence(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            make_fixture(root, actual_pages=0)
            report = verify_sweep(root, required_percentages=(100,))
            self.assertEqual(report["status"], "invalid")
            self.assertTrue(
                any("divergence page count" in error for error in report["errors"])
            )

    def test_rejects_truncated_guest_archive_even_with_updated_archive_digest(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            run_dir = make_fixture(root)
            archive = run_dir / "guest-artifacts.tar.gz"
            archive.write_bytes(archive.read_bytes()[:32])
            manifest_path = run_dir / "sha256.json"
            manifest = json.loads(manifest_path.read_text())
            manifest["guest-artifacts.tar.gz"] = hashlib.sha256(
                archive.read_bytes()
            ).hexdigest()
            manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
            report = verify_sweep(root, required_percentages=(100,))
            self.assertEqual(report["status"], "invalid")
            self.assertTrue(
                any(
                    "invalid/truncated guest artifact archive" in error
                    for error in report["errors"]
                )
            )

    def test_rejects_missing_guest_archive(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            run_dir = make_fixture(root)
            (run_dir / "guest-artifacts.tar.gz").unlink()
            report = verify_sweep(root, required_percentages=(100,))
            self.assertEqual(report["status"], "invalid")
            self.assertTrue(
                any(
                    "guest-artifacts.tar.gz is missing" in error
                    for error in report["errors"]
                )
            )


if __name__ == "__main__":
    unittest.main()
