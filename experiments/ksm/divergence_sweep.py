#!/usr/bin/env python3
"""Run repeated host KSM pairs across the standard RAM divergence points."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
REPEATER = ROOT / "experiments" / "ksm" / "repeat.py"
PERCENTAGES = (0, 5, 10, 25, 50, 100)


def build_repeat_command(
    point: Path,
    runs_per_point: int,
    count: int,
    percentage: int,
    sudo_ksm: bool,
    alternate_order: bool,
) -> list[str]:
    command = [
        sys.executable, str(REPEATER), "--out", str(point),
        "--runs", str(runs_per_point), "--count", str(count),
        "--divergence-percent", str(percentage),
    ]
    if sudo_ksm:
        command.append("--sudo-ksm")
    if alternate_order:
        command.append("--alternate-order")
    return command


def parse_percentages(value: str | None) -> tuple[int, ...]:
    if value is None:
        return PERCENTAGES
    try:
        percentages = tuple(int(item.strip()) for item in value.split(","))
    except ValueError as error:
        raise argparse.ArgumentTypeError("percentages must be comma-separated integers") from error
    if (
        not percentages
        or len(set(percentages)) != len(percentages)
        or any(percentage not in PERCENTAGES for percentage in percentages)
    ):
        raise argparse.ArgumentTypeError(
            "percentages must be unique values from 0,5,10,25,50,100"
        )
    return percentages


def write_json(path: Path, value: Any) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="new evidence directory")
    parser.add_argument("--runs-per-point", type=int, default=3)
    parser.add_argument("--count", type=int, default=2)
    parser.add_argument("--sudo-ksm", action="store_true")
    parser.add_argument("--alternate-order", action="store_true")
    parser.add_argument("--percentages", type=parse_percentages, help="subset of 0,5,10,25,50,100; default is all points")
    args = parser.parse_args()
    percentages = args.percentages or PERCENTAGES
    out = args.out.resolve()
    if out.exists():
        parser.error(f"output path already exists: {out}")
    if not 2 <= args.runs_per_point <= 10:
        parser.error("--runs-per-point must be from 2 through 10")
    if not 2 <= args.count <= 32:
        parser.error("--count must be from 2 through 32")
    initial = Path("/sys/kernel/mm/ksm/run").read_text().strip()
    if initial != "0":
        parser.error(f"host KSM must begin disabled (run=0), found {initial}")

    out.mkdir(parents=True)
    manifest: dict[str, Any] = {
        "schema_version": 1,
        "experiment": "native-ksm-divergence-sweep",
        "status": "running",
        "started_utc": datetime.now(timezone.utc).isoformat(),
        "host_ksm_initial": initial,
        "clone_count": args.count,
        "runs_per_point": args.runs_per_point,
        "arm_order_mode": "alternating-control-first-then-ksm-first" if args.alternate_order else "control-first",
        "divergence_percentages": list(percentages),
        "points": [],
    }
    write_json(out / "sweep.json", manifest)
    for percentage in percentages:
        point = out / f"{percentage:03d}-percent"
        command = build_repeat_command(
            point, args.runs_per_point, args.count, percentage,
            args.sudo_ksm, args.alternate_order,
        )
        print(f"\n===== divergence {percentage}% ({args.runs_per_point} pairs) =====", flush=True)
        result = subprocess.run(command, cwd=ROOT, check=False)
        summary_path = point / "summary.json"
        point_record: dict[str, Any] = {
            "divergence_percent": percentage,
            "exit_code": result.returncode,
            "status": "complete" if result.returncode == 0 else "failed",
            "summary": f"{percentage:03d}-percent/summary.json",
        }
        if summary_path.exists():
            summary = json.loads(summary_path.read_text())
            point_record["runs_completed"] = summary.get("runs_completed")
            point_record["statistics"] = summary.get("statistics")
            point_record["statistics_by_arm_order"] = summary.get("statistics_by_arm_order")
        manifest["points"].append(point_record)
        manifest["host_ksm_after_point"] = Path("/sys/kernel/mm/ksm/run").read_text().strip()
        write_json(out / "sweep.json", manifest)
        if result.returncode != 0:
            break

    final = Path("/sys/kernel/mm/ksm/run").read_text().strip()
    complete = len(manifest["points"]) == len(percentages) and all(
        point["status"] == "complete" for point in manifest["points"]
    )
    manifest["host_ksm_final"] = final
    manifest["host_setting_restored"] = final == initial
    manifest["status"] = "complete" if complete and final == initial else "incomplete"
    write_json(out / "sweep.json", manifest)
    (out / "README.md").write_text(
        "# Native host KSM divergence sweep\n\n"
        f"Status: **{manifest['status']}**. Points: {', '.join(str(x) + '%' for x in percentages)}. "
        f"Pairs per point: {args.runs_per_point}. Clones: {args.count}.\n\n"
        f"Host KSM started at `{initial}` and ended at `{final}`; restoration verified: `{manifest['host_setting_restored']}`. "
        f"Arm-order mode: `{manifest['arm_order_mode']}`. Each point contains per-pair result JSON, medians, ranges, and cgroup memory statistics when available. KSM counters are host-global and process PSS is not a complete memory count.\n"
    )
    files = sorted(p for p in out.rglob("*") if p.is_file() and p.name != "SHA256SUMS")
    (out / "SHA256SUMS").write_text("".join(
        f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.relative_to(out)}\n" for p in files
    ))
    print(f"\nSaved sweep evidence to {out}", flush=True)
    return 0 if manifest["status"] == "complete" else 1


if __name__ == "__main__":
    raise SystemExit(main())
