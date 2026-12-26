#!/usr/bin/env python3
"""Sample host memory that is not charged to the user slice while probe VMs run.

At 5 Hz this records, in kB:

  H = MemTotal - MemFree from /proc/meminfo
  C = sum of memory.current over the direct children of /sys/fs/cgroup/user.slice
  U = H - C

U also contains charges held by other top-level cgroups (system.slice,
init.scope, ...), because C covers only the user slice. Those charges are
recorded separately as `other_top_level_kb` so their movement can be checked.
If any user-slice child cannot be read, its error is recorded and C and U are
null for that sample; a partial sum is never reported as C.

Without --execute the tool prints its plan and launches nothing.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable

ROOT = Path(__file__).resolve().parents[2]
RUN_PROBE = ROOT / "experiments/cgroup/run-probe.sh"
CGROUP_ROOT = Path("/sys/fs/cgroup")
USER_SLICE = CGROUP_ROOT / "user.slice"
INTERVAL_SECS = 0.2
TRIM_SECS = 2.0
MIN_AVAILABLE_KB = 6_291_456
MAX_SETTLE_SECS = 300
STOP_TIMEOUT_SECS = 120
# The probe names each VM's serial socket after its role: baseline-000, clone-000.
VM_SOCKET = re.compile(r"/(baseline|clone)-\d+\.serial\.sock")
VM_ROLES = {"baseline": "baseline VMs", "clone": "restored clones"}


class Refused(Exception):
    """A precondition failed, so no probe may be launched."""


def parse_meminfo(text: str) -> dict[str, int]:
    fields = {}
    for line in text.splitlines():
        name, separator, rest = line.partition(":")
        parts = rest.split()
        if separator and len(parts) == 2 and parts[1] == "kB":
            fields[name] = int(parts[0])
    for name in ("MemTotal", "MemFree", "MemAvailable"):
        if name not in fields:
            raise ValueError(f"{name} missing from meminfo")
    return fields


def read_children(parent: Path) -> dict[str, int | str]:
    """Map each direct child cgroup to memory.current in bytes, or an error string."""
    try:
        children = sorted(path for path in parent.iterdir() if path.is_dir())
    except OSError as error:
        return {str(parent): f"error: {error}"}
    values: dict[str, int | str] = {}
    for child in children:
        path = child / "memory.current"
        try:
            values[str(path)] = int(path.read_text())
        except (OSError, ValueError) as error:
            values[str(path)] = f"error: {error}"
    return values


def read_cgroups() -> dict[str, dict[str, int | str]]:
    top_level = read_children(CGROUP_ROOT)
    top_level.pop(str(USER_SLICE / "memory.current"), None)
    return {"user_slice": read_children(USER_SLICE), "other": top_level}


def read_qemu_processes() -> dict[int, str]:
    """Return the command line of every running qemu-system process."""
    found = {}
    for path in Path("/proc").glob("[0-9]*/cmdline"):
        try:
            argv = path.read_bytes().decode(errors="replace").split("\0")
        except OSError:
            continue  # The process exited during the scan.
        if os.path.basename(argv[0]).startswith("qemu-system"):
            found[int(path.parent.name)] = " ".join(argv).strip()
    return found


def launch_process(command: list[str], log: Path) -> subprocess.Popen[bytes]:
    with log.open("wb") as stream:
        # A separate session lets stop_process signal the wrapper and its children together.
        return subprocess.Popen(
            command, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=stream,
            stderr=subprocess.STDOUT, start_new_session=True,
        )


def stop_process(process: Any) -> None:
    """Interrupt a running probe as Ctrl-C would, so DenseVM and the wrapper clean up."""
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGINT)
        process.wait(timeout=STOP_TIMEOUT_SECS)


@dataclass
class Host:
    """Every host access the tool makes; tests replace these functions."""

    meminfo: Callable[[], str] = lambda: Path("/proc/meminfo").read_text()
    ksm_run: Callable[[], str] = lambda: Path("/sys/kernel/mm/ksm/run").read_text()
    cgroups: Callable[[], dict[str, dict[str, int | str]]] = read_cgroups
    qemu_processes: Callable[[], dict[int, str]] = read_qemu_processes
    launch: Callable[[list[str], Path], Any] = launch_process
    stop: Callable[[Any], None] = stop_process
    clock: Callable[[], float] = time.monotonic
    sleep: Callable[[float], None] = time.sleep


def check_preconditions(host: Host) -> None:
    """Raise Refused unless a probe may start. No probe of ours is running at this point."""
    problems = []
    try:
        available = parse_meminfo(host.meminfo())["MemAvailable"]
        if available < MIN_AVAILABLE_KB:
            problems.append(f"MemAvailable {available} kB is below {MIN_AVAILABLE_KB} kB")
    except (OSError, ValueError) as error:
        problems.append(f"cannot read MemAvailable: {error}")
    try:
        ksm = host.ksm_run().strip()
        if ksm != "0":
            problems.append(f"KSM run is {ksm!r}, expected '0'")
    except OSError as error:
        problems.append(f"cannot read KSM state: {error}")
    pids = sorted(host.qemu_processes())
    if pids:
        problems.append(f"qemu-system already running: pid {', '.join(map(str, pids))}")
    if problems:
        raise Refused("; ".join(problems))


def _sum_kb(values: dict[str, int | str]) -> float | None:
    numbers = [value for value in values.values() if isinstance(value, int)]
    if not numbers or len(numbers) != len(values):
        return None
    return sum(numbers) / 1024


def take_sample(host: Host, scratch: Path | None = None) -> dict[str, Any]:
    """Take one sample. VMs whose command line names `scratch` belong to this probe."""
    now = host.clock()
    memory = parse_meminfo(host.meminfo())
    cgroups = host.cgroups()
    used = memory["MemTotal"] - memory["MemFree"]
    charged = _sum_kb(cgroups["user_slice"])
    vms = dict.fromkeys(VM_ROLES, 0)
    foreign = 0
    for command in host.qemu_processes().values():
        if scratch is None or f"{scratch}/" not in command:
            foreign += 1
        elif match := VM_SOCKET.search(command):
            vms[match[1]] += 1
    return {
        "t": now,
        "epoch": time.time(),
        "mem_total_kb": memory["MemTotal"],
        "mem_free_kb": memory["MemFree"],
        "mem_available_kb": memory["MemAvailable"],
        "h_kb": used,
        "c_kb": charged,
        "u_kb": None if charged is None else used - charged,
        "other_top_level_kb": _sum_kb(cgroups["other"]),
        "cgroup_bytes": cgroups,
        "vms": vms,
        "foreign_qemu": foreign,
    }


def sample_while(
    host: Host, running: Callable[[], bool], record: Callable[[dict[str, Any]], None],
    scratch: Path | None = None,
) -> tuple[float, float]:
    """Sample at 5 Hz while `running()` holds; return the start and end timestamps."""
    start = due = host.clock()
    while running():
        record(take_sample(host, scratch))
        # After an overrun, resume from now instead of sampling in a burst.
        due = max(due + INTERVAL_SECS, host.clock())
        host.sleep(max(0.0, due - host.clock()))
    return start, host.clock()


def vm_window(samples: list[dict[str, Any]], role: str, count: int) -> tuple[float, float] | None:
    """Return the longest unbroken run of samples with exactly `count` VMs of `role` alive."""
    best = current = None
    for sample in samples:
        if sample["vms"][role] != count:
            current = None
            continue
        current = (current[0] if current else sample["t"], sample["t"])
        if best is None or current[1] - current[0] > best[1] - best[0]:
            best = current
    return best


def window_stats(
    samples: list[dict[str, Any]], window: tuple[float, float] | None, trim: float = TRIM_SECS
) -> dict[str, Any]:
    """Return the median and range of U in `window` after trimming both ends."""
    if window is None:
        return {"status": "unmeasured", "reason": "the requested VM count was never observed"}
    start, end = window
    inside = [s for s in samples if start + trim <= s["t"] <= end - trim]
    values = [s["u_kb"] for s in inside if s["u_kb"] is not None]
    stats: dict[str, Any] = {
        "start": start,
        "end": end,
        "samples": len(values),
        "samples_without_u": len(inside) - len(values),
        "samples_with_foreign_qemu": sum(s["foreign_qemu"] > 0 for s in inside),
    }
    if not values:
        reason = (
            "no sample in the window has a readable user-slice sum" if inside
            else f"{end - start:.1f} s window has no samples after trimming {trim:g} s per end"
        )
        return {"status": "unmeasured", "reason": reason, **stats}
    others = [s["other_top_level_kb"] for s in inside if s["other_top_level_kb"] is not None]
    return {
        "status": "measured",
        "median_u_kb": statistics.median(values),
        "min_u_kb": min(values),
        "max_u_kb": max(values),
        "median_other_top_level_kb": statistics.median(others) if others else None,
        **stats,
    }


def delta(after: dict[str, Any], before: dict[str, Any], key: str = "median_u_kb") -> float | None:
    if after.get(key) is None or before.get(key) is None:
        return None
    return after[key] - before[key]


def detection_limit(idles: list[dict[str, Any]]) -> float | None:
    """Return the largest absolute change in median U between consecutive idle windows."""
    changes = [delta(after, before) for before, after in zip(idles, idles[1:])]
    known = [abs(change) for change in changes if change is not None]
    return max(known) if known else None


def summarize(idles: list[dict[str, Any]], probes: list[dict[str, Any]]) -> dict[str, Any]:
    """Compare each probe's VM windows with the idle window immediately before it."""
    limit = detection_limit(idles)
    rows = []
    for index, probe in enumerate(probes):
        before = idles[index]
        row = {**probe, "windows": {}}
        for role, stats in probe["windows"].items():
            change = delta(stats, before)
            row["windows"][role] = {
                **stats,
                "delta_u_kb": change,
                "delta_other_top_level_kb": delta(stats, before, "median_other_top_level_kb"),
                "exceeds_detection_limit": (
                    None if change is None or limit is None else abs(change) > limit
                ),
            }
        rows.append(row)
    return {
        "detection_limit_kb": limit,
        "idle_to_idle_delta_u_kb": [delta(b, a) for a, b in zip(idles, idles[1:])],
        "idle_windows": idles,
        "probes": rows,
    }


def schedule(counts: list[int], blocks: int) -> list[tuple[int, int]]:
    """Return (block, count) pairs, reversing the count order in every second block."""
    return [
        (block, count)
        for block in range(1, blocks + 1)
        for count in (counts if block % 2 else counts[::-1])
    ]


def probe_command(scratch: Path, count: int, settle_secs: int) -> list[str]:
    command = [
        str(RUN_PROBE), "--out", str(scratch), "--count", str(count), "--skip-guest-oom",
        "--divergence-percent", "0", "--vcpus", "1", "--ram-mib", "128",
    ]
    return command + (["--settle-secs", str(settle_secs)] if settle_secs else [])


def _number(value: float | None) -> str:
    return "UNKNOWN" if value is None else f"{value:,.0f}"


def render_text(summary: dict[str, Any]) -> str:
    lines = [
        "# Host memory outside the user slice",
        "",
        f"Status: **{summary['status']}**; {summary['probes_completed']}/"
        f"{summary['probes_requested']} probes completed.",
    ]
    if summary["error"]:
        lines.append(f"Stopped early: {summary['error']}")
    lines += [
        "",
        "`U = (MemTotal - MemFree) - C`, where `C` sums `memory.current` over the direct",
        "children of `/sys/fs/cgroup/user.slice`. Delta U is the median U while all N VMs",
        "were alive minus the median U in the idle window before that probe, with 2 s",
        "trimmed from each end of both windows.",
        "",
        "Detection limit (largest absolute idle-to-idle delta U): "
        f"**{_number(summary['detection_limit_kb'])} kB**.",
        "",
        "| Block | VMs | Window | Samples | Median U (kB) | U range (kB) | Delta U (kB) "
        "| Delta other top-level cgroups (kB) | Exceeds limit |",
        "| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- |",
    ]
    unmeasured = []
    for probe in summary["probes"]:
        for role, stats in probe["windows"].items():
            exceeds = {None: "UNKNOWN", True: "yes", False: "no"}[stats["exceeds_detection_limit"]]
            measured = stats["status"] == "measured"
            low, high = _number(stats.get("min_u_kb")), _number(stats.get("max_u_kb"))
            lines.append(
                f"| {probe['block']} | {probe['count']} | {VM_ROLES[role]} "
                f"| {stats.get('samples', 0)} | {_number(stats.get('median_u_kb'))} "
                f"| {f'{low} to {high}' if measured else 'UNKNOWN'} "
                f"| {_number(stats['delta_u_kb'])} "
                f"| {_number(stats['delta_other_top_level_kb'])} | {exceeds} |"
            )
            if not measured:
                unmeasured.append(
                    f"- Block {probe['block']}, {probe['count']} VMs, {VM_ROLES[role]}: "
                    f"{stats['reason']}."
                )
    if unmeasured:
        lines += ["", "Unmeasured windows:", "", *unmeasured]
    lines += [
        "",
        "Limits: U includes charges in other top-level cgroups such as `system.slice`,",
        "so a delta U is uncharged memory only as far as the other-cgroup delta is near",
        "zero. Unrelated host activity also moves U. A delta below the detection limit is",
        "inconclusive, not evidence of zero cost.",
        "",
    ]
    return "\n".join(lines)


def execute(args: argparse.Namespace, host: Host) -> dict[str, Any]:
    """Run the schedule and return the summary, including after an early stop."""
    steps = schedule(args.counts, args.blocks)
    idles: list[dict[str, Any]] = []
    probes: list[dict[str, Any]] = []
    error = None

    with (args.out / "samples.jsonl").open("x") as stream:

        def run_phase(
            label: str, running: Callable[[], bool], scratch: Path | None = None
        ) -> tuple[list[dict[str, Any]], tuple[float, float]]:
            samples: list[dict[str, Any]] = []

            def record(sample: dict[str, Any]) -> None:
                samples.append(sample)
                stream.write(json.dumps({"phase": label, **sample}) + "\n")
                stream.flush()

            return samples, sample_while(host, running, record, scratch)

        def run_idle() -> None:
            deadline = host.clock() + args.null_secs
            samples, window = run_phase(f"idle-{len(idles):02d}", lambda: host.clock() < deadline)
            idles.append(window_stats(samples, window))

        try:
            for block, count in steps:
                run_idle()
                check_preconditions(host)
                label = f"block-{block:02d}-count-{count:02d}"
                scratch = args.scratch_root / f"densevm-host-memory-{os.getpid()}-{label}"
                command = probe_command(scratch, count, args.settle_secs)
                print(f"{label}: {' '.join(command)}", flush=True)
                process = host.launch(command, args.out / f"{label}.log")
                try:
                    samples, _ = run_phase(label, lambda: process.poll() is None, scratch)
                finally:
                    host.stop(process)
                exit_code = process.poll()
                result = scratch / "result.json"
                if result.is_file():
                    shutil.copyfile(result, args.out / f"{label}.json")
                probes.append({
                    "block": block,
                    "count": count,
                    "command": command,
                    "exit_code": exit_code,
                    "windows": {
                        role: window_stats(samples, vm_window(samples, role, count))
                        for role in VM_ROLES
                    },
                })
                if exit_code != 0:
                    error = f"{label} exited {exit_code}; scratch files kept at {scratch}"
                    break
                if scratch.exists():
                    shutil.rmtree(scratch)
            else:
                run_idle()
        except (Refused, OSError, ValueError, subprocess.TimeoutExpired) as failure:
            error = str(failure)
        except KeyboardInterrupt:
            error = "interrupted"

    completed = sum(probe["exit_code"] == 0 for probe in probes)
    return {
        "schema_version": 1,
        "status": "complete" if error is None and completed == len(steps) else "incomplete",
        "error": error,
        "counts": args.counts,
        "blocks": args.blocks,
        "null_secs": args.null_secs,
        "settle_secs": args.settle_secs,
        "sample_interval_secs": INTERVAL_SECS,
        "trim_secs": TRIM_SECS,
        "kernel": os.uname().release,
        "charged_cgroups": f"{USER_SLICE}/*/memory.current",
        "probes_requested": len(steps),
        "probes_completed": completed,
        **summarize(idles, probes),
    }


def print_plan(args: argparse.Namespace, host: Host) -> None:
    steps = schedule(args.counts, args.blocks)
    print("Plan only; nothing is launched without --execute.")
    print(f"Output: {args.out}")
    print(f"Idle sampling: {len(steps) + 1} windows of {args.null_secs} s, one around each probe")
    for block, count in steps:
        scratch = args.scratch_root / f"densevm-host-memory-PID-block-{block:02d}-count-{count:02d}"
        print(f"  block {block}: {' '.join(probe_command(scratch, count, args.settle_secs))}")
    if args.settle_secs <= TRIM_SECS:
        print(
            "Warning: the clone window may be shorter than the 4 s that trimming removes; "
            "--settle-secs N holds the clones for about 2N s longer."
        )
    try:
        check_preconditions(host)
        print("Preconditions: met now")
    except Refused as refusal:
        print(f"Preconditions: --execute would be refused now: {refusal}")


def parse_counts(text: str) -> list[int]:
    try:
        counts = [int(part) for part in text.split(",")]
    except ValueError:
        raise argparse.ArgumentTypeError("must be comma-separated integers") from None
    if min(counts) < 2 or len(set(counts)) != len(counts):
        raise argparse.ArgumentTypeError("must be distinct integers of at least 2")
    return counts


def main(argv: list[str] | None = None, host: Host | None = None) -> int:
    host = host or Host()
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--out", type=Path, required=True, help="new output directory")
    parser.add_argument("--counts", type=parse_counts, default=[8, 16], help="default: 8,16")
    parser.add_argument("--blocks", type=int, default=6)
    parser.add_argument("--null-secs", type=int, default=60, help="length of each idle window")
    parser.add_argument(
        "--settle-secs", type=int, default=0,
        help="forwarded to the probe when nonzero; holds clones before each of two snapshots",
    )
    parser.add_argument(
        "--scratch-root", type=Path, default=Path.home(),
        help="existing disk-backed directory for temporary VM files (default: home directory)",
    )
    parser.add_argument("--execute", action="store_true", help="run the plan instead of printing it")
    args = parser.parse_args(argv)
    args.out = args.out.resolve()
    # DenseVM canonicalizes its output path, and VMs are recognized by that path.
    args.scratch_root = args.scratch_root.resolve()
    if args.out.exists():
        parser.error(f"output path already exists: {args.out}")
    if args.blocks < 1:
        parser.error("--blocks must be at least 1")
    if args.null_secs <= 2 * TRIM_SECS:
        parser.error(f"--null-secs must exceed the {2 * TRIM_SECS:g} s removed by trimming")
    if not 0 <= args.settle_secs <= MAX_SETTLE_SECS:
        parser.error(f"--settle-secs must be 0..{MAX_SETTLE_SECS}")
    if not args.scratch_root.is_dir():
        parser.error(f"scratch root must be an existing directory: {args.scratch_root}")

    if not args.execute:
        print_plan(args, host)
        return 0
    try:
        check_preconditions(host)
    except Refused as refusal:
        print(f"refusing to run: {refusal}", file=sys.stderr)
        return 3

    args.out.mkdir(parents=True)
    summary = execute(args, host)
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    text = render_text(summary)
    (args.out / "summary.md").write_text(text)
    print(text)
    return 0 if summary["status"] == "complete" else 1


if __name__ == "__main__":
    raise SystemExit(main())
