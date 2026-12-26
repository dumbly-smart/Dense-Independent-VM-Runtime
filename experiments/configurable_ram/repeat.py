#!/usr/bin/env python3
"""Run bounded, sequential repetitions of one DenseVM RAM configuration."""

from __future__ import annotations

import argparse
import json
import os
import shlex
import shutil
import statistics
import subprocess
import sys
from pathlib import Path
from typing import Any

QEMU_VM_OVERHEAD_MIB = 44
PROBE_MEMORY_RESERVE_MIB = 512
MIN_PROBE_MEM_AVAILABLE_KIB = 2 * 1024 * 1024
PROBE_DISK_PER_VM_RESERVE_MIB = 64
PROBE_DISK_FIXED_RESERVE_MIB = 256


def required_mem_available_kib(count: int, vcpus: int, ram_mib: int) -> int:
    """Mirror densevm probe's conservative host-memory preflight."""
    vcpu_overhead_mib = 2 * count * max(vcpus - 1, 0) * 64
    estimated_mib = (
        count * (ram_mib + QEMU_VM_OVERHEAD_MIB)
        + vcpu_overhead_mib
        + PROBE_MEMORY_RESERVE_MIB
    )
    return max(estimated_mib * 1024, MIN_PROBE_MEM_AVAILABLE_KIB)


def required_probe_disk_free_bytes(count: int, ram_mib: int) -> int:
    """Budget space for per-VM disks, template RAM, and fixed experiment files."""
    return (
        (count * PROBE_DISK_PER_VM_RESERVE_MIB + ram_mib + PROBE_DISK_FIXED_RESERVE_MIB)
        * 1024
        * 1024
    )


def parse_mem_available_kib(meminfo: str) -> int:
    for line in meminfo.splitlines():
        if line.startswith("MemAvailable:"):
            fields = line.split()
            if len(fields) >= 2 and fields[1].isdigit():
                return int(fields[1])
            break
    raise ValueError("MemAvailable is missing or malformed")


def build_command(
    binary: Path,
    guest: Path | None,
    out: Path,
    count: int,
    vcpus: int,
    ram_mib: int,
    skip_guest_oom: bool,
    divergence_percent: int = 0,
) -> list[str]:
    command = [str(binary), "probe"]
    if guest is not None:
        command.extend(["--guest", str(guest)])
    command.extend([
        "--count",
        str(count),
        "--vcpus",
        str(vcpus),
        "--ram-mib",
        str(ram_mib),
        "--divergence-percent",
        str(divergence_percent),
        "--out",
        str(out),
    ])
    if skip_guest_oom:
        command.append("--skip-guest-oom")
    return command


def summarize_result(result: dict[str, Any]) -> dict[str, Any]:
    """Keep aggregate measurements and verification flags, not guest IDs."""
    baseline = result.get("baseline", {})
    snapshots = result.get("snapshots", {})
    before = snapshots.get("before_divergence", {}).get("clones", [])
    after = snapshots.get("after_divergence", {}).get("clones", [])
    baseline_vms = baseline.get("vms", [])
    template = result.get("template", {})
    disk_storage = result.get("disk_storage", {})

    def total(items: list[dict[str, Any]], *path: str) -> int | None:
        values: list[int] = []
        for item in items:
            current: Any = item
            for key in path:
                if not isinstance(current, dict):
                    return None
                current = current.get(key)
            if not isinstance(current, int):
                return None
            values.append(current)
        return sum(values) if values else None

    return {
        "count": result.get("clones", {}).get("count"),
        "ram_mib": result.get("guest_ram_mib"),
        "baseline_ready_ms": baseline.get("time_to_count_ready_ms"),
        "baseline_pss_kib": total(baseline_vms, "memory", "pss_kib"),
        "clone_resume_ms": result.get("clones", {}).get("time_to_count_resumed_ms"),
        "clone_pss_before_kib": total(before, "memory", "pss_kib"),
        "clone_pss_after_kib": total(after, "memory", "pss_kib"),
        "clone_pss_delta_kib": (
            total(after, "memory", "pss_kib") - total(before, "memory", "pss_kib")
            if total(after, "memory", "pss_kib") is not None
            and total(before, "memory", "pss_kib") is not None
            else None
        ),
        "clone_ram_private_dirty_before_kib": total(
            before, "ram_mapping", "private_dirty_kib"
        ),
        "clone_ram_private_dirty_after_kib": total(
            after, "ram_mapping", "private_dirty_kib"
        ),
        "clone_ram_private_dirty_delta_kib": (
            total(after, "ram_mapping", "private_dirty_kib")
            - total(before, "ram_mapping", "private_dirty_kib")
            if total(after, "ram_mapping", "private_dirty_kib") is not None
            and total(before, "ram_mapping", "private_dirty_kib") is not None
            else None
        ),
        "template_ram_resident_kib": (
            template.get("memory_file_resident_bytes", 0) // 1024
            if isinstance(template.get("memory_file_resident_bytes"), int)
            else None
        ),
        "baseline_disk_bytes": total(baseline_vms, "disk_allocated_bytes"),
        "clone_overlay_bytes": disk_storage.get("total_clone_overlay_allocated_bytes"),
        "checks": {
            "identity_unique": result.get("identity_unique"),
            "mac_unique": result.get("mac_unique"),
            "dhcp": result.get("dhcp_identity", {}).get("status"),
            "ssh_host_keys_unique": result.get("ssh_host_keys", {}).get("unique"),
            "vmgenid_reaction": result.get("vmgenid_guest_reaction", {}).get("status"),
            "ram_isolation": result.get("ram_isolation"),
            "disk_isolation": result.get("disk_isolation"),
            "template_unchanged": result.get("template_ram_unchanged"),
            "sibling_survival": result.get("b_survives_a_kill"),
        },
        "divergence_percent": result.get("effective_ram_divergence_percent"),
        "divergence_bytes": result.get("ram_divergence_bytes"),
    }


def discard_large_run_artifacts(run_dir: Path) -> None:
    """Keep result.json and remove only sibling files created by this run."""
    for child in run_dir.iterdir():
        if child.name == "result.json":
            continue
        if child.is_dir() and not child.is_symlink():
            shutil.rmtree(child)
        else:
            child.unlink()


def write_summary(path: Path, summary: dict[str, Any]) -> None:
    summary["aggregate"] = aggregate_runs(summary.get("runs", []))
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    temporary.replace(path)


def aggregate_runs(runs: list[dict[str, Any]]) -> dict[str, Any]:
    successful = [
        run.get("measurements", {})
        for run in runs
        if run.get("status") == "passed" and isinstance(run.get("measurements"), dict)
    ]
    metric_names = (
        "baseline_ready_ms",
        "baseline_pss_kib",
        "clone_resume_ms",
        "clone_pss_before_kib",
        "clone_pss_after_kib",
        "clone_pss_delta_kib",
        "clone_ram_private_dirty_before_kib",
        "clone_ram_private_dirty_after_kib",
        "clone_ram_private_dirty_delta_kib",
        "template_ram_resident_kib",
        "baseline_disk_bytes",
        "clone_overlay_bytes",
    )
    metrics: dict[str, Any] = {}
    for name in metric_names:
        values = [
            sample[name] for sample in successful if isinstance(sample.get(name), int)
        ]
        if values:
            metrics[name] = {
                "count": len(values),
                "min": min(values),
                "median": statistics.median(values),
                "max": max(values),
            }
    return {"successful_run_count": len(successful), "metrics": metrics}


def positive_int(value: str) -> int:
    try:
        parsed = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("must be an integer") from error
    if parsed <= 0:
        raise argparse.ArgumentTypeError("must be positive")
    return parsed


def divergence_percent(value: str) -> int:
    try:
        parsed = int(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError("must be an integer from 0 through 100") from error
    if not 0 <= parsed <= 100:
        raise argparse.ArgumentTypeError("must be from 0 through 100")
    return parsed


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--guest", type=Path, help="prepared guest fixture; omit to use DenseVM's synthetic guest"
    )
    parser.add_argument(
        "--out", type=Path, required=True, help="new directory for all run records"
    )
    parser.add_argument("--binary", type=Path, default=Path("target/debug/densevm"))
    parser.add_argument("--count", type=positive_int, default=2)
    parser.add_argument("--vcpus", type=positive_int, default=1)
    parser.add_argument("--ram-mib", type=positive_int, required=True)
    parser.add_argument("--repeats", type=positive_int, default=3)
    parser.add_argument("--divergence-percent", type=divergence_percent, default=0)
    parser.add_argument("--skip-guest-oom", action="store_true")
    parser.add_argument(
        "--discard-run-artifacts",
        action="store_true",
        help="after a successful run, retain result.json and the runner log but remove VM RAM/disk artifacts",
    )
    args = parser.parse_args(argv)

    if not 2 <= args.count <= 32:
        parser.error("--count must be from 2 through 32")
    if not 1 <= args.vcpus <= 4:
        parser.error("--vcpus must be from 1 through 4")
    if not 64 <= args.ram_mib <= 8192 or args.ram_mib % 64:
        parser.error("--ram-mib must be a multiple of 64 from 64 through 8192")
    if not 1 <= args.repeats <= 32:
        parser.error("--repeats must be from 1 through 32")
    if not args.binary.is_file() or not os.access(args.binary, os.X_OK):
        parser.error(f"DenseVM binary is not executable: {args.binary}")
    if args.guest is not None and not args.guest.is_dir():
        parser.error(f"guest fixture is not a directory: {args.guest}")

    out = args.out.resolve()
    try:
        out.mkdir(parents=True, exist_ok=False, mode=0o700)
    except FileExistsError:
        parser.error(f"output directory already exists: {out}")

    required = required_mem_available_kib(args.count, args.vcpus, args.ram_mib)
    required_disk = required_probe_disk_free_bytes(args.count, args.ram_mib)
    summary: dict[str, Any] = {
        "experiment": "configurable-ram-repeat",
        "count": args.count,
        "vcpus": args.vcpus,
        "ram_mib": args.ram_mib,
        "divergence_percent": args.divergence_percent,
        "discard_run_artifacts": args.discard_run_artifacts,
        "required_mem_available_kib": required,
        "required_disk_free_bytes_per_run": required_disk,
        "guest": str(args.guest.resolve()) if args.guest is not None else None,
        "binary": str(args.binary.resolve()),
        "runs": [],
    }
    summary_path = out / "summary.json"

    for index in range(1, args.repeats + 1):
        available = parse_mem_available_kib(
            Path("/proc/meminfo").read_text(encoding="utf-8")
        )
        run: dict[str, Any] = {
            "index": index,
            "mem_available_kib_before": available,
            "required_mem_available_kib": required,
        }
        summary["runs"].append(run)
        if available < required:
            run["status"] = "blocked-memory-preflight"
            run["reason"] = f"need {required} KiB MemAvailable, found {available} KiB"
            write_summary(summary_path, summary)
            print(run["reason"], file=sys.stderr)
            return 2

        disk_free = shutil.disk_usage(out).free
        run["disk_free_bytes_before"] = disk_free
        run["required_disk_free_bytes"] = required_disk
        if disk_free < required_disk:
            run["status"] = "blocked-disk-preflight"
            run["reason"] = (
                f"need {required_disk} bytes free disk space, found {disk_free}"
            )
            write_summary(summary_path, summary)
            print(run["reason"], file=sys.stderr)
            return 2

        run_dir = out / f"repeat-{index:02d}"
        command = build_command(
            args.binary.resolve(),
            args.guest.resolve() if args.guest is not None else None,
            run_dir,
            args.count,
            args.vcpus,
            args.ram_mib,
            args.skip_guest_oom,
            args.divergence_percent,
        )
        log_path = out / f"repeat-{index:02d}.log"
        run["command"] = command
        run["log"] = log_path.name
        run["status"] = "running"
        write_summary(summary_path, summary)
        with log_path.open("w", encoding="utf-8") as log:
            log.write(f"$ {shlex.join(command)}\n")
            log.flush()
            try:
                completed = subprocess.run(
                    command, stdout=log, stderr=subprocess.STDOUT, check=False
                )
            except OSError as error:
                run["status"] = "launch-error"
                run["reason"] = str(error)
                write_summary(summary_path, summary)
                print(
                    f"repeat {index}/{args.repeats}: launch-error: {error}",
                    file=sys.stderr,
                )
                return 1
        run["return_code"] = completed.returncode
        run["status"] = "passed" if completed.returncode == 0 else "failed"
        result_path = run_dir / "result.json"
        if result_path.is_file():
            run["result"] = str(result_path.relative_to(out))
            try:
                result = json.loads(result_path.read_text(encoding="utf-8"))
                run["measurements"] = summarize_result(result)
            except (OSError, json.JSONDecodeError) as error:
                run["result_error"] = str(error)
                run["status"] = "invalid-result"
        elif completed.returncode == 0:
            run["status"] = "missing-result"
            run["reason"] = "DenseVM exited successfully without writing result.json"
        write_summary(summary_path, summary)
        if run["status"] == "passed" and args.discard_run_artifacts:
            discard_large_run_artifacts(run_dir)
            run["artifacts_discarded"] = True
            write_summary(summary_path, summary)
        print(f"repeat {index}/{args.repeats}: {run['status']} ({log_path})")
        if completed.returncode != 0 or run["status"] != "passed":
            return completed.returncode or 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
