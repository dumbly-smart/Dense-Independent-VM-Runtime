#!/usr/bin/env python3
"""Write-drop trials for template-tree publish_atomically on a dm-flakey device.

Subcommands:
  make-control  copy probe.py with its two os.fsync calls disabled (repo file is not edited)
  publish       publish synthetic artifacts in a loop, recording an attempt and an ack per publish
  check         verify acknowledged and visible publications after a simulated crash
  run           orchestrate trials against an existing dm-flakey device, then tear down

The trial protocol follows the work order: setup and mount on dv26flk, publish in a loop,
cut writes after a seeded 1-5 s delay, kill the publisher, unmount, restore the pass-through
table, remount, check, unmount, run e2fsck -fn, remount for the next trial.
"""

import argparse
import difflib
import hashlib
import importlib.util
import json
import os
import random
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

PAYLOAD_NAME = "payload.bin"
MANIFEST_NAME = "manifest.json"
PART_NAMES = ("parts/a.bin", "parts/b.bin")
PART_BYTES = 4096
PAYLOAD_MIN_BYTES = 4096
PAYLOAD_MAX_BYTES = 32768
MAX_ARTIFACTS_PER_TRIAL = 1_000_000  # publisher is killed at the cut; this only bounds a runaway loop
SEED_BASE = 20261226
CONTROL_SEED_OFFSET = 1000
DM_NAME = "dv26flk"
DM_DEV = f"/dev/mapper/{DM_NAME}"
TRIALS_PER_MODE = 20
DELAY_RANGE_S = (1.0, 5.0)
PYTHON_ISOLATED = [sys.executable, "-I", "-B"]
SCRIPT = Path(__file__).resolve()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def load_probe(path: Path):
    spec = importlib.util.spec_from_file_location("probe_under_test", str(path))
    if spec is None or spec.loader is None:
        raise SystemExit(f"cannot load probe module from {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# ---------------------------------------------------------------- make-control

def make_control(source: Path, destination: Path, diff_out: Path | None) -> dict:
    original = source.read_text()
    count = original.count("os.fsync(")
    if count != 2:
        raise SystemExit(f"expected exactly 2 os.fsync calls in {source}, found {count}")
    patched = original.replace("os.fsync(", "(lambda _fd: None)(")
    with destination.open("x") as handle:
        handle.write(patched)
    diff = "".join(
        difflib.unified_diff(
            original.splitlines(keepends=True),
            patched.splitlines(keepends=True),
            fromfile=str(source),
            tofile=str(destination),
        )
    )
    if diff_out is not None:
        with diff_out.open("x") as handle:
            handle.write(diff)
    return {"source": str(source), "destination": str(destination), "replaced_fsync_calls": count,
            "destination_sha256": sha256_file(destination)}


# ---------------------------------------------------------------- publish

def _open_new(path: Path) -> int:
    return os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)


def publish(args: argparse.Namespace) -> int:
    probe = load_probe(Path(args.probe))
    rng = random.Random(args.seed)
    parent = Path(args.parent)
    ack_fd = _open_new(Path(args.ack))
    attempt_fd = _open_new(Path(args.attempts))
    try:
        for index in range(args.max_artifacts):
            name = f"artifact-{index:05d}"
            size = rng.randint(PAYLOAD_MIN_BYTES, PAYLOAD_MAX_BYTES)
            payload = rng.randbytes(size)
            parts = {part: rng.randbytes(PART_BYTES) for part in PART_NAMES}
            payload_sha = sha256_bytes(payload)
            manifest = {
                "schema_version": 1,
                "name": name,
                "payload_bytes": size,
                "payload_sha256": payload_sha,
                "parts_sha256": {part: sha256_bytes(data) for part, data in parts.items()},
            }
            attempt = {
                "index": index,
                "name": name,
                "payload_bytes": size,
                "payload_sha256": payload_sha,
                "attempt_start_ns": time.time_ns(),
            }
            os.write(attempt_fd, (json.dumps(attempt, sort_keys=True) + "\n").encode())

            def build(staging: Path, payload=payload, parts=parts, manifest=manifest) -> dict:
                (staging / "parts").mkdir()
                (staging / PAYLOAD_NAME).write_bytes(payload)
                for part, data in parts.items():
                    (staging / part).write_bytes(data)
                (staging / MANIFEST_NAME).write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
                return {"name": manifest["name"], "payload_sha256": manifest["payload_sha256"]}

            probe.publish_atomically(parent / name, build)
            ack = {"index": index, "name": name, "payload_sha256": payload_sha, "ack_ns": time.time_ns()}
            os.write(ack_fd, (json.dumps(ack, sort_keys=True) + "\n").encode())
            os.fsync(ack_fd)
    finally:
        os.close(attempt_fd)
        os.close(ack_fd)
    return 0


# ---------------------------------------------------------------- check

def _read_jsonl(path: Path) -> tuple[list[dict], bool]:
    """Return complete JSON lines; a trailing line without newline is reported, not counted."""
    if not path.exists():
        return [], False
    raw = path.read_bytes()
    partial = bool(raw) and not raw.endswith(b"\n")
    lines = raw.split(b"\n")
    if partial:
        lines = lines[:-1]
    else:
        lines = lines[:-1] if lines and lines[-1] == b"" else lines
    return [json.loads(line) for line in lines if line], partial


def inspect_artifact(path: Path) -> tuple[bool, str | None, dict | None]:
    if path.is_symlink() or not path.is_dir():
        return False, "final name is not a directory", None
    manifest_path = path / MANIFEST_NAME
    if not manifest_path.is_file():
        return False, "manifest missing", None
    try:
        manifest = json.loads(manifest_path.read_text())
    except (OSError, ValueError):
        return False, "manifest unreadable", None
    if manifest.get("name") != path.name:
        return False, "manifest name mismatch", manifest
    payload = path / PAYLOAD_NAME
    if not payload.is_file():
        return False, "payload missing", manifest
    if payload.stat().st_size != manifest["payload_bytes"]:
        return False, "payload size mismatch", manifest
    if sha256_file(payload) != manifest["payload_sha256"]:
        return False, "payload sha256 mismatch", manifest
    for part, expected in manifest["parts_sha256"].items():
        part_path = path / part
        if not part_path.is_file() or sha256_file(part_path) != expected:
            return False, f"part {part} missing or mismatched", manifest
    return True, None, manifest


def check(args: argparse.Namespace) -> dict:
    parent = Path(args.parent)
    cut_ns = int(args.cut_ns)
    acks, ack_partial = _read_jsonl(Path(args.ack))
    attempts, attempts_partial = _read_jsonl(Path(args.attempts))
    attempted = {attempt["name"] for attempt in attempts}
    acked = {ack["name"] for ack in acks}

    violations: list[dict] = []
    visible_final = []
    staging_leftovers = []
    entries = sorted(parent.iterdir()) if parent.is_dir() else []
    if not parent.is_dir():
        violations.append({"type": "publish_parent_missing", "parent": str(parent)})
    for entry in entries:
        if entry.name.startswith(".dvm-"):
            staging_leftovers.append(entry.name)
            continue
        if entry.name.startswith("."):
            continue
        visible_final.append(entry.name)
        ok, reason, _ = inspect_artifact(entry)
        if not ok:
            violations.append({"type": "partial_or_invalid_final_name", "name": entry.name, "reason": reason})
        if entry.name not in attempted:
            violations.append({"type": "unattributed_final_name", "name": entry.name})

    pre_cut = [ack for ack in acks if ack["ack_ns"] < cut_ns]
    post_cut = [ack for ack in acks if ack["ack_ns"] >= cut_ns]
    pre_cut_verified = 0
    for ack in pre_cut:
        path = parent / ack["name"]
        if not path.exists():
            violations.append({"type": "acked_missing", "name": ack["name"]})
            continue
        ok, reason, manifest = inspect_artifact(path)
        if not ok:
            violations.append({"type": "acked_incomplete", "name": ack["name"], "reason": reason})
            continue
        if manifest["payload_sha256"] != ack["payload_sha256"]:
            violations.append({"type": "acked_sha_mismatch", "name": ack["name"]})
            continue
        pre_cut_verified += 1

    post_cut_not_durable = 0
    for ack in post_cut:
        path = parent / ack["name"]
        ok = path.exists() and inspect_artifact(path)[0]
        if not ok:
            post_cut_not_durable += 1

    unacked_complete = 0
    unacked_absent = 0
    for name in sorted(attempted - acked):
        path = parent / name
        if not path.exists():
            unacked_absent += 1
        elif inspect_artifact(path)[0]:
            unacked_complete += 1

    return {
        "parent": str(parent),
        "cut_ns": cut_ns,
        "attempts_recorded": len(attempts),
        "attempts_partial_line": attempts_partial,
        "acks_recorded": len(acks),
        "acks_partial_line": ack_partial,
        "acks_pre_cut": len(pre_cut),
        "acks_post_cut": len(post_cut),
        "pre_cut_acks_verified_intact": pre_cut_verified,
        "post_cut_acks_not_durable_informational": post_cut_not_durable,
        "visible_final_names": len(visible_final),
        "unacked_attempts_complete": unacked_complete,
        "unacked_attempts_absent": unacked_absent,
        "staging_leftovers": staging_leftovers,
        "violation_count": len(violations),
        "violations": violations,
    }


# ---------------------------------------------------------------- run

class TrialError(RuntimeError):
    pass


def _cmd(argv: list[str], *, check_rc: bool = True) -> subprocess.CompletedProcess:
    result = subprocess.run(argv, capture_output=True, text=True)
    if check_rc and result.returncode != 0:
        raise TrialError(f"{' '.join(argv)} failed rc={result.returncode}: {result.stderr.strip()}")
    return result


def _sudo(*argv: str, check_rc: bool = True) -> subprocess.CompletedProcess:
    return _cmd(["sudo", "-n", *argv], check_rc=check_rc)


def _mount(mnt: Path, user: str) -> None:
    _sudo("mount", DM_DEV, str(mnt))
    _sudo("chown", user, str(mnt))


def _swap_table(table: str) -> None:
    _sudo("dmsetup", "suspend", "--nolockfs", DM_NAME)
    _sudo("dmsetup", "load", DM_NAME, "--table", table)
    _sudo("dmsetup", "resume", DM_NAME)


def _live_table() -> str:
    return _sudo("dmsetup", "table", DM_NAME).stdout.strip()


def run_trial(ctx: dict, mode: str, index: int, results: Path, log_lines: list[str]) -> dict:
    tag = f"{mode}-t{index:02d}"
    seed = SEED_BASE + (CONTROL_SEED_OFFSET if mode == "control" else 0) + index
    delay = random.Random(seed).uniform(*DELAY_RANGE_S)
    probe_path = Path(ctx["control_probe"] if mode == "control" else ctx["probe"])
    mnt = Path(ctx["mnt"])
    parent = mnt / tag
    ack_path = Path(ctx["state_dir"]) / f"ack-{tag}.txt"
    attempts_path = Path(ctx["state_dir"]) / f"attempts-{tag}.txt"
    if ack_path.exists() or attempts_path.exists():
        raise TrialError(f"refusing to overwrite existing ack/attempt files for {tag}")

    def event(message: str) -> None:
        log_lines.append(f"{time.time_ns()} {message}")

    record: dict = {
        "tag": tag,
        "mode": mode,
        "index": index,
        "seed": seed,
        "cut_delay_s": round(delay, 6),
        "publisher_probe": str(probe_path),
        "publisher_probe_sha256": sha256_file(probe_path),
    }
    publisher_log = results / f"publisher-{tag}.txt"
    with publisher_log.open("x") as stderr_handle:
        proc = subprocess.Popen(
            [*PYTHON_ISOLATED, str(SCRIPT), "publish",
             "--probe", str(probe_path), "--parent", str(parent),
             "--ack", str(ack_path), "--attempts", str(attempts_path),
             "--seed", str(seed), "--max-artifacts", str(MAX_ARTIFACTS_PER_TRIAL)],
            stdout=stderr_handle, stderr=subprocess.STDOUT,
        )
        ctx["proc"] = proc
        event(f"publisher started pid={proc.pid}")
        time.sleep(delay)
        record["publisher_alive_at_cut"] = proc.poll() is None
        event(f"publisher alive at cut={record['publisher_alive_at_cut']}")

        # Suspend and load the drop table first. The cut timestamp is taken before resume,
        # because the drop table only takes effect at resume. Any ack with ack_ns < cut_ns was
        # returned while the pass-through table was live and its I/O had completed during suspend.
        _sudo("dmsetup", "suspend", "--nolockfs", DM_NAME)
        _sudo("dmsetup", "load", DM_NAME, "--table", ctx["drop_table"])
        cut_ns = time.time_ns()
        _sudo("dmsetup", "resume", DM_NAME)
        record["cut_ns"] = cut_ns
        record["cut_timestamp_definition"] = "taken after load of drop table, before resume"
        table = _live_table()
        record["live_table_after_cut"] = table
        if "drop_writes" not in table:
            raise TrialError(f"drop table not active after cut: {table}")
        event(f"writes cut; live table: {table}")

        proc.send_signal(signal.SIGKILL)
        proc.wait()
        record["publisher_returncode"] = proc.returncode
        event(f"publisher killed rc={proc.returncode}")

    _sudo("umount", str(mnt))
    event("umount rc=0 after kill")
    _swap_table(ctx["pass_table"])
    record["live_table_after_restore"] = _live_table()
    event(f"restored: {record['live_table_after_restore']}")
    _mount(mnt, ctx["user"])
    event("remounted for check")

    check_argv = [*PYTHON_ISOLATED, str(SCRIPT), "check", "--parent", str(parent),
                  "--ack", str(ack_path), "--attempts", str(attempts_path), "--cut-ns", str(cut_ns)]
    checked = _cmd(check_argv)
    record["check"] = json.loads(checked.stdout)
    event(f"check: violations={record['check']['violation_count']}")

    _sudo("umount", str(mnt))
    fsck = _sudo("e2fsck", "-fn", DM_DEV, check_rc=False)
    (results / f"e2fsck-{tag}.txt").write_text(
        f"$ sudo -n e2fsck -fn {DM_DEV}\n# exit code {fsck.returncode}\n{fsck.stdout}{fsck.stderr}"
    )
    record["e2fsck_returncode"] = fsck.returncode
    event(f"e2fsck -fn rc={fsck.returncode}")
    _mount(mnt, ctx["user"])

    shutil.copy2(ack_path, results / ack_path.name)
    shutil.copy2(attempts_path, results / attempts_path.name)
    if parent.is_dir():
        shutil.rmtree(parent)
        record["trial_dir_removed_after_check"] = True
    else:
        record["trial_dir_removed_after_check"] = False
    (results / f"trial-{tag}.txt").write_text("\n".join(log_lines) + "\n")
    log_lines.clear()
    (results / f"trial-{tag}.json").write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    return record


def teardown(ctx: dict, notes: list[str]) -> None:
    proc = ctx.get("proc")
    if proc is not None and proc.poll() is None:
        proc.send_signal(signal.SIGKILL)
        proc.wait()
        notes.append(f"teardown killed still-running publisher pid={proc.pid}")
    mnt = ctx["mnt"]
    steps = [
        ("umount", ["sudo", "-n", "umount", mnt]),
        ("dmsetup remove", ["sudo", "-n", "dmsetup", "remove", DM_NAME]),
        ("losetup -d", ["sudo", "-n", "losetup", "-d", ctx["loop"]]),
    ]
    for label, argv in steps:
        result = subprocess.run(argv, capture_output=True, text=True)
        notes.append(f"teardown {label}: rc={result.returncode} {result.stderr.strip()}")
    try:
        Path(ctx["image"]).unlink()
        notes.append(f"teardown rm image: removed {ctx['image']}")
    except OSError as error:
        notes.append(f"teardown rm image: {error}")
    if ctx["unload_dm_flakey"]:
        result = subprocess.run(["sudo", "-n", "modprobe", "-r", "dm_flakey"], capture_output=True, text=True)
        notes.append(f"teardown modprobe -r dm_flakey: rc={result.returncode} {result.stderr.strip()}")


def run(args: argparse.Namespace) -> int:
    state_dir = Path(args.state_dir)
    results = Path(args.results)
    results.mkdir(parents=True, exist_ok=False)
    mnt = state_dir / "mnt"
    image = state_dir / "flk.img"
    ctx = {
        "state_dir": str(state_dir),
        "mnt": str(mnt),
        "image": str(image),
        "loop": args.loop,
        "probe": args.probe,
        "control_probe": str(state_dir / "control" / "probe_nofsync.py"),
        "pass_table": args.pass_table,
        "drop_table": args.drop_table,
        "user": args.user,
        "unload_dm_flakey": args.unload_dm_flakey,
    }
    notes: list[str] = []
    log_lines: list[str] = []
    started = time.time()
    status = 1
    try:
        source = _cmd(["findmnt", "-n", "-o", "SOURCE", "--target", str(mnt)]).stdout.strip()
        if source != DM_DEV:
            raise TrialError(f"{mnt} is not mounted from {DM_DEV} (findmnt source={source!r})")
        (state_dir / "control").mkdir(mode=0o700, exist_ok=False)
        control_info = make_control(Path(args.probe), Path(ctx["control_probe"]),
                                    results / "probe_nofsync.diff")
        shutil.copy2(ctx["control_probe"], results / "probe_nofsync.py")
        metadata = {
            "started_unix": started,
            "script": str(SCRIPT),
            "script_sha256": sha256_file(SCRIPT),
            "repo_probe": args.probe,
            "repo_probe_sha256": sha256_file(Path(args.probe)),
            "control": control_info,
            "order": args.order,
            "trials_per_mode": args.trials,
            "seed_base": SEED_BASE,
            "control_seed_offset": CONTROL_SEED_OFFSET,
            "delay_range_s": DELAY_RANGE_S,
            "payload_bytes_range": [PAYLOAD_MIN_BYTES, PAYLOAD_MAX_BYTES],
            "max_artifacts_per_trial": MAX_ARTIFACTS_PER_TRIAL,
            "pass_table": args.pass_table,
            "drop_table": args.drop_table,
            "loop_device": args.loop,
            "python": sys.version,
        }
        (results / "metadata.json").write_text(json.dumps(metadata, indent=2, sort_keys=True) + "\n")
        summary = {"trials": []}
        for mode in args.order:
            for index in range(1, args.trials + 1):
                record = run_trial(ctx, mode, index, results, log_lines)
                summary["trials"].append({
                    "tag": record["tag"], "mode": mode,
                    "pre_cut_acks": record["check"]["acks_pre_cut"],
                    "pre_cut_verified": record["check"]["pre_cut_acks_verified_intact"],
                    "violations": record["check"]["violation_count"],
                    "e2fsck_rc": record["e2fsck_returncode"],
                    "publisher_alive_at_cut": record["publisher_alive_at_cut"],
                })
                print(f"{record['tag']} pre_cut={record['check']['acks_pre_cut']} "
                      f"violations={record['check']['violation_count']} "
                      f"e2fsck_rc={record['e2fsck_returncode']}", flush=True)
        (results / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
        status = 0
    except (TrialError, OSError, ValueError, SystemExit, subprocess.SubprocessError) as error:
        notes.append(f"RUN ABORTED: {error!r}")
        print(f"aborted: {error!r}", file=sys.stderr, flush=True)
        (results / "aborted.txt").write_text(f"{error!r}\n")
    finally:
        teardown(ctx, notes)
        (results / "teardown.txt").write_text("\n".join(notes) + "\n")
        for line in notes:
            print(line, flush=True)
    return status


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)

    mk = sub.add_parser("make-control")
    mk.add_argument("--source", required=True)
    mk.add_argument("--destination", required=True)

    pub = sub.add_parser("publish")
    pub.add_argument("--probe", required=True)
    pub.add_argument("--parent", required=True)
    pub.add_argument("--ack", required=True)
    pub.add_argument("--attempts", required=True)
    pub.add_argument("--seed", type=int, required=True)
    pub.add_argument("--max-artifacts", type=int, required=True)

    chk = sub.add_parser("check")
    chk.add_argument("--parent", required=True)
    chk.add_argument("--ack", required=True)
    chk.add_argument("--attempts", required=True)
    chk.add_argument("--cut-ns", required=True)

    run_p = sub.add_parser("run")
    run_p.add_argument("--state-dir", required=True)
    run_p.add_argument("--results", required=True)
    run_p.add_argument("--probe", required=True)
    run_p.add_argument("--loop", required=True)
    run_p.add_argument("--pass-table", required=True)
    run_p.add_argument("--drop-table", required=True)
    run_p.add_argument("--user", required=True)
    run_p.add_argument("--trials", type=int, default=TRIALS_PER_MODE)
    run_p.add_argument("--order", nargs="+", default=["control", "normal"], choices=["control", "normal"])
    run_p.add_argument("--unload-dm-flakey", action="store_true")

    args = parser.parse_args(argv[1:])
    if args.command == "make-control":
        info = make_control(Path(args.source), Path(args.destination), None)
        print(json.dumps(info, indent=2, sort_keys=True))
        return 0
    if args.command == "publish":
        return publish(args)
    if args.command == "check":
        print(json.dumps(check(args), indent=2, sort_keys=True))
        return 0
    return run(args)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
