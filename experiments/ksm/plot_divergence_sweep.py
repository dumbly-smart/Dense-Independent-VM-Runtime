#!/usr/bin/env python3
"""Plot measured KSM divergence points, including failed and missing points."""

from __future__ import annotations

import argparse
import csv
import json
import shutil
import subprocess
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
R_PLOT = Path(__file__).with_name("plot_divergence_sweep.R")
STANDARD_POINTS = (0, 5, 10, 25, 50, 100)


def read_point_data(paths: list[Path]) -> list[dict[str, Any]]:
    points: dict[int, dict[str, Any]] = {}
    for path in paths:
        data = json.loads(path.read_text())
        for point in data.get("points", []):
            percentage = point.get("divergence_percent")
            if type(percentage) is not int or percentage not in STANDARD_POINTS:
                continue
            if percentage in points:
                raise ValueError(f"duplicate divergence point {percentage}% in inputs")
            statistics = point.get("statistics")
            statistics = statistics if isinstance(statistics, dict) else {}
            anon = statistics.get("paired_cgroup_baseline_to_clone_anon_delta_bytes", {})
            pss = statistics.get("paired_after_ram_mapping_pss_reduction_kib", {})
            anon = anon if isinstance(anon, dict) else {}
            pss = pss if isinstance(pss, dict) else {}
            points[percentage] = {
                "percentage": percentage,
                "status": point.get("status", "unknown"),
                "anon_median_bytes": anon.get("median"),
                "anon_min_bytes": anon.get("min"),
                "anon_max_bytes": anon.get("max"),
                "ram_pss_median_kib": pss.get("median"),
                "ram_pss_min_kib": pss.get("min"),
                "ram_pss_max_kib": pss.get("max"),
                "runs_completed": point.get("runs_completed"),
            }
    return [
        points.get(percent, {
            "percentage": percent,
            "status": "not-run",
            "anon_median_bytes": None,
            "anon_min_bytes": None,
            "anon_max_bytes": None,
            "ram_pss_median_kib": None,
            "ram_pss_min_kib": None,
            "ram_pss_max_kib": None,
            "runs_completed": 0,
        })
        for percent in STANDARD_POINTS
    ]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sweeps", nargs="+", type=Path, help="one or more sweep.json files with disjoint percentage points")
    parser.add_argument("--out", type=Path, required=True, help="SVG plot path")
    parser.add_argument("--csv-out", type=Path, help="optional CSV path; defaults to the SVG path with .csv suffix")
    args = parser.parse_args()
    if shutil.which("Rscript") is None:
        parser.error("Rscript is required for the SVG plot")
    try:
        rows = read_point_data([path.resolve() for path in args.sweeps])
    except (OSError, json.JSONDecodeError, ValueError) as error:
        parser.error(str(error))
    output = args.out.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    csv_path = (args.csv_out or output.with_suffix(".csv")).resolve()
    csv_path.parent.mkdir(parents=True, exist_ok=True)
    with csv_path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    result = subprocess.run(["Rscript", str(R_PLOT), str(csv_path), str(output)], check=False)
    if result.returncode != 0:
        return result.returncode
    print(f"Saved plot to {output} and plotted data to {csv_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
