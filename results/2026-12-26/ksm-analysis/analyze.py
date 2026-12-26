#!/usr/bin/env python3
"""Recompute the KSM pair metrics from raw per-trial files.

Reads only, per trial: template-cow-result.json (control arm),
template-cow-plus-ksm-result.json (KSM arm), run-status.json, preflight.json and
runner.log. It never opens summary.json or comparison.json. Missing values raise
an error instead of becoming zero. Writes analysis.json and analysis.csv next to
this script.
"""

import csv
import json
import statistics
from pathlib import Path

HERE = Path(__file__).resolve().parent
RESULTS = HERE.parent
CELLS = {
    "ksm-alpine-eight-clone-12": 12,
    "ksm-content-random-100": 6,
    "ksm-content-shared-25": 6,
    "ksm-content-shared-100": 6,
}
CONTROL = "template-cow-result.json"
KSM = "template-cow-plus-ksm-result.json"
BEFORE, AFTER = "before_divergence", "after_divergence"


def load(path):
    return json.loads(path.read_text())


def integer(value):
    if type(value) is not int:
        raise ValueError(f"expected an integer, got {value!r}")
    return value


def clones(result, phase):
    values = result["snapshots"][phase]["clones"]
    if len(values) != result["clones"]["count"]:
        raise ValueError("snapshot does not hold every clone")
    return values


def total(result, phase, group, field):
    return sum(integer(clone[group][field]) for clone in clones(result, phase))


def merging(result, phase):
    return sum(integer(c["ksm_stat"]["fields"]["ksm_merging_pages"]) for c in clones(result, phase))


def counter_delta(result, name):
    telemetry = result["ksm_telemetry"]
    return integer(telemetry["counters_after"][name]) - integer(telemetry["counters_before"][name])


def metrics(control, ksm):
    def pss(result, phase):
        return total(result, phase, "memory", "pss_kib")

    def ram(result, phase):
        return total(result, phase, "ram_mapping", "pss_kib")

    def other(result, phase):
        return pss(result, phase) - ram(result, phase)

    return {
        # Fields that summary.json also reports.
        "paired_after_pss_reduction_kib": pss(control, AFTER) - pss(ksm, AFTER),
        "paired_after_ram_mapping_pss_reduction_kib": ram(control, AFTER) - ram(ksm, AFTER),
        "with_ksm_process_ksm_merging_pages_after": merging(ksm, AFTER),
        "ksm_pss_delta_kib": pss(ksm, AFTER) - pss(ksm, BEFORE),
        "control_pss_delta_kib": pss(control, AFTER) - pss(control, BEFORE),
        "ksm_pages_shared_delta": counter_delta(ksm, "pages_shared"),
        "ksm_pages_sharing_delta": counter_delta(ksm, "pages_sharing"),
        # Extra fields, defined here only.
        "extra_paired_before_pss_reduction_kib": pss(control, BEFORE) - pss(ksm, BEFORE),
        "extra_paired_before_ram_mapping_pss_reduction_kib": ram(control, BEFORE) - ram(ksm, BEFORE),
        "extra_ram_mapping_reduction_change_kib":
            (ram(control, AFTER) - ram(ksm, AFTER)) - (ram(control, BEFORE) - ram(ksm, BEFORE)),
        "extra_paired_after_outside_ram_mapping_pss_reduction_kib": other(control, AFTER) - other(ksm, AFTER),
        "extra_with_ksm_outside_ram_mapping_ksm_kib_after":
            total(ksm, AFTER, "memory", "ksm_kib") - total(ksm, AFTER, "ram_mapping", "ksm_kib"),
        "extra_paired_after_cgroup_anon_thp_reduction_kib":
            (integer(control["snapshots"][AFTER]["cgroup_memory"]["memory_stat"]["anon_thp"])
             - integer(ksm["snapshots"][AFTER]["cgroup_memory"]["memory_stat"]["anon_thp"])) // 1024,
    }


def order_from_log(path):
    """The arm whose result path the runner printed first ran first."""
    names = [
        line.strip().rsplit("/", 2)[-2]
        for line in path.read_text().splitlines()
        if line.startswith("/") and line.strip().endswith("/result.json")
    ]
    if sorted(names) != ["template-cow", "template-cow-plus-ksm"]:
        raise ValueError(f"{path}: cannot determine arm order from {names}")
    return "control-first" if names[0] == "template-cow" else "ksm-first"


def control_ksm_values(control):
    """Every KSM amount recorded for the control arm; all should be zero."""
    values = {}
    for phase in (BEFORE, AFTER):
        values[f"{phase}_clone_ksm_kib"] = total(control, phase, "memory", "ksm_kib")
        values[f"{phase}_ram_mapping_ksm_kib"] = total(control, phase, "ram_mapping", "ksm_kib")
        values[f"{phase}_ksm_merging_pages"] = merging(control, phase)
    vms = control["baseline"]["vms"]
    values["baseline_ksm_kib"] = sum(integer(vm["memory"]["ksm_kib"]) for vm in vms)
    values["baseline_ksm_merging_pages"] = sum(
        integer(vm["ksm_stat"]["fields"]["ksm_merging_pages"]) for vm in vms)
    for side in ("counters_before", "counters_after"):
        for name in ("pages_shared", "pages_sharing"):
            values[f"host_{side}_{name}"] = integer(control["ksm_telemetry"][side][name])
    return values


def configuration(result):
    return {
        "clone_count": result["clones"]["count"],
        "guest_ram_mib": result["guest_ram_mib"],
        "divergence_region_bytes": result["divergence_region_bytes"],
        "divergence_pages": result["ram_divergence_pages"],
        "divergence_scope": result["divergence_scope"],
        "divergence_content": result["divergence_content"],
        "settle_secs": result["settle_secs"],
        "guest_disk_sha256": result["guest"]["disk_sha256"],
        "guest_agent_sha256": result["guest"]["agent_sha256"],
        "kernel_version": result["kernel_version"],
        "qemu_version": result["qemu_version"],
    }


def describe(rows, names):
    out = {}
    for name in names:
        values = [row[name] for row in rows]
        out[name] = {
            "n": len(values), "median": statistics.median(values),
            "min": min(values), "max": max(values),
            "positive_count": sum(value > 0 for value in values),
            "per_trial": values,
        }
    return out


def analyze_cell(cell, expected):
    trials = sorted(path for path in (RESULTS / cell).glob("trial-*") if path.is_dir())
    if len(trials) != expected:
        raise ValueError(f"{cell}: expected {expected} trials, found {len(trials)}")
    rows, checks, configs = [], [], []
    for path in trials:
        control, ksm = load(path / CONTROL), load(path / KSM)
        status, preflight = load(path / "run-status.json"), load(path / "preflight.json")
        configs += [configuration(control), configuration(ksm)]
        order = order_from_log(path / "runner.log")
        host_run = {
            "preflight_before": preflight["ksm_run_before"],
            "before": status["ksm_run_before"],
            "after_control": status["ksm_run_after_control"],
            "after_ksm": status["ksm_run_after_ksm"],
            "after_exit": status["ksm_run_after_exit"],
        }
        control_values = control_ksm_values(control)
        checks.append({
            "trial": path.name,
            "arm_order_from_log": order,
            "arm_order_agrees": order == status["arm_order"] == preflight["arm_order"],
            "host_ksm_run": host_run,
            "host_ksm_run_all_zero": all(value == 0 for value in host_run.values()),
            "control_arm_ksm_run": int(control["ksm_run"]),
            "ksm_arm_ksm_run": int(ksm["ksm_run"]),
            "control_arm_ksm_values": control_values,
            "control_arm_ksm_all_zero": all(value == 0 for value in control_values.values()),
            "ksm_arm_pages_shared_before": ksm["ksm_telemetry"]["counters_before"]["pages_shared"],
        })
        rows.append({"cell": cell, "trial": path.name, "arm_order": order, **metrics(control, ksm)})
    if any(config != configs[0] for config in configs):
        raise ValueError(f"{cell}: configuration differs between arms or trials")
    names = [name for name in rows[0] if name not in ("cell", "trial", "arm_order")]
    orders = sorted({row["arm_order"] for row in rows})
    return rows, {
        "configuration": configs[0],
        "trials": len(rows),
        "arm_order_counts": {o: sum(row["arm_order"] == o for row in rows) for o in orders},
        "checks_passed": {
            "arm_order_agrees": sum(c["arm_order_agrees"] for c in checks),
            "host_ksm_run_all_zero": sum(c["host_ksm_run_all_zero"] for c in checks),
            "control_arm_ksm_all_zero": sum(c["control_arm_ksm_all_zero"] for c in checks),
            "control_run_0_and_ksm_run_1": sum(
                c["control_arm_ksm_run"] == 0 and c["ksm_arm_ksm_run"] == 1 for c in checks),
        },
        "statistics": describe(rows, names),
        "median_by_arm_order": {
            o: {n: statistics.median(r[n] for r in rows if r["arm_order"] == o) for n in names}
            for o in orders
        },
        "trial_checks": checks,
    }


def main():
    all_rows, cells = [], {}
    for cell, expected in CELLS.items():
        rows, cells[cell] = analyze_cell(cell, expected)
        all_rows += rows
    (HERE / "analysis.json").write_text(json.dumps({"schema_version": 1, "cells": cells}, indent=2) + "\n")
    with (HERE / "analysis.csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(all_rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(all_rows)


if __name__ == "__main__":
    main()
