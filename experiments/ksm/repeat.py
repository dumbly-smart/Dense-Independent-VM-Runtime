#!/usr/bin/env python3
"""Run repeated matched native-host KSM pairs and retain compact evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import statistics
import subprocess
import sys
import tempfile
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
RUNNER = ROOT / "experiments" / "ksm" / "run.sh"


def trial_arm_order(index: int, alternate: bool) -> str:
    """Choose a one-based trial's first arm, balancing fixed-order effects."""
    return "ksm-first" if alternate and index % 2 == 0 else "control-first"


def number(value: Any) -> float | None:
    return float(value) if isinstance(value, (int, float)) and not isinstance(value, bool) else None


def metric_after(comparison: dict[str, Any], arm: str, field: str) -> Any:
    values = comparison.get(arm, {}).get(field)
    return values.get("after") if isinstance(values, dict) else None


def metric_value(comparison: dict[str, Any], arm: str, field: str) -> Any:
    return comparison.get(arm, {}).get(field)


def cgroup_metric(comparison: dict[str, Any], section: str, *path: str) -> Any:
    value: Any = comparison.get("paired_cgroup_memory_differences_bytes", {}).get(section)
    for part in path:
        value = value.get(part) if isinstance(value, dict) else None
    return value


def summarize_trials(trials: list[dict[str, Any]]) -> dict[str, Any]:
    fields = {
        "control_pss_delta_kib": lambda c: c["control"]["clone_pss_kib"]["after"] - c["control"]["clone_pss_kib"]["before"],
        "ksm_pss_delta_kib": lambda c: c["with_ksm"]["clone_pss_kib"]["after"] - c["with_ksm"]["clone_pss_kib"]["before"],
        "paired_after_pss_reduction_kib": lambda c: c["control"]["clone_pss_kib"]["after"] - c["with_ksm"]["clone_pss_kib"]["after"],
        "paired_after_ram_mapping_pss_reduction_kib": lambda c: c["control"]["ram_mapping_pss_kib"]["after"] - c["with_ksm"]["ram_mapping_pss_kib"]["after"],
        "control_baseline_process_pss_kib": lambda c: metric_value(c, "control", "baseline_process_pss_kib"),
        "with_ksm_baseline_process_pss_kib": lambda c: metric_value(c, "with_ksm", "baseline_process_pss_kib"),
        "control_baseline_process_ksm_kib": lambda c: metric_value(c, "control", "baseline_process_ksm_kib"),
        "with_ksm_baseline_process_ksm_kib": lambda c: metric_value(c, "with_ksm", "baseline_process_ksm_kib"),
        "control_baseline_process_ksm_rmap_items": lambda c: metric_value(c, "control", "baseline_process_ksm_rmap_items"),
        "with_ksm_baseline_process_ksm_rmap_items": lambda c: metric_value(c, "with_ksm", "baseline_process_ksm_rmap_items"),
        "control_baseline_process_ksm_merging_pages": lambda c: metric_value(c, "control", "baseline_process_ksm_merging_pages"),
        "with_ksm_baseline_process_ksm_merging_pages": lambda c: metric_value(c, "with_ksm", "baseline_process_ksm_merging_pages"),
        "control_baseline_process_ksm_profit_bytes": lambda c: metric_value(c, "control", "baseline_process_ksm_profit_bytes"),
        "with_ksm_baseline_process_ksm_profit_bytes": lambda c: metric_value(c, "with_ksm", "baseline_process_ksm_profit_bytes"),
        "control_baseline_process_ksm_mergeable_vms": lambda c: metric_value(c, "control", "baseline_process_ksm_mergeable_vms"),
        "with_ksm_baseline_process_ksm_mergeable_vms": lambda c: metric_value(c, "with_ksm", "baseline_process_ksm_mergeable_vms"),
        "control_process_ksm_kib_after": lambda c: metric_after(c, "control", "clone_ksm_kib"),
        "with_ksm_process_ksm_kib_after": lambda c: metric_after(c, "with_ksm", "clone_ksm_kib"),
        "control_ram_mapping_ksm_kib_after": lambda c: metric_after(c, "control", "ram_mapping_ksm_kib"),
        "with_ksm_ram_mapping_ksm_kib_after": lambda c: metric_after(c, "with_ksm", "ram_mapping_ksm_kib"),
        "control_process_ksm_merging_pages_after": lambda c: metric_after(c, "control", "process_ksm_merging_pages"),
        "with_ksm_process_ksm_merging_pages_after": lambda c: metric_after(c, "with_ksm", "process_ksm_merging_pages"),
        "control_process_ksm_rmap_items_after": lambda c: metric_after(c, "control", "process_ksm_rmap_items"),
        "with_ksm_process_ksm_rmap_items_after": lambda c: metric_after(c, "with_ksm", "process_ksm_rmap_items"),
        "control_process_ksm_profit_bytes_after": lambda c: metric_after(c, "control", "process_ksm_profit_bytes"),
        "with_ksm_process_ksm_profit_bytes_after": lambda c: metric_after(c, "with_ksm", "process_ksm_profit_bytes"),
        "control_process_ksm_mergeable_clones_after": lambda c: metric_after(c, "control", "process_ksm_mergeable_clones"),
        "with_ksm_process_ksm_mergeable_clones_after": lambda c: metric_after(c, "with_ksm", "process_ksm_mergeable_clones"),
        "ksm_pages_shared_delta": lambda c: c["with_ksm"]["ksm_counter_deltas"]["pages_shared"],
        "ksm_pages_sharing_delta": lambda c: c["with_ksm"]["ksm_counter_deltas"]["pages_sharing"],
        "ksmd_cpu_ticks_delta": lambda c: c["with_ksm"]["ksmd_cpu_ticks_delta"],
        "paired_baseline_cgroup_current_bytes": lambda c: cgroup_metric(c, "baseline", "current_bytes"),
        "paired_clones_before_cgroup_current_bytes": lambda c: cgroup_metric(c, "clones_before_divergence", "current_bytes"),
        "paired_clones_after_cgroup_current_bytes": lambda c: cgroup_metric(c, "clones_after_divergence", "current_bytes"),
        "paired_cgroup_baseline_to_clone_current_delta_bytes": lambda c: cgroup_metric(c, "baseline_to_clone_delta", "current_bytes"),
        "paired_cgroup_divergence_current_delta_bytes": lambda c: cgroup_metric(c, "divergence_phase_delta", "current_bytes"),
        "paired_baseline_cgroup_peak_bytes": lambda c: cgroup_metric(c, "baseline", "memory_peak_bytes"),
        "paired_clones_after_cgroup_peak_bytes": lambda c: cgroup_metric(c, "clones_after_divergence", "memory_peak_bytes"),
        "paired_cgroup_baseline_to_clone_peak_delta_bytes": lambda c: cgroup_metric(c, "baseline_to_clone_delta", "memory_peak_bytes"),
        "paired_cgroup_divergence_peak_delta_bytes": lambda c: cgroup_metric(c, "divergence_phase_delta", "memory_peak_bytes"),
        "paired_cgroup_baseline_to_clone_anon_delta_bytes": lambda c: cgroup_metric(c, "baseline_to_clone_delta", "memory_stat", "anon"),
        "paired_cgroup_baseline_to_clone_file_delta_bytes": lambda c: cgroup_metric(c, "baseline_to_clone_delta", "memory_stat", "file"),
        "paired_cgroup_divergence_anon_delta_bytes": lambda c: cgroup_metric(c, "divergence_phase_delta", "memory_stat", "anon"),
        "paired_cgroup_divergence_file_delta_bytes": lambda c: cgroup_metric(c, "divergence_phase_delta", "memory_stat", "file"),
        "paired_cgroup_divergence_kernel_delta_bytes": lambda c: cgroup_metric(c, "divergence_phase_delta", "memory_stat", "kernel"),
        "paired_cgroup_divergence_pagetables_delta_bytes": lambda c: cgroup_metric(c, "divergence_phase_delta", "memory_stat", "pagetables"),
    }
    summary: dict[str, Any] = {}
    for name, getter in fields.items():
        values = [number(getter(t["comparison"])) for t in trials]
        known = [v for v in values if v is not None]
        summary[name] = {
            "per_trial": values,
            "median": statistics.median(known) if known else None,
            "min": min(known) if known else None,
            "max": max(known) if known else None,
            "known_count": len(known),
        }
    return summary


def summarize_by_arm_order(trials: list[dict[str, Any]]) -> dict[str, Any]:
    orders = sorted({trial.get("arm_order", "unknown") for trial in trials})
    return {
        order: summarize_trials([trial for trial in trials if trial.get("arm_order", "unknown") == order])
        for order in orders
    }


def build_pair_command(args: argparse.Namespace, temp_out: Path, arm_order: str) -> list[str]:
    """Build one run.sh invocation; both arms of the pair share these options."""
    command = [
        str(RUNNER), "--out", str(temp_out), "--count", str(args.count),
        "--divergence-percent", str(args.divergence_percent),
        "--divergence-content", args.divergence_content,
        "--settle-secs", str(args.settle_secs),
    ]
    if args.divergence_all:
        command.append("--divergence-all")
    if args.guest:
        command += ["--guest", str(args.guest.resolve())]
    if args.sudo_ksm:
        command.append("--sudo-ksm")
    if arm_order == "ksm-first":
        command.append("--ksm-first")
    return command


def write_json(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def run_logged(command: list[str], cwd: Path, log_path: Path) -> int:
    """Stream a child transcript to the terminal and keep a per-trial copy."""
    with log_path.open("w") as log:
        process = subprocess.Popen(
            command,
            cwd=cwd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            bufsize=1,
        )
        assert process.stdout is not None
        for line in process.stdout:
            sys.stdout.write(line)
            sys.stdout.flush()
            log.write(line)
            log.flush()
        process.stdout.close()
        return process.wait()


def copy_available_probe_results(temp_out: Path, trial_dir: Path) -> None:
    for arm in ("template-cow", "template-cow-plus-ksm"):
        source = temp_out / arm / "result.json"
        if source.exists():
            shutil.copy2(source, trial_dir / f"{arm}-result.json")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="new evidence directory")
    parser.add_argument("--runs", type=int, default=5, help="number of independent pairs (2..20)")
    parser.add_argument("--count", type=int, default=2, help="clones per pair (2..32)")
    parser.add_argument("--divergence-percent", type=int, default=0)
    parser.add_argument("--divergence-content", choices=("random", "shared"), default="random", help="content written by the divergence step")
    parser.add_argument("--divergence-all", action="store_true", help="write divergence in every clone instead of clone A only")
    parser.add_argument("--settle-secs", type=int, default=0, help="sleep before each clone snapshot (0..300)")
    parser.add_argument("--guest", type=Path)
    parser.add_argument("--sudo-ksm", action="store_true", help="allow run.sh to sudo only for sysfs writes")
    parser.add_argument("--alternate-order", action="store_true", help="alternate control-first and KSM-first across pairs")
    return parser


def main() -> int:
    parser = build_parser()
    args = parser.parse_args()
    out = args.out.resolve()
    if not 2 <= args.runs <= 20:
        parser.error("--runs must be from 2 through 20")
    if not 2 <= args.count <= 32:
        parser.error("--count must be from 2 through 32")
    if not 0 <= args.divergence_percent <= 100:
        parser.error("--divergence-percent must be from 0 through 100")
    if not 0 <= args.settle_secs <= 300:
        parser.error("--settle-secs must be from 0 through 300")
    if out.exists():
        parser.error(f"output path already exists: {out}")
    out.mkdir(parents=True)
    meta = {
        "schema_version": 1,
        "experiment": "repeated-paired-native-ksm",
        "started_utc": datetime.now(UTC).isoformat(),
        "runs_requested": args.runs,
        "clone_count": args.count,
        "divergence_percent": args.divergence_percent,
        "divergence_content": args.divergence_content,
        "divergence_all": args.divergence_all,
        "settle_secs": args.settle_secs,
        "guest": str(args.guest.resolve()) if args.guest else None,
        "sudo_ksm_requested": args.sudo_ksm,
        "arm_order_mode": "alternating-control-first-then-ksm-first" if args.alternate_order else "control-first",
        "host_ksm_initial": Path("/sys/kernel/mm/ksm/run").read_text().strip(),
    }
    write_json(out / "run.json", meta)
    trials: list[dict[str, Any]] = []
    for index in range(1, args.runs + 1):
        label = f"trial-{index:02d}"
        arm_order = trial_arm_order(index, args.alternate_order)
        trial_dir = out / label
        trial_dir.mkdir()
        with tempfile.TemporaryDirectory(prefix=f"densevm-ksm-{index:02d}-") as temporary:
            temp_out = Path(temporary) / "pair"
            command = build_pair_command(args, temp_out, arm_order)
            print(f"\n=== {label}/{args.runs} ({arm_order}) ===", flush=True)
            completed = subprocess.CompletedProcess(
                command,
                run_logged(command, ROOT, trial_dir / "runner.log"),
            )
            status_path = temp_out / "run-status.json"
            if status_path.exists():
                shutil.copy2(status_path, trial_dir / "run-status.json")
            preflight_path = temp_out / "preflight.json"
            if preflight_path.exists():
                shutil.copy2(preflight_path, trial_dir / "preflight.json")
            copy_available_probe_results(temp_out, trial_dir)
            comparison_path = temp_out / "comparison.json"
            if completed.returncode == 0 and comparison_path.exists() and status_path.exists():
                status = json.loads(status_path.read_text())
                comparison = json.loads(comparison_path.read_text())
                if status.get("status") != "complete" or not status.get("restored_to_initial"):
                    completed = subprocess.CompletedProcess(command, 1)
                else:
                    shutil.copy2(comparison_path, trial_dir / "comparison.json")
                    trials.append({"trial": label, "arm_order": arm_order, "comparison": comparison})
            write_json(trial_dir / "status.json", {
                "exit_code": completed.returncode,
                "status": "complete" if completed.returncode == 0 else "failed",
            })
            if completed.returncode != 0:
                write_json(out / "summary.json", {
                    "schema_version": 1,
                    "status": "incomplete",
                    "completed_trials": len(trials),
                    "requested_trials": args.runs,
                    "arm_order_counts": {
                        order: sum(t["arm_order"] == order for t in trials)
                        for order in sorted({t["arm_order"] for t in trials})
                    },
                    "statistics_by_arm_order": summarize_by_arm_order(trials),
                    "trials": [{"trial": t["trial"], "arm_order": t["arm_order"], "comparison": t["comparison"]} for t in trials],
                })
                break
    final_host_run = Path("/sys/kernel/mm/ksm/run").read_text().strip()
    summary = {
        "schema_version": 1,
        "status": "complete" if len(trials) == args.runs and final_host_run == meta["host_ksm_initial"] else "incomplete",
        "runs_requested": args.runs,
        "runs_completed": len(trials),
        "host_ksm_initial": meta["host_ksm_initial"],
        "host_ksm_final": final_host_run,
        "host_setting_restored": final_host_run == meta["host_ksm_initial"],
        "statistics": summarize_trials(trials),
        "arm_order_counts": {
            order: sum(t["arm_order"] == order for t in trials)
            for order in sorted({t["arm_order"] for t in trials})
        },
        "statistics_by_arm_order": summarize_by_arm_order(trials),
        "arm_order_mode": meta["arm_order_mode"],
        "trials": [{"trial": t["trial"], "arm_order": t["arm_order"], "comparison": t["comparison"]} for t in trials],
        "interpretation": "KSM counters and ksmd ticks are host-global; these repeated measurements do not attribute all changes to DenseVM.",
    }
    write_json(out / "summary.json", summary)
    (out / "README.md").write_text(
        "# Repeated paired native KSM experiment\n\n"
        f"Status: **{summary['status']}**; completed {len(trials)} of {args.runs} requested pairs.\n\n"
        f"Host KSM run value: {meta['host_ksm_initial']} before, {final_host_run} after; restoration verified: {summary['host_setting_restored']}.\n\n"
        f"Arm order mode: `{meta['arm_order_mode']}`. Each trial's first arm is recorded in `summary.json`; alternating mode starts odd trials with control and even trials with KSM. See `summary.json` for per-trial values and medians/ranges. Each trial also keeps a streamed `runner.log` and any completed arm result JSON, including when its pair fails. Temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.\n"
    )
    files = sorted(p for p in out.rglob("*") if p.is_file() and p.name != "SHA256SUMS")
    (out / "SHA256SUMS").write_text("".join(
        f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.relative_to(out)}\n" for p in files
    ))
    print(f"\nSaved compact evidence to {out}", flush=True)
    return 0 if summary["status"] == "complete" else 1


if __name__ == "__main__":
    raise SystemExit(main())
