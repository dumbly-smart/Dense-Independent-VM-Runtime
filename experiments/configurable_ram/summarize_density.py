#!/usr/bin/env python3
"""Summarize repeated baseline-versus-template-clone density measurements."""

from __future__ import annotations

import argparse
import csv
import json
import math
from pathlib import Path
from typing import Any

METRIC_FIELDS = (
    "baseline_ready_ms",
    "baseline_pss_kib",
    "clone_resume_ms",
    "clone_pss_before_kib",
    "clone_pss_after_kib",
    "clone_pss_delta_kib",
    "clone_ram_private_dirty_delta_kib",
    "baseline_disk_bytes",
    "clone_overlay_bytes",
)
FIELDS = (
    "count",
    "vcpus",
    "ram_mib",
    "sample_count",
    *[f"{name}_median" for name in METRIC_FIELDS],
    "baseline_over_clone_pss_ratio",
    "process_pss_reduction_percent",
)


def _nonnegative_number(value: Any, label: str) -> int | float:
    if type(value) not in (int, float) or value < 0 or not math.isfinite(value):
        raise ValueError(f"{label} must be a nonnegative number")
    return value


def summarize(path: Path) -> dict[str, int | float]:
    data = json.loads(path.read_text())
    aggregate = data.get("aggregate", {})
    sample_count = aggregate.get("successful_run_count")
    if type(sample_count) is not int or sample_count < 1:
        raise ValueError(f"{path}: successful_run_count must be positive")
    count = data.get("count")
    vcpus = data.get("vcpus")
    ram_mib = data.get("ram_mib")
    for name, value in (("count", count), ("vcpus", vcpus), ("ram_mib", ram_mib)):
        if type(value) is not int or value < 1:
            raise ValueError(f"{path}: {name} must be a positive integer")

    metrics = aggregate.get("metrics", {})
    row: dict[str, int | float] = {
        "count": count,
        "vcpus": vcpus,
        "ram_mib": ram_mib,
        "sample_count": sample_count,
    }
    for name in METRIC_FIELDS:
        metric = metrics.get(name)
        if not isinstance(metric, dict) or metric.get("count") != sample_count:
            raise ValueError(f"{path}: {name} sample count does not match successful runs")
        row[f"{name}_median"] = _nonnegative_number(metric.get("median"), f"{name} median")

    baseline_pss = row["baseline_pss_kib_median"]
    clone_pss = row["clone_pss_before_kib_median"]
    if baseline_pss == 0 or clone_pss == 0:
        raise ValueError(f"{path}: baseline and clone PSS medians must be nonzero")
    ratio = baseline_pss / clone_pss
    row["baseline_over_clone_pss_ratio"] = ratio
    row["process_pss_reduction_percent"] = (1 - clone_pss / baseline_pss) * 100
    return row


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, help="directory containing count-NNN/summary.json")
    parser.add_argument("--out", type=Path, required=True, help="CSV output path")
    args = parser.parse_args()
    rows = []
    try:
        for path in sorted(args.results.glob("count-*/summary.json")):
            rows.append(summarize(path))
        if not rows:
            raise ValueError(f"no count-*/summary.json files found in {args.results}")
    except (OSError, json.JSONDecodeError, KeyError, TypeError, ValueError) as error:
        parser.error(str(error))

    output = args.out.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=FIELDS, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    print(f"Saved density summary to {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
