#!/usr/bin/env python3
"""Write per-stage cgroup-v2 and QEMU PSS measurements from probe JSON."""

from __future__ import annotations

import argparse
import csv
import json
from pathlib import Path
from typing import Any

FIELDS = (
    "sample",
    "stage",
    "clone_count",
    "guest_ram_mib",
    "pss_kib",
    "memory_current_bytes",
    "anon_bytes",
    "file_bytes",
    "kernel_bytes",
    "kernel_stack_bytes",
    "pagetables_bytes",
    "percpu_bytes",
    "slab_bytes",
    "slab_reclaimable_bytes",
    "slab_unreclaimable_bytes",
    "sock_bytes",
    "sec_pagetables_bytes",
    "vmalloc_bytes",
    "memory_peak_bytes",
    "memory_max_bytes",
    "memory_events_high",
    "memory_events_max",
    "memory_events_oom",
    "memory_events_oom_kill",
)


def _positive_integer(value: Any, name: str, path: Path) -> int:
    if type(value) is not int or value < 1:
        raise ValueError(f"{path}: {name} must be a positive integer")
    return value


def _vm_pss(vms: Any, count: int, path: Path, stage: str) -> int:
    if not isinstance(vms, list) or len(vms) != count:
        raise ValueError(f"{path}: {stage} VM count does not match {count}")
    total = 0
    for vm in vms:
        value = vm.get("memory", {}).get("pss_kib") if isinstance(vm, dict) else None
        if type(value) is not int or value < 0:
            raise ValueError(f"{path}: {stage} contains invalid PSS")
        total += value
    return total


def rows_for_result(path: Path) -> list[dict[str, int | str | None]]:
    data = json.loads(path.read_text())
    count = _positive_integer(data.get("baseline", {}).get("count"), "baseline count", path)
    ram_mib = _positive_integer(data.get("guest_ram_mib"), "guest_ram_mib", path)
    stages = [
        ("baseline", data.get("baseline", {}).get("cgroup_memory_at_measurement"), data["baseline"].get("vms")),
        (
            "clones_before_divergence",
            data.get("snapshots", {}).get("before_divergence", {}).get("cgroup_memory"),
            data.get("snapshots", {}).get("before_divergence", {}).get("clones"),
        ),
        (
            "clones_after_divergence",
            data.get("snapshots", {}).get("after_divergence", {}).get("cgroup_memory"),
            data.get("snapshots", {}).get("after_divergence", {}).get("clones"),
        ),
    ]
    rows = []
    for stage, cgroup, vms in stages:
        if not isinstance(cgroup, dict) or cgroup.get("status") != "measured":
            raise ValueError(f"{path}: cgroup sample missing at {stage}")
        stat = cgroup.get("memory_stat")
        if not isinstance(stat, dict):
            raise ValueError(f"{path}: memory.stat missing at {stage}")
        events = cgroup.get("memory_events")
        events = events if isinstance(events, dict) else {}
        row: dict[str, int | str | None] = {
            "sample": path.stem,
            "stage": stage,
            "clone_count": count,
            "guest_ram_mib": ram_mib,
            "pss_kib": _vm_pss(vms, count, path, stage),
            "memory_current_bytes": cgroup.get("current_bytes"),
            "anon_bytes": stat.get("anon"),
            "file_bytes": stat.get("file"),
            "kernel_bytes": stat.get("kernel"),
            "kernel_stack_bytes": stat.get("kernel_stack"),
            "pagetables_bytes": stat.get("pagetables"),
            "percpu_bytes": stat.get("percpu"),
            "slab_bytes": stat.get("slab"),
            "slab_reclaimable_bytes": stat.get("slab_reclaimable"),
            "slab_unreclaimable_bytes": stat.get("slab_unreclaimable"),
            "sock_bytes": stat.get("sock"),
            "sec_pagetables_bytes": stat.get("sec_pagetables"),
            "vmalloc_bytes": stat.get("vmalloc"),
            "memory_peak_bytes": cgroup.get("memory_peak_bytes"),
            "memory_max_bytes": cgroup.get("memory_max_bytes"),
            "memory_events_high": events.get("high"),
            "memory_events_max": events.get("max"),
            "memory_events_oom": events.get("oom"),
            "memory_events_oom_kill": events.get("oom_kill"),
        }
        current = row["memory_current_bytes"]
        if type(current) is not int or current < 0:
            raise ValueError(f"{path}: invalid memory.current at {stage}")
        rows.append(row)
    return rows


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", nargs="+", type=Path, help="probe result JSON files")
    parser.add_argument("--out", type=Path, required=True, help="CSV output path")
    args = parser.parse_args()
    try:
        rows = [row for result in args.results for row in rows_for_result(result)]
    except (OSError, json.JSONDecodeError, KeyError, TypeError, ValueError) as error:
        parser.error(str(error))

    output = args.out.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=FIELDS, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    print(f"Saved cgroup stage summary to {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
