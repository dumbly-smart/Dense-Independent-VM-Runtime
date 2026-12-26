#!/usr/bin/env python3
"""Plot one-host eight-clone COW divergence results as CSV and SVG."""

from __future__ import annotations

import argparse
import csv
import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

STANDARD_POINTS = (0, 5, 10, 25, 50, 100)
R_PLOT = Path(__file__).with_name("plot-divergence.R")
FIELDS = (
    "divergence_percent",
    "divergence_bytes",
    "sample_count",
    "baseline_pss_kib_median",
    "clone_pss_delta_kib_median",
    "clone_pss_delta_kib_min",
    "clone_pss_delta_kib_max",
    "clone_a_private_dirty_delta_kib_median",
    "clone_a_private_dirty_delta_kib_min",
    "clone_a_private_dirty_delta_kib_max",
)


def _integer(value: Any, field: str) -> int:
    if type(value) is not int or value < 0:
        raise ValueError(f"{field} must be a nonnegative integer")
    return value


def summarize_result(path: Path, percentage: int) -> dict[str, int]:
    data = json.loads(path.read_text())
    if data.get("effective_ram_divergence_percent") != percentage:
        raise ValueError(f"{path}: requested divergence does not match {percentage}%")
    if data.get("divergence_scope") != "clone A only":
        raise ValueError(f"{path}: expected clone A only divergence")
    before = data["snapshots"]["before_divergence"]["clones"]
    after = data["snapshots"]["after_divergence"]["clones"]
    if len(before) != 8 or len(after) != 8:
        raise ValueError(f"{path}: expected eight clones in both samples")

    def total_pss(clones: list[dict[str, Any]]) -> int:
        return sum(_integer(clone["memory"]["pss_kib"], "PSS") for clone in clones)

    def dirty(clone: dict[str, Any]) -> int:
        return _integer(clone["ram_mapping"]["private_dirty_kib"], "Private_Dirty")

    before_pss = total_pss(before)
    after_pss = total_pss(after)
    baseline_pss = sum(_integer(vm["memory"]["pss_kib"], "baseline PSS") for vm in data["baseline"]["vms"])
    divergence_bytes = _integer(data["ram_divergence_bytes"], "divergence bytes")
    pss_delta = after_pss - before_pss
    target_dirty_delta = dirty(after[0]) - dirty(before[0])
    return {
        "divergence_percent": percentage,
        "divergence_bytes": divergence_bytes,
        "sample_count": 1,
        "baseline_pss_kib_median": baseline_pss,
        "clone_pss_delta_kib_median": pss_delta,
        "clone_pss_delta_kib_min": pss_delta,
        "clone_pss_delta_kib_max": pss_delta,
        "clone_a_private_dirty_delta_kib_median": target_dirty_delta,
        "clone_a_private_dirty_delta_kib_min": target_dirty_delta,
        "clone_a_private_dirty_delta_kib_max": target_dirty_delta,
    }


def summarize_repeats(path: Path, percentage: int) -> dict[str, int | float]:
    data = json.loads(path.read_text())
    if data.get("divergence_percent") != percentage:
        raise ValueError(f"{path}: requested divergence does not match {percentage}%")
    metrics = data.get("aggregate", {}).get("metrics", {})
    pss = metrics.get("clone_pss_delta_kib", {})
    dirty = metrics.get("clone_ram_private_dirty_delta_kib", {})
    pss_count = _integer(pss.get("count"), "PSS sample count")
    dirty_count = _integer(dirty.get("count"), "Private_Dirty sample count")
    if pss_count != dirty_count or pss_count == 0:
        raise ValueError(f"{path}: incomplete repeated PSS/Private_Dirty measurements")
    runs = data.get("runs", [])
    passed_runs = [run for run in runs if run.get("status") == "passed"]
    successful_run_count = _integer(data.get("aggregate", {}).get("successful_run_count"), "successful run count")
    if len(passed_runs) != pss_count or len(passed_runs) != successful_run_count:
        raise ValueError(f"{path}: successful run count does not match aggregated samples")
    divergence_values = {
        _integer(run.get("measurements", {}).get("divergence_bytes"), "divergence bytes")
        for run in passed_runs
    }
    if len(divergence_values) != 1:
        raise ValueError(f"{path}: repeated runs do not agree on divergence bytes")
    return {
        "divergence_percent": percentage,
        "divergence_bytes": divergence_values.pop(),
        "sample_count": pss_count,
        "baseline_pss_kib_median": metrics["baseline_pss_kib"]["median"],
        "clone_pss_delta_kib_median": pss["median"],
        "clone_pss_delta_kib_min": pss["min"],
        "clone_pss_delta_kib_max": pss["max"],
        "clone_a_private_dirty_delta_kib_median": dirty["median"],
        "clone_a_private_dirty_delta_kib_min": dirty["min"],
        "clone_a_private_dirty_delta_kib_max": dirty["max"],
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, help="directory containing the six eight-clone probe JSON files")
    parser.add_argument("--out", type=Path, required=True, help="output SVG path")
    parser.add_argument("--csv-out", type=Path, help="optional CSV path; defaults to the SVG path with .csv suffix")
    parser.add_argument("--repeats", type=Path, help="directory containing percent-NNN/summary.json repeat results")
    args = parser.parse_args()
    if shutil.which("Rscript") is None:
        parser.error("Rscript is required for the SVG plot")
    results = args.results.resolve()
    rows = []
    for percentage in STANDARD_POINTS:
        filename = "eight-clones-zero-divergence.json" if percentage == 0 else f"eight-clones-{percentage}-percent-divergence.json"
        path = results / filename
        try:
            if args.repeats is None:
                rows.append(summarize_result(path, percentage))
            else:
                repeat_path = args.repeats.resolve() / f"percent-{percentage:03d}" / "summary.json"
                rows.append(summarize_repeats(repeat_path, percentage))
        except (OSError, json.JSONDecodeError, KeyError, TypeError, ValueError) as error:
            parser.error(str(error))

    output = args.out.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    csv_path = (args.csv_out or output.with_suffix(".csv")).resolve()
    csv_path.parent.mkdir(parents=True, exist_ok=True)
    with csv_path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=FIELDS, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    completed = subprocess.run(["Rscript", str(R_PLOT), str(csv_path), str(output)], check=False)
    if completed.returncode:
        return completed.returncode
    print(f"Saved plot to {output} and data to {csv_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
