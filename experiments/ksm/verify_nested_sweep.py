#!/usr/bin/env python3
"""Read-only verifier for a saved nested-KVM KSM divergence sweep."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import tarfile
import tempfile
from pathlib import Path, PurePosixPath
from typing import Any

EXPECTED_PERCENTAGES = (0, 5, 10, 25, 50, 100)
EXPECTED_KSM_TUNING = {"run": 0, "pages_to_scan": 100, "sleep_millisecs": 20}
EXPECTED_PILOT_SHA256 = (
    "925ee9242f81acc464bb4dcd7bb70cf05b5113d1c8ddf61a00b2e0289a8e83ce"
)
ISOLATION_FLAGS = (
    "divergence_all_verified",
    "template_ram_unchanged",
    "surviving_clones_verified",
    "backing_verified",
    "ram_isolation",
    "disk_isolation",
    "full_disk_isolation",
)
COUNTERS = ("pages_shared", "pages_sharing", "pages_unshared", "pages_volatile")


def _read_json(path: Path, errors: list[str]) -> Any | None:
    try:
        return json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        errors.append(f"cannot read JSON {path}: {error}")
        return None


def _integer(value: Any) -> bool:
    return type(value) is int


def _ksm_run(value: Any) -> int | None:
    if type(value) is int and value in (0, 1, 2):
        return value
    if isinstance(value, str) and value in ("0", "1", "2"):
        return int(value)
    return None


def _safe_relative(path_text: str) -> bool:
    path = PurePosixPath(path_text)
    return bool(path_text) and not path.is_absolute() and ".." not in path.parts


def _strip_source_paths(value: Any) -> Any:
    if isinstance(value, dict):
        return {
            key: _strip_source_paths(item)
            for key, item in value.items()
            if key != "source_result"
        }
    if isinstance(value, list):
        return [_strip_source_paths(item) for item in value]
    return value


def _pair_paths(run_dir: Path) -> tuple[Path, Path]:
    extracted = run_dir / "artifacts"
    if (extracted / "paired" / "comparison.json").is_file():
        return extracted, extracted / "paired"
    return run_dir, run_dir / "paired"


def _archive_path(sweep_root: Path, run_dir: Path) -> tuple[Path, bool]:
    local = run_dir / "guest-artifacts.tar.gz"
    if local.is_file():
        return local, True
    # The original 0% pilot predates the sweep folder and its archive is kept
    # beside the nested-ksm evidence. Its members are still checked against
    # the copied 0% manifest; the archive envelope itself was not attested.
    return sweep_root.parent / "guest-artifacts.tar.gz", False


def _verify_manifest_and_archive(
    sweep_root: Path,
    run_dir: Path,
    manifest: dict[str, Any] | None,
    errors: list[str],
) -> dict[str, Any]:
    if not isinstance(manifest, dict):
        errors.append(f"{run_dir}: SHA-256 manifest is not an object")
        manifest = {}
    for relative, expected in manifest.items():
        if not isinstance(relative, str) or not _safe_relative(relative):
            errors.append(f"{run_dir}: unsafe manifest path {relative!r}")
            continue
        if not isinstance(expected, str) or not re.fullmatch(r"[0-9a-f]{64}", expected):
            errors.append(f"{run_dir}: invalid SHA-256 for {relative}")
            continue
        path = run_dir.joinpath(*PurePosixPath(relative).parts)
        try:
            path.resolve().relative_to(run_dir.resolve())
            actual = hashlib.sha256(path.read_bytes()).hexdigest()
        except ValueError:
            errors.append(
                f"{run_dir}: manifest path escapes through a symlink: {relative}"
            )
            continue
        except OSError as error:
            errors.append(
                f"{run_dir}: manifest file {relative} is missing/unreadable: {error}"
            )
            continue
        if actual != expected:
            errors.append(f"{run_dir}: SHA-256 mismatch for {relative}")

    archive, archive_envelope_attested = _archive_path(sweep_root, run_dir)
    if not archive.is_file():
        errors.append(f"{run_dir}: guest-artifacts.tar.gz is missing")
        return {
            "archive": str(archive),
            "archive_envelope_attested": archive_envelope_attested,
            "members_checked": 0,
        }

    if archive_envelope_attested:
        expected_archive = manifest.get("guest-artifacts.tar.gz")
        if expected_archive is None:
            errors.append(f"{run_dir}: manifest does not hash guest-artifacts.tar.gz")
        elif hashlib.sha256(archive.read_bytes()).hexdigest() != expected_archive:
            errors.append(f"{run_dir}: SHA-256 mismatch for guest-artifacts.tar.gz")
    try:
        with tarfile.open(archive, mode="r:gz") as tar:
            members = tar.getmembers()
            names: set[str] = set()
            checked = 0
            for member in members:
                if not _safe_relative(member.name):
                    errors.append(f"{archive}: unsafe archive path {member.name!r}")
                    continue
                if member.name in names:
                    errors.append(f"{archive}: duplicate archive member {member.name}")
                    continue
                names.add(member.name)
                if member.issym() or member.islnk():
                    errors.append(
                        f"{archive}: links are not accepted as artifact members: {member.name}"
                    )
                    continue
                if not member.isfile():
                    continue
                stream = tar.extractfile(member)
                if stream is None:
                    errors.append(
                        f"{archive}: cannot read archive member {member.name}"
                    )
                    continue
                data = stream.read()
                digest = hashlib.sha256(data).hexdigest()
                candidates = (f"artifacts/{member.name}", member.name)
                expected = next(
                    (manifest[key] for key in candidates if key in manifest), None
                )
                if expected is None:
                    errors.append(
                        f"{run_dir}: archive member {member.name} has no SHA-256 manifest entry"
                    )
                elif digest != expected:
                    errors.append(
                        f"{run_dir}: archive member SHA-256 mismatch for {member.name}"
                    )
                else:
                    checked += 1
            required = {
                "context.json",
                "paired/run-status.json",
                "paired/comparison.json",
                "paired/template-cow/result.json",
                "paired/template-cow-plus-ksm/result.json",
            }
            missing = sorted(required - names)
            if missing:
                errors.append(
                    f"{archive}: missing required members: {', '.join(missing)}"
                )
            if checked < len(required):
                errors.append(
                    f"{archive}: too few required archive members passed manifest checks"
                )
            return {
                "archive": str(archive),
                "archive_envelope_attested": archive_envelope_attested,
                "members_checked": checked,
                "member_count": len(names),
            }
    except (OSError, tarfile.TarError, EOFError) as error:
        errors.append(f"{archive}: invalid/truncated guest artifact archive: {error}")
        return {
            "archive": str(archive),
            "archive_envelope_attested": archive_envelope_attested,
            "members_checked": 0,
        }


def _validate_numeric_probe(
    raw: dict[str, Any],
    label: str,
    percent: int,
    expected_pages: int,
    errors: list[str],
) -> None:
    prefix = f"{label} raw probe"
    count = (
        raw.get("clones", {}).get("count")
        if isinstance(raw.get("clones"), dict)
        else None
    )
    expected_numbers = {
        "clone count": count,
        "guest RAM MiB": raw.get("guest_ram_mib"),
        "divergence pages": raw.get("ram_divergence_pages"),
        "page size": raw.get("host", {}).get("page_size_bytes")
        if isinstance(raw.get("host"), dict)
        else None,
    }
    for field, value in expected_numbers.items():
        if not _integer(value) or value < 0:
            errors.append(f"{prefix}: {field} is not a nonnegative integer")
    if count != 2:
        errors.append(f"{prefix}: clone count is not 2")
    if raw.get("guest_ram_mib") != 256:
        errors.append(f"{prefix}: guest RAM is not 256 MiB")
    if raw.get("ram_divergence_pages") != expected_pages:
        errors.append(f"{prefix}: divergence page count does not match {percent}%")
    if raw.get("divergence_region_bytes") != 32 * 1024 * 1024:
        errors.append(f"{prefix}: divergence region is not 32 MiB")
    if raw.get("divergence_scope") != "clone A only":
        errors.append(f"{prefix}: divergence scope is not clone A only")
    if (
        not isinstance(raw.get("qemu_version"), str)
        or "11.0.5" not in raw["qemu_version"]
    ):
        errors.append(f"{prefix}: inner QEMU version mismatch")
    if (
        not isinstance(raw.get("kernel_version"), str)
        or raw.get("kernel_version") != "6.18.68-1-lts"
    ):
        errors.append(f"{prefix}: guest kernel version mismatch")
    host = raw.get("host")
    kvm = host.get("kvm") if isinstance(host, dict) else None
    if (
        not isinstance(host, dict)
        or not isinstance(kvm, dict)
        or kvm.get("accessible") is not True
    ):
        errors.append(f"{prefix}: KVM accessibility was not verified")
    if isinstance(host, dict) and host.get("page_size_bytes") != 4096:
        errors.append(f"{prefix}: page size is not 4096 bytes")
    run = _ksm_run(raw.get("ksm_run"))
    expected_run = 0 if label == "control" else 1
    if run != expected_run:
        errors.append(f"{prefix}: KSM run role is {run!r}, expected {expected_run}")
    for flag in ISOLATION_FLAGS:
        if raw.get(flag) is not True:
            errors.append(f"{prefix}: isolation check {flag} did not pass")
    template = raw.get("template")
    if not isinstance(template, dict):
        errors.append(f"{prefix}: missing template measurements")
    else:
        for field in (
            "memory_file_bytes",
            "memory_file_allocated_bytes",
            "memory_file_resident_bytes",
        ):
            value = template.get(field)
            if not _integer(value) or value < 0:
                errors.append(
                    f"{prefix}: template {field} is not a nonnegative integer"
                )
    telemetry = raw.get("ksm_telemetry")
    if not isinstance(telemetry, dict):
        errors.append(f"{prefix}: missing KSM telemetry")
        return
    for name in ("ksmd_cpu_ticks_delta",):
        if not _integer(telemetry.get(name)) or telemetry[name] < 0:
            errors.append(f"{prefix}: {name} is not a nonnegative integer")
    for boundary in ("counters_before", "counters_after"):
        counters = telemetry.get(boundary)
        if not isinstance(counters, dict):
            errors.append(f"{prefix}: missing {boundary}")
            continue
        for name in (*COUNTERS, "full_scans", "run"):
            if not _integer(counters.get(name)):
                errors.append(f"{prefix}: {boundary}.{name} is not an integer")
    snapshots = raw.get("snapshots")
    if not isinstance(snapshots, dict):
        errors.append(f"{prefix}: missing PSS snapshots")
        return
    for phase in ("before_divergence", "after_divergence"):
        clones = (
            snapshots.get(phase, {}).get("clones")
            if isinstance(snapshots.get(phase), dict)
            else None
        )
        if not isinstance(clones, list) or len(clones) != 2:
            errors.append(f"{prefix}: {phase} does not contain two clone samples")
            continue
        for clone_index, clone in enumerate(clones):
            for group in ("memory", "ram_mapping"):
                pss = (
                    clone.get(group, {}).get("pss_kib")
                    if isinstance(clone, dict)
                    else None
                )
                if not _integer(pss) or pss < 0:
                    errors.append(
                        f"{prefix}: {phase} clone {clone_index} {group}.pss_kib is invalid"
                    )


def _validate_run(
    sweep_root: Path,
    entry: dict[str, Any],
    expected_binary: str,
    inner_qemu: str,
    errors: list[str],
    summarize_path: Path,
) -> dict[str, Any]:
    percent = entry.get("divergence_percent")
    if not _integer(percent) or percent not in EXPECTED_PERCENTAGES:
        errors.append(f"accepted entry has invalid divergence_percent {percent!r}")
        return {"divergence_percent": percent, "status": "invalid"}
    attempt = entry.get("attempt_id")
    relative = entry.get("artifact_dir")
    if not isinstance(relative, str) or not _safe_relative(relative):
        errors.append(f"{percent}%: unsafe/missing artifact_dir")
        return {"divergence_percent": percent, "status": "invalid"}
    run_dir = (sweep_root / relative).resolve()
    try:
        run_dir.relative_to(sweep_root.resolve())
    except ValueError:
        errors.append(f"{percent}%: artifact_dir escapes the sweep directory")
        return {"divergence_percent": percent, "status": "invalid"}
    if not run_dir.is_dir():
        errors.append(f"{percent}%: artifact directory is missing: {relative}")
        return {"divergence_percent": percent, "status": "missing"}

    manifest = _read_json(run_dir / "sha256.json", errors)
    archive_report = _verify_manifest_and_archive(sweep_root, run_dir, manifest, errors)
    context_path = run_dir / "artifacts" / "context.json"
    if not context_path.is_file():
        context_path = run_dir / "context.json"
    context = _read_json(context_path, errors)
    _pair_root, paired_dir = _pair_paths(run_dir)
    status = _read_json(paired_dir / "run-status.json", errors)
    comparison = _read_json(paired_dir / "comparison.json", errors)
    control = _read_json(paired_dir / "template-cow" / "result.json", errors)
    with_ksm = _read_json(paired_dir / "template-cow-plus-ksm" / "result.json", errors)
    host_run = _read_json(run_dir / "host-run.json", errors)
    expected_pages = (8192 * percent + 50) // 100

    if entry.get("status") != "complete":
        errors.append(f"{percent}%: index accepted run is not marked complete")
    if entry.get("divergence_pages") != expected_pages:
        errors.append(
            f"{percent}%: index page count does not equal expected {expected_pages}"
        )
    if entry.get("clone_count") != 2 or entry.get("guest_ram_mib") != 256:
        errors.append(f"{percent}%: index guest count/RAM mismatch")
    if percent == 0:
        if attempt != "reused-baseline":
            errors.append("0%: expected reused-baseline provenance")
        attestation = _read_json(run_dir / "reuse-verification.json", errors)
        if (
            not isinstance(attestation, dict)
            or attestation.get("status") != "verified-reused-baseline"
        ):
            errors.append("0%: missing reused-baseline attestation")
        elif (
            attestation.get("binary_sha256") != expected_binary
            or attestation.get("inner_qemu") != inner_qemu
            or attestation.get("clone_count") != 2
            or attestation.get("guest_ram_mib") != 256
            or attestation.get("divergence_percent") != 0
        ):
            errors.append(
                "0%: reused-baseline attestation does not match the indexed config"
            )
        provenance = (
            "reused-baseline-attested; no attempt-specific run identity inferred"
        )
    else:
        if not isinstance(attempt, str) or not attempt.isdigit():
            errors.append(f"{percent}%: invalid attempt id")
        if not isinstance(context, dict) or context.get("attempt_id") != attempt:
            errors.append(f"{percent}%: context attempt id mismatch")
        if isinstance(context, dict) and context.get("divergence_percent") != percent:
            errors.append(f"{percent}%: context percentage mismatch")
        if isinstance(context, dict) and context.get("runner_exit_code") != 0:
            errors.append(f"{percent}%: guest runner exit code was not zero")
        provenance = "attempt-specific context and paired raw evidence"

    if not isinstance(context, dict):
        context = {}
    if context.get("kind") != "nested-kvm-guest-only":
        errors.append(f"{percent}%: nested guest provenance missing")
    if context.get("densevm_sha256") != expected_binary:
        errors.append(f"{percent}%: DenseVM binary SHA-256 mismatch")
    if context.get("qemu") != inner_qemu:
        errors.append(f"{percent}%: inner QEMU version mismatch")
    if context.get("kernel") != "6.18.68-1-lts":
        errors.append(f"{percent}%: guest kernel version mismatch")
    before = context.get("guest_ksm_before", {})
    after = context.get("guest_ksm_after", {})
    before = before if isinstance(before, dict) else {}
    after = after if isinstance(after, dict) else {}
    for label, values in (("before", before), ("after", after)):
        if {key: values.get(key) for key in EXPECTED_KSM_TUNING} != EXPECTED_KSM_TUNING:
            errors.append(
                f"{percent}%: guest KSM {label} run/tuning differs from expected"
            )
    if any(before.get(key) != after.get(key) for key in EXPECTED_KSM_TUNING):
        errors.append(f"{percent}%: guest KSM run/tuning was not restored")
    if context.get("guest_run_restored") is not True:
        errors.append(f"{percent}%: context does not attest KSM run restoration")

    if not isinstance(status, dict) or status.get("status") != "complete":
        errors.append(f"{percent}%: paired run-status is missing or incomplete")
    else:
        for key, expected in {
            "clone_count": 2,
            "divergence_percent": percent,
            "ksm_run_before": 0,
            "ksm_run_after_control": 0,
            "ksm_run_after_ksm": 0,
            "ksm_run_after_exit": 0,
        }.items():
            if status.get(key) != expected:
                errors.append(f"{percent}%: run-status {key} mismatch")
        if status.get("restored_to_initial") is not True:
            errors.append(f"{percent}%: run-status does not attest restoration")

    for label, raw in (("control", control), ("with_ksm", with_ksm)):
        if not isinstance(raw, dict):
            errors.append(f"{percent}%: missing {label} raw result")
            continue
        _validate_numeric_probe(raw, label, percent, expected_pages, errors)

    if isinstance(comparison, dict):
        cfg = comparison.get("configuration", {})
        cfg = cfg if isinstance(cfg, dict) else {}
        if comparison.get("status") != "paired":
            errors.append(f"{percent}%: comparison status is not paired")
        for key, expected in {
            "clone_count": 2,
            "guest_ram_mib": 256,
            "divergence_pages": expected_pages,
            "divergence_scope": "clone A only",
            "qemu_version": inner_qemu,
            "kernel_version": "6.18.68-1-lts",
            "page_size_bytes": 4096,
            "kvm_accessible": True,
        }.items():
            if cfg.get(key) != expected:
                errors.append(f"{percent}%: comparison configuration {key} mismatch")
        for label, expected_run in (("control", 0), ("with_ksm", 1)):
            arm = comparison.get(label)
            arm = arm if isinstance(arm, dict) else {}
            if _ksm_run(arm.get("ksm_run_at_result")) != expected_run:
                errors.append(f"{percent}%: comparison {label} arm KSM role mismatch")
        for label in ("control", "with_ksm"):
            arm = comparison.get(label, {})
            arm = arm if isinstance(arm, dict) else {}
            for metric in ("clone_pss_kib", "ram_mapping_pss_kib"):
                values = arm.get(metric, {})
                values = values if isinstance(values, dict) else {}
                if any(
                    not _integer(values.get(boundary)) or values[boundary] < 0
                    for boundary in ("before", "after")
                ):
                    errors.append(
                        f"{percent}%: comparison {label} {metric} is not numeric"
                    )
            deltas = arm.get("ksm_counter_deltas", {})
            deltas = deltas if isinstance(deltas, dict) else {}
            if any(not _integer(deltas.get(name)) for name in COUNTERS):
                errors.append(
                    f"{percent}%: comparison {label} KSM counter delta is not numeric"
                )
            if not _integer(arm.get("ksmd_cpu_ticks_delta")):
                errors.append(
                    f"{percent}%: comparison {label} ksmd tick delta is not numeric"
                )
    else:
        errors.append(f"{percent}%: missing comparison.json")

    if isinstance(host_run, dict):
        if (
            host_run.get("host_ksm_run_before") != "0"
            or host_run.get("host_ksm_run_after") != "0"
        ):
            errors.append(f"{percent}%: host KSM was not off before/after")
        if host_run.get("pilot_wrote_host_ksm") is not False:
            errors.append(f"{percent}%: host KSM write is not ruled out")
        if (
            host_run.get("outer_exit_code") != 0
            or host_run.get("outer_completed_marker") is not True
        ):
            errors.append(f"{percent}%: outer VM did not exit cleanly")
    else:
        errors.append(f"{percent}%: missing host-run.json")
    if entry.get("host_ksm_run_before") != 0 or entry.get("host_ksm_run_after") != 0:
        errors.append(f"{percent}%: index host KSM state is not 0/0")
    elapsed = entry.get("elapsed_seconds")
    if percent == 0:
        if elapsed is not None:
            errors.append("0%: reused baseline must not claim a new elapsed time")
    elif (
        not isinstance(elapsed, (int, float))
        or isinstance(elapsed, bool)
        or elapsed <= 0
    ):
        errors.append(f"{percent}%: elapsed_seconds is invalid")

    if isinstance(comparison, dict):
        index_metrics = (
            ("control_clone_pss_kib", "control", "clone_pss_kib"),
            ("ksm_clone_pss_kib", "with_ksm", "clone_pss_kib"),
            ("control_ram_pss_kib", "control", "ram_mapping_pss_kib"),
            ("ksm_ram_pss_kib", "with_ksm", "ram_mapping_pss_kib"),
            ("control_ksm_counter_deltas", "control", "ksm_counter_deltas"),
            ("ksm_counter_deltas", "with_ksm", "ksm_counter_deltas"),
            ("control_ksmd_cpu_ticks_delta", "control", "ksmd_cpu_ticks_delta"),
            ("ksmd_cpu_ticks_delta", "with_ksm", "ksmd_cpu_ticks_delta"),
            ("control_run", "control", "ksm_run_at_result"),
            ("ksm_run", "with_ksm", "ksm_run_at_result"),
        )
        for index_key, arm_key, metric_key in index_metrics:
            arm = comparison.get(arm_key)
            expected_value = arm.get(metric_key) if isinstance(arm, dict) else None
            actual_value = entry.get(index_key)
            if actual_value != expected_value:
                errors.append(
                    f"{percent}%: index {index_key} differs from paired comparison"
                )
            if isinstance(expected_value, dict) and any(
                not _integer(value) for value in expected_value.values()
            ):
                errors.append(
                    f"{percent}%: paired {arm_key}.{metric_key} has nonnumeric fields"
                )
        for index_key, arm_key in (
            ("control_ksm_full_scans_delta", "control"),
            ("ksm_full_scans_delta", "with_ksm"),
        ):
            raw = control if arm_key == "control" else with_ksm
            if isinstance(raw, dict):
                telemetry = raw.get("ksm_telemetry", {})
                counters_before = (
                    telemetry.get("counters_before", {})
                    if isinstance(telemetry, dict)
                    else {}
                )
                counters_after = (
                    telemetry.get("counters_after", {})
                    if isinstance(telemetry, dict)
                    else {}
                )
                before_scans = (
                    counters_before.get("full_scans")
                    if isinstance(counters_before, dict)
                    else None
                )
                after_scans = (
                    counters_after.get("full_scans")
                    if isinstance(counters_after, dict)
                    else None
                )
                if not _integer(before_scans) or not _integer(after_scans):
                    errors.append(f"{percent}%: raw full_scans delta is not numeric")
                else:
                    expected_value = after_scans - before_scans
                    if entry.get(index_key) != expected_value:
                        errors.append(
                            f"{percent}%: index {index_key} differs from raw counters"
                        )
        cfg = comparison.get("configuration")
        cfg = cfg if isinstance(cfg, dict) else {}
        if entry.get("qemu") != cfg.get("qemu_version"):
            errors.append(
                f"{percent}%: index QEMU version differs from paired comparison"
            )
        if entry.get("kernel") != cfg.get("kernel_version"):
            errors.append(
                f"{percent}%: index kernel version differs from paired comparison"
            )
        if entry.get("divergence_region_bytes") != 32 * 1024 * 1024:
            errors.append(f"{percent}%: index divergence region size is not 32 MiB")
        for key in ("guest_ksm_before", "guest_ksm_after"):
            expected_tuning = {
                name: before.get(name) if key.endswith("before") else after.get(name)
                for name in EXPECTED_KSM_TUNING
            }
            if entry.get(key) != expected_tuning:
                errors.append(f"{percent}%: index {key} differs from guest context")
        if (
            entry.get("guest_ksm_restored") is not True
            or entry.get("host_ksm_unchanged") is not True
        ):
            errors.append(
                f"{percent}%: index restoration/host-state flags are not true"
            )
        if (
            host_run
            and percent != 0
            and entry.get("elapsed_seconds") != host_run.get("elapsed_seconds")
        ):
            errors.append(
                f"{percent}%: indexed elapsed_seconds differs from host-run.json"
            )

    # The existing summarizer is the authority for the paired metrics. Compare
    # all values except source_result paths, which differ on guest and host.
    recomputed_match = False
    if control is not None and with_ksm is not None and isinstance(comparison, dict):
        with tempfile.TemporaryDirectory(prefix="densevm-nested-verify-") as temporary:
            output = Path(temporary) / "comparison.json"
            process = subprocess.run(
                [
                    "python3",
                    str(summarize_path),
                    str(paired_dir / "template-cow" / "result.json"),
                    str(paired_dir / "template-cow-plus-ksm" / "result.json"),
                    str(output),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            if process.returncode != 0:
                errors.append(
                    f"{percent}%: summarize.py failed: {process.stderr.strip()}"
                )
            else:
                recomputed = json.loads(output.read_text())
                recomputed_match = _strip_source_paths(
                    recomputed
                ) == _strip_source_paths(comparison)
                if not recomputed_match:
                    errors.append(
                        f"{percent}%: recomputed paired summary differs from comparison.json"
                    )
    else:
        errors.append(f"{percent}%: raw inputs for paired summary are missing")

    return {
        "divergence_percent": percent,
        "attempt_id": attempt,
        "status": "valid"
        if not any(error.startswith(f"{percent}%:") for error in errors)
        else "invalid",
        "provenance": provenance,
        "expected_pages": expected_pages,
        "recomputed_summary_matches": recomputed_match,
        "archive_manifest": archive_report,
    }


def verify_sweep(
    sweep_root: Path,
    *,
    required_percentages: tuple[int, ...] = EXPECTED_PERCENTAGES,
    summarize_path: Path | None = None,
) -> dict[str, Any]:
    """Validate an index and all accepted evidence without changing it."""
    sweep_root = sweep_root.resolve()
    errors: list[str] = []
    index = _read_json(sweep_root / "index.json", errors)
    if not isinstance(index, dict):
        return {"status": "invalid", "errors": errors, "runs": []}
    summarize_path = summarize_path or Path(__file__).with_name("summarize.py")
    accepted = index.get("accepted_runs")
    if not isinstance(accepted, list):
        errors.append("index accepted_runs is not a list")
        accepted = []
    seen_percent: set[int] = set()
    seen_attempts: set[str] = set()
    seen_dirs: set[str] = set()
    runs: list[dict[str, Any]] = []
    for entry in accepted:
        if not isinstance(entry, dict):
            errors.append("index contains a non-object accepted run")
            continue
        percent = entry.get("divergence_percent")
        attempt = entry.get("attempt_id")
        artifact_dir = entry.get("artifact_dir")
        if _integer(percent):
            if percent in seen_percent:
                errors.append(
                    f"index has duplicate accepted divergence point {percent}%"
                )
            seen_percent.add(percent)
        if isinstance(attempt, str):
            if attempt in seen_attempts:
                errors.append(f"index has duplicate accepted attempt id {attempt}")
            seen_attempts.add(attempt)
        if isinstance(artifact_dir, str):
            if artifact_dir in seen_dirs:
                errors.append(
                    f"index has duplicate accepted artifact directory {artifact_dir}"
                )
            seen_dirs.add(artifact_dir)
        runs.append(
            _validate_run(
                sweep_root,
                entry,
                str(index.get("pilot_binary_sha256", EXPECTED_PILOT_SHA256)),
                str(index.get("inner_qemu", "QEMU emulator version 11.0.5")),
                errors,
                summarize_path,
            )
        )
    missing = sorted(set(required_percentages) - seen_percent)
    extra = sorted(seen_percent - set(required_percentages))
    if missing:
        errors.append(f"index is missing required divergence points: {missing}")
    if extra:
        errors.append(f"index has unexpected accepted divergence points: {extra}")

    nonaccepted_ids: set[str] = set()
    preserved: list[dict[str, Any]] = []
    for category in ("failed_or_missing_attempts", "non_primary_attempts"):
        values = index.get(category, [])
        if not isinstance(values, list):
            errors.append(f"index {category} is not a list")
            continue
        for item in values:
            if not isinstance(item, dict):
                errors.append(f"index {category} contains a non-object entry")
                continue
            attempt = item.get("attempt_id")
            if isinstance(attempt, str):
                if attempt in seen_attempts or attempt in nonaccepted_ids:
                    errors.append(
                        f"attempt {attempt} is duplicated or also marked accepted"
                    )
                nonaccepted_ids.add(attempt)
            status = item.get("status")
            if status == "complete":
                errors.append(
                    f"{category}: non-primary attempt {attempt} is incorrectly marked accepted"
                )
            preserved.append({"category": category, **item})

    return {
        "status": "valid-with-preserved-nonaccepted-attempts"
        if not errors
        else "invalid",
        "sweep_root": str(sweep_root),
        "accepted_run_count": len(runs),
        "accepted_percentages": sorted(seen_percent),
        "runs": runs,
        "preserved_nonaccepted_attempts": preserved,
        "errors": errors,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sweep", type=Path, help="directory containing index.json")
    parser.add_argument(
        "--allow-subset",
        action="store_true",
        help="validate only listed accepted runs (intended for fixtures/incomplete research sets)",
    )
    args = parser.parse_args()
    required = () if args.allow_subset else EXPECTED_PERCENTAGES
    report = verify_sweep(args.sweep, required_percentages=required)
    print(json.dumps(report, indent=2))
    return 0 if report["status"] != "invalid" else 1


if __name__ == "__main__":
    raise SystemExit(main())
