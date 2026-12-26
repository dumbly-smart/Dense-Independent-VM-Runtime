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
    "baseline_pss_kib",
    "clone_pss_before_kib",
    "clone_pss_after_kib",
    "clone_pss_delta_kib",
    "clone_a_private_dirty_delta_kib",
    "max_abs_sibling_private_dirty_delta_kib",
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
    sibling_deltas = [dirty(after[index]) - dirty(before[index]) for index in range(1, 8)]
    baseline_pss = sum(_integer(vm["memory"]["pss_kib"], "baseline PSS") for vm in data["baseline"]["vms"])
    divergence_bytes = _integer(data["ram_divergence_bytes"], "divergence bytes")
    return {
        "divergence_percent": percentage,
        "divergence_bytes": divergence_bytes,
        "baseline_pss_kib": baseline_pss,
        "clone_pss_before_kib": before_pss,
        "clone_pss_after_kib": after_pss,
        "clone_pss_delta_kib": after_pss - before_pss,
        "clone_a_private_dirty_delta_kib": dirty(after[0]) - dirty(before[0]),
        "max_abs_sibling_private_dirty_delta_kib": max(abs(delta) for delta in sibling_deltas),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, help="directory containing the six eight-clone probe JSON files")
    parser.add_argument("--out", type=Path, required=True, help="output SVG path")
    parser.add_argument("--csv-out", type=Path, help="optional CSV path; defaults to the SVG path with .csv suffix")
    args = parser.parse_args()
    if shutil.which("Rscript") is None:
        parser.error("Rscript is required for the SVG plot")
    results = args.results.resolve()
    rows = []
    for percentage in STANDARD_POINTS:
        filename = "eight-clones-zero-divergence.json" if percentage == 0 else f"eight-clones-{percentage}-percent-divergence.json"
        path = results / filename
        try:
            rows.append(summarize_result(path, percentage))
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
