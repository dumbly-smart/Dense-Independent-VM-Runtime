#!/usr/bin/env python3
"""Summarize paired DenseVM probe JSON without inventing missing measurements."""

import json
import sys
from pathlib import Path
from typing import Any

COUNTERS = (
    "pages_shared",
    "pages_sharing",
    "pages_unshared",
    "pages_volatile",
)
COUNTER_SCOPE_WARNING = (
    "KSM counters and ksmd CPU ticks are host-global; concurrent host workloads "
    "can affect these deltas and they cannot be attributed solely to DenseVM."
)
CGROUP_MEMORY_STAT_FIELDS = (
    "anon",
    "file",
    "kernel",
    "pagetables",
    "sec_pagetables",
)
DIVERGENCE_CONTENTS = ("random", "shared")
ALL_CLONES_SCOPE = "all clones"
MAX_SETTLE_SECS = 300
CGROUP_EVENT_FIELDS = ("high", "max", "oom", "oom_kill", "oom_group_kill")


def read_probe(path: Path) -> dict[str, Any]:
    try:
        data = json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        raise ValueError(f"cannot read probe JSON {path}: {error}") from error
    if not isinstance(data, dict) or data.get("experiment") != "two-clone-cow-probe":
        raise ValueError(f"{path} must be a two-clone-cow-probe result")
    if not isinstance(data.get("snapshots"), dict) or not isinstance(
        data.get("ksm_telemetry"), dict
    ):
        raise ValueError(f"{path} is missing snapshots or KSM telemetry")
    clones = data.get("clones")
    if (
        not isinstance(clones, dict)
        or type(clones.get("count")) is not int
        or type(data.get("guest_ram_mib")) is not int
        or type(data.get("ram_divergence_pages")) is not int
        or not isinstance(data.get("divergence_scope"), str)
    ):
        raise ValueError(f"{path} is missing comparable probe configuration")
    # Fields missing from older results take the defaults: divergence_all false,
    # divergence_content random, settle_secs 0. The probe records --divergence-all
    # only as divergence_scope, so a missing divergence_all is true when that scope
    # is "all clones"; defaulting it to false would contradict the recorded run.
    divergence_all = data.setdefault(
        "divergence_all", data["divergence_scope"] == ALL_CLONES_SCOPE
    )
    if type(divergence_all) is not bool:
        raise ValueError(f"{path} has invalid divergence_all")
    if data.setdefault("divergence_content", "random") not in DIVERGENCE_CONTENTS:
        raise ValueError(f"{path} has invalid divergence_content")
    settle_secs = data.setdefault("settle_secs", 0)
    if type(settle_secs) is not int or not 0 <= settle_secs <= MAX_SETTLE_SECS:
        raise ValueError(f"{path} has invalid settle_secs")
    host = data.get("host")
    guest = data.get("guest")
    if (
        not isinstance(guest, dict)
        or not guest
        or not isinstance(host, dict)
        or not isinstance(data.get("qemu_version"), str)
        or not isinstance(data.get("kernel_version"), str)
        or not isinstance(host.get("kernel_version"), str)
        or type(host.get("page_size_bytes")) is not int
        or not isinstance(host.get("kvm"), dict)
        or type(host["kvm"].get("accessible")) is not bool
    ):
        raise ValueError(f"{path} is missing guest or host provenance")
    ksm_run = data.get("ksm_run")
    if isinstance(ksm_run, str) and ksm_run in ("0", "1", "2"):
        data["ksm_run"] = int(ksm_run)
    elif type(ksm_run) is not int or ksm_run not in (0, 1, 2):
        raise ValueError(f"{path} has missing or invalid ksm_run state")
    return data


def _sum_metric(data: dict[str, Any], snapshot: str, group: str) -> dict[str, int | None]:
    result: dict[str, int | None] = {}
    for phase in ("before_divergence", "after_divergence"):
        clones = data.get("snapshots", {}).get(phase, {}).get("clones")
        values = [
            clone.get(group, {}).get(snapshot)
            for clone in clones
        ] if isinstance(clones, list) else []
        if not values or any(type(value) is not int for value in values):
            result["before" if phase == "before_divergence" else "after"] = None
        else:
            result["before" if phase == "before_divergence" else "after"] = sum(values)
    return result


def _counter_deltas(data: dict[str, Any]) -> dict[str, int | None]:
    telemetry = data["ksm_telemetry"]
    before = telemetry.get("counters_before")
    after = telemetry.get("counters_after")
    before = before if isinstance(before, dict) else {}
    after = after if isinstance(after, dict) else {}
    return {
        name: after[name] - before[name]
        if type(before.get(name)) is int and type(after.get(name)) is int
        else None
        for name in COUNTERS
    }


def _sum_baseline_memory(data: dict[str, Any], field: str) -> int | None:
    vms = data.get("baseline", {}).get("vms")
    values = [vm.get("memory", {}).get(field) for vm in vms] if isinstance(vms, list) else []
    return sum(values) if values and all(type(value) is int for value in values) else None


def _sum_baseline_ksm_stat(data: dict[str, Any], field: str) -> int | None:
    vms = data.get("baseline", {}).get("vms")
    values = [
        vm.get("ksm_stat", {}).get("fields", {}).get(field)
        for vm in vms
    ] if isinstance(vms, list) else []
    return sum(values) if values and all(type(value) is int for value in values) else None


def _count_baseline_ksm_flag(data: dict[str, Any], field: str) -> int | None:
    vms = data.get("baseline", {}).get("vms")
    values = [
        vm.get("ksm_stat", {}).get("fields", {}).get(field)
        for vm in vms
    ] if isinstance(vms, list) else []
    return sum(values) if values and all(type(value) is bool for value in values) else None


def _sum_process_ksm_stat(data: dict[str, Any], field: str) -> dict[str, int | None]:
    result: dict[str, int | None] = {}
    for phase in ("before_divergence", "after_divergence"):
        clones = data.get("snapshots", {}).get(phase, {}).get("clones")
        values = [
            clone.get("ksm_stat", {}).get("fields", {}).get(field)
            for clone in clones
        ] if isinstance(clones, list) else []
        result["before" if phase == "before_divergence" else "after"] = (
            sum(values) if values and all(type(value) is int for value in values) else None
        )
    return result


def _count_process_ksm_flag(data: dict[str, Any], field: str) -> dict[str, int | None]:
    result: dict[str, int | None] = {}
    for phase in ("before_divergence", "after_divergence"):
        clones = data.get("snapshots", {}).get(phase, {}).get("clones")
        values = [
            clone.get("ksm_stat", {}).get("fields", {}).get(field)
            for clone in clones
        ] if isinstance(clones, list) else []
        result["before" if phase == "before_divergence" else "after"] = (
            sum(values) if values and all(type(value) is bool for value in values) else None
        )
    return result


def _cgroup_memory_summary(data: dict[str, Any]) -> dict[str, Any]:
    snapshots = data.get("snapshots", {})
    result: dict[str, Any] = {
        "status": "unavailable",
        "baseline": None,
        "clones_before_divergence": None,
        "clones_after_divergence": None,
        "baseline_to_clone_delta": None,
        "divergence_phase_delta": None,
    }
    parsed: dict[str, dict[str, Any]] = {}
    raw_stages = (
        ("baseline", data.get("baseline", {}).get("cgroup_memory_at_measurement")),
        ("clones_before_divergence", snapshots.get("before_divergence", {}).get("cgroup_memory")),
        ("clones_after_divergence", snapshots.get("after_divergence", {}).get("cgroup_memory")),
    )
    for label, raw in raw_stages:
        if not isinstance(raw, dict) or raw.get("status") != "measured":
            continue
        raw_stat = raw.get("memory_stat") if isinstance(raw.get("memory_stat"), dict) else {}
        raw_events = raw.get("memory_events") if isinstance(raw.get("memory_events"), dict) else {}
        current = raw.get("current_bytes")
        stage = {
            "current_bytes": current if type(current) is int else None,
            "memory_peak_bytes": raw.get("memory_peak_bytes")
            if type(raw.get("memory_peak_bytes")) is int else None,
            "memory_limit": raw.get("memory_limit") if isinstance(raw.get("memory_limit"), str) else None,
            "memory_max_bytes": raw.get("memory_max_bytes")
            if type(raw.get("memory_max_bytes")) is int else None,
            "memory_stat": {
                key: raw_stat.get(key) if type(raw_stat.get(key)) is int else None
                for key in CGROUP_MEMORY_STAT_FIELDS
            },
            "memory_events": {
                key: raw_events.get(key) if type(raw_events.get(key)) is int else None
                for key in CGROUP_EVENT_FIELDS
            },
        }
        stage["status"] = "measured"
        parsed[label] = stage
    if not parsed:
        return result
    result["status"] = "measured" if len(parsed) == 3 else "partial"
    for stage, value in parsed.items():
        result[stage] = value

    def delta(earlier: str, later: str) -> dict[str, Any] | None:
        if earlier not in parsed or later not in parsed:
            return None
        before, after = parsed[earlier], parsed[later]
        return {
            "current_bytes": after["current_bytes"] - before["current_bytes"]
            if after["current_bytes"] is not None and before["current_bytes"] is not None else None,
            "memory_peak_bytes": after["memory_peak_bytes"] - before["memory_peak_bytes"]
            if after["memory_peak_bytes"] is not None and before["memory_peak_bytes"] is not None else None,
            "memory_stat": {
                key: after["memory_stat"][key] - before["memory_stat"][key]
                if after["memory_stat"][key] is not None and before["memory_stat"][key] is not None else None
                for key in CGROUP_MEMORY_STAT_FIELDS
            },
            "memory_events": {
                key: after["memory_events"][key] - before["memory_events"][key]
                if after["memory_events"][key] is not None and before["memory_events"][key] is not None else None
                for key in CGROUP_EVENT_FIELDS
            },
        }
    result["baseline_to_clone_delta"] = delta("baseline", "clones_before_divergence")
    result["divergence_phase_delta"] = delta("clones_before_divergence", "clones_after_divergence")
    return result


def _paired_cgroup_differences(control: dict[str, Any], with_ksm: dict[str, Any]) -> dict[str, Any]:
    result: dict[str, Any] = {"status": "measured"}
    cgroup_fields = (
        "baseline",
        "clones_before_divergence",
        "clones_after_divergence",
        "baseline_to_clone_delta",
        "divergence_phase_delta",
    )
    for phase in cgroup_fields:
        control_phase = control.get("cgroup_memory", {}).get(phase)
        ksm_phase = with_ksm.get("cgroup_memory", {}).get(phase)
        if not isinstance(control_phase, dict) or not isinstance(ksm_phase, dict):
            result[phase] = None
            continue
        result[phase] = {
            "current_bytes": control_phase["current_bytes"] - ksm_phase["current_bytes"]
            if control_phase.get("current_bytes") is not None and ksm_phase.get("current_bytes") is not None else None,
            "memory_peak_bytes": control_phase["memory_peak_bytes"] - ksm_phase["memory_peak_bytes"]
            if control_phase.get("memory_peak_bytes") is not None and ksm_phase.get("memory_peak_bytes") is not None else None,
            "memory_stat": {
                key: control_phase["memory_stat"][key] - ksm_phase["memory_stat"][key]
                if control_phase["memory_stat"].get(key) is not None and ksm_phase["memory_stat"].get(key) is not None else None
                for key in CGROUP_MEMORY_STAT_FIELDS
            },
        }
    if all(result[phase] is None for phase in cgroup_fields):
        result["status"] = "unavailable"
    elif any(result[phase] is None for phase in cgroup_fields):
        result["status"] = "partial"
    return result


def _run_summary(data: dict[str, Any], source: Path, ksm_requested: bool) -> dict[str, Any]:
    telemetry = data["ksm_telemetry"]
    return {
        "source_result": str(source),
        "ksm_requested": ksm_requested,
        "clone_pss_kib": _sum_metric(data, "pss_kib", "memory"),
        "ram_mapping_pss_kib": _sum_metric(data, "pss_kib", "ram_mapping"),
        "clone_ksm_kib": _sum_metric(data, "ksm_kib", "memory"),
        "ram_mapping_ksm_kib": _sum_metric(data, "ksm_kib", "ram_mapping"),
        "process_ksm_merging_pages": _sum_process_ksm_stat(data, "ksm_merging_pages"),
        "process_ksm_rmap_items": _sum_process_ksm_stat(data, "ksm_rmap_items"),
        "process_ksm_zero_pages": _sum_process_ksm_stat(data, "ksm_zero_pages"),
        "process_ksm_profit_bytes": _sum_process_ksm_stat(data, "ksm_process_profit"),
        "process_ksm_mergeable_clones": _count_process_ksm_flag(data, "ksm_mergeable"),
        "process_ksm_merge_any_clones": _count_process_ksm_flag(data, "ksm_merge_any"),
        "cgroup_memory": _cgroup_memory_summary(data),
        "ksm_counter_deltas": _counter_deltas(data),
        "ksmd_cpu_ticks_delta": telemetry.get("ksmd_cpu_ticks_delta"),
        "ksm_telemetry_scope": telemetry.get("scope"),
        "ksm_run_at_result": data.get("ksm_run"),
        "baseline_process_pss_kib": _sum_baseline_memory(data, "pss_kib"),
        "baseline_process_ksm_kib": _sum_baseline_memory(data, "ksm_kib"),
        "baseline_process_ksm_rmap_items": _sum_baseline_ksm_stat(data, "ksm_rmap_items"),
        "baseline_process_ksm_merging_pages": _sum_baseline_ksm_stat(data, "ksm_merging_pages"),
        "baseline_process_ksm_zero_pages": _sum_baseline_ksm_stat(data, "ksm_zero_pages"),
        "baseline_process_ksm_profit_bytes": _sum_baseline_ksm_stat(data, "ksm_process_profit"),
        "baseline_process_ksm_mergeable_vms": _count_baseline_ksm_flag(data, "ksm_mergeable"),
        "baseline_process_ksm_merge_any_vms": _count_baseline_ksm_flag(data, "ksm_merge_any"),
    }


def summarize(control_path: Path, ksm_path: Path) -> dict[str, Any]:
    control = read_probe(control_path)
    with_ksm = read_probe(ksm_path)
    comparison_fields = (
        ("clone count", control.get("clones", {}).get("count"), with_ksm.get("clones", {}).get("count")),
        ("guest RAM MiB", control.get("guest_ram_mib"), with_ksm.get("guest_ram_mib")),
        ("divergence pages", control.get("ram_divergence_pages"), with_ksm.get("ram_divergence_pages")),
        ("divergence scope", control.get("divergence_scope"), with_ksm.get("divergence_scope")),
        ("divergence all", control["divergence_all"], with_ksm["divergence_all"]),
        ("divergence content", control["divergence_content"], with_ksm["divergence_content"]),
        ("settle seconds", control["settle_secs"], with_ksm["settle_secs"]),
        ("guest provenance", control.get("guest"), with_ksm.get("guest")),
        ("QEMU version", control.get("qemu_version"), with_ksm.get("qemu_version")),
        ("kernel version", control.get("kernel_version"), with_ksm.get("kernel_version")),
    )
    control_host = control["host"]
    ksm_host = with_ksm["host"]
    host_fields = (
        ("kernel version", control_host.get("kernel_version"), ksm_host.get("kernel_version")),
        ("page size", control_host.get("page_size_bytes"), ksm_host.get("page_size_bytes")),
        ("KVM accessibility", control_host.get("kvm", {}).get("accessible"), ksm_host.get("kvm", {}).get("accessible")),
    )
    mismatches = [
        f"{name}: control={left!r}, with_ksm={right!r}"
        for name, left, right in comparison_fields
        if left != right
    ]
    host_mismatches = [
        f"{name}: control={left!r}, with_ksm={right!r}"
        for name, left, right in host_fields
        if left != right
    ]
    if host_mismatches:
        raise ValueError("probe runs have different host configuration: " + "; ".join(host_mismatches))
    if mismatches:
        raise ValueError("probe runs are not comparable: " + "; ".join(mismatches))
    control_run = control["ksm_run"]
    with_ksm_run = with_ksm["ksm_run"]
    pre_enabled = control_run == 1 and with_ksm_run == 1
    if not ((control_run == 0 and with_ksm_run == 1) or pre_enabled):
        raise ValueError(
            "probe runs have invalid ksm_run roles: "
            f"control={control_run!r}, with_ksm={with_ksm_run!r} "
            "(expected 0/1 or pre-enabled 1/1)"
        )
    control_summary = _run_summary(control, control_path, False)
    ksm_summary = _run_summary(with_ksm, ksm_path, True)
    return {
        "schema_version": 1,
        "experiment": "template-cow-versus-template-cow-plus-ksm",
        "status": "paired",
        "comparison_mode": "host-pre-enabled" if pre_enabled else "host-toggled",
        "configuration": {
            "clone_count": control["clones"]["count"],
            "guest_ram_mib": control["guest_ram_mib"],
            "divergence_pages": control["ram_divergence_pages"],
            "divergence_scope": control["divergence_scope"],
            "divergence_all": control["divergence_all"],
            "divergence_content": control["divergence_content"],
            "settle_secs": control["settle_secs"],
            "guest": control["guest"],
            "qemu_version": control["qemu_version"],
            "kernel_version": control["kernel_version"],
            "page_size_bytes": control_host["page_size_bytes"],
            "kvm_accessible": control_host["kvm"]["accessible"],
        },
        "counter_scope_warning": COUNTER_SCOPE_WARNING,
        "control": control_summary,
        "with_ksm": ksm_summary,
        "paired_cgroup_memory_differences_bytes": _paired_cgroup_differences(control_summary, ksm_summary),
    }


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        print(f"usage: {argv[0]} CONTROL_RESULT.json KSM_RESULT.json OUTPUT.json", file=sys.stderr)
        return 2
    try:
        result = summarize(Path(argv[1]), Path(argv[2]))
        Path(argv[3]).write_text(json.dumps(result, indent=2) + "\n")
    except (OSError, ValueError) as error:
        print(f"KSM summary error: {error}", file=sys.stderr)
        return 1
    print(argv[3])
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
