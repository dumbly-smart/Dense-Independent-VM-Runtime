#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Usage: experiments/live-kvm/run-suite.sh --out DIR --tmp-root SHORT_NOQUOTA_DIR [--only TEST]

Runs ignored live KVM integration tests in tests/probe.rs sequentially. By
default it runs all tests; --only selects one test. The output path must be
new. The temporary root must already exist, must be
short enough for QEMU Unix sockets, and should be on a filesystem without
caller-specific quota. Passing tests have their result.json copied into DIR;
only newly created densevm-* temporary directories are then removed. A failed
test leaves its temporary artifacts in place for diagnosis. No sudo or host
KSM setting changes are performed.
USAGE
}

out=
tmp_root=
only_test=
while (($#)); do
  case "$1" in
    --out)
      (($# >= 2)) || { usage >&2; exit 2; }
      out=$2
      shift 2
      ;;
    --tmp-root)
      (($# >= 2)) || { usage >&2; exit 2; }
      tmp_root=$2
      shift 2
      ;;
    --only)
      (($# >= 2)) || { usage >&2; exit 2; }
      only_test=$2
      shift 2
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      printf 'unknown option: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ -z "$out" || -z "$tmp_root" ]]; then
  usage >&2
  exit 2
fi
if [[ ! -d "$tmp_root" || ! -w "$tmp_root" ]]; then
  printf 'temporary root must be an existing writable directory: %s\n' "$tmp_root" >&2
  exit 2
fi

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
tmp_root=$(realpath "$tmp_root")
out=$(realpath -m "$out")
if ((${#tmp_root} > 35)); then
  printf 'temporary root is too long for safe QEMU socket paths (%s bytes): %s\n' "${#tmp_root}" "$tmp_root" >&2
  exit 2
fi
case "$out/" in
  "$tmp_root/"*)
    echo 'output directory must not be inside the temporary root' >&2
    exit 2
    ;;
esac
if [[ -e "$out" ]]; then
  printf 'output path already exists: %s\n' "$out" >&2
  exit 2
fi
mkdir -p "$out"

tests=(
  two_clones_resume_and_isolate_ram_and_disk
  clones_report_independent_vcpu_register_snapshots
  clones_keep_guest_lapic_tpr_writes_private
  guest_tsc_aux_writes_are_private_for_every_vcpu
  qmp_nmi_delivery_is_observed_only_by_the_target_clone
  qmp_keyboard_interrupt_is_observed_only_by_the_target_clone
  running_sibling_timerfd_continues_when_other_vm_is_paused
  parked_clones_report_guest_timerfd_samples
  probe_records_guest_rtc_alarm_delivery_with_virtual_clock
  guest_kernel_crash_does_not_kill_sibling_clones
  interruption_reaps_owned_qemu_processes
)
if [[ -n "$only_test" ]]; then
  found=false
  for test_name in "${tests[@]}"; do
    if [[ "$test_name" == "$only_test" ]]; then found=true; break; fi
  done
  if [[ "$found" != true ]]; then
    printf 'unknown live KVM test: %s\n' "$only_test" >&2
    exit 2
  fi
  tests=("$only_test")
fi

statuses="$out/status.tsv"
failed=0
for test_name in "${tests[@]}"; do
  printf '[live-kvm] %s\n' "$test_name"
  log="$out/$test_name.log"
  if (cd "$repo_root" && TMPDIR="$tmp_root" cargo test --test probe "$test_name" -- --ignored --exact --nocapture) >"$log" 2>&1; then
    result_path=$(awk '/^\/.*\/result\.json$/ { path = $0 } END { print path }' "$log")
    result_name=none
    if [[ -n "$result_path" ]]; then
      result_dir=$(dirname "$result_path")
      case "$result_dir" in
        "$tmp_root"/densevm-*) ;;
        *)
          printf 'test result path escaped the temporary root: %s\n' "$result_path" >&2
          printf '%s\tfailed\tnone\n' "$test_name" >>"$statuses"
          failed=1
          break
          ;;
      esac
      if [[ ! -f "$result_path" ]]; then
        printf 'test reported a missing result file: %s\n' "$result_path" >&2
        printf '%s\tfailed\tnone\n' "$test_name" >>"$statuses"
        failed=1
        break
      fi
      result_name="$test_name.json"
      cp "$result_path" "$out/$result_name"
      python3 -m json.tool "$out/$result_name" >/dev/null
    elif [[ "$test_name" != interruption_reaps_owned_qemu_processes ]]; then
      printf 'passing test did not report result.json: %s\n' "$test_name" >&2
      printf '%s\tfailed\tnone\n' "$test_name" >>"$statuses"
      failed=1
      break
    fi
    printf '%s\tpassed\t%s\n' "$test_name" "$result_name" >>"$statuses"
    if [[ -n "$result_path" ]]; then
      run_dir=$(dirname "$result_path")
    else
      base_path=$(sed -n "s/^Formatting '\(.*\)\/base\.qcow2',.*/\1\/base.qcow2/p" "$log" | head -n 1)
      run_dir=$(dirname "$base_path")
    fi
    case "$run_dir" in
      "$tmp_root"/densevm-*) ;;
      *)
        printf 'cannot safely identify the passing test temporary directory: %s\n' "$run_dir" >&2
        failed=1
        break
        ;;
    esac
    if [[ ! -d "$run_dir" ]]; then
      printf 'passing test temporary directory is missing: %s\n' "$run_dir" >&2
      failed=1
      break
    fi
    TMP_ROOT=$tmp_root RUN_DIR=$run_dir python3 - <<'PY'
import os
import shutil
from pathlib import Path

root = Path(os.environ["TMP_ROOT"]).resolve()
candidate = Path(os.environ["RUN_DIR"]).resolve()
if candidate.parent != root or not candidate.name.startswith("densevm-"):
    raise SystemExit(f"refusing to remove unexpected temporary path: {candidate}")
if candidate.exists():
    shutil.rmtree(candidate)
PY
    printf '[live-kvm] PASS %s\n' "$test_name"
  else
    printf '%s\tfailed\tnone\n' "$test_name" >>"$statuses"
    printf '[live-kvm] FAIL %s; see %s and retained files under %s\n' "$test_name" "$log" "$tmp_root" >&2
    failed=1
    break
  fi
done

OUT_DIR=$out FAILED=$failed python3 - <<'PY'
import json
import os
from pathlib import Path

out = Path(os.environ["OUT_DIR"])
rows = []
status_file = out / "status.tsv"
if status_file.exists():
    for line in status_file.read_text().splitlines():
        name, status, result = line.split("\t")
        rows.append({"test": name, "status": status, "result": None if result == "none" else result})
(out / "summary.json").write_text(json.dumps({
    "status": "failed" if os.environ["FAILED"] == "1" else "passed",
    "completed_tests": len(rows),
    "tests": rows,
}, indent=2) + "\n")
status_file.unlink(missing_ok=True)
PY

if ((failed)); then
  exit 1
fi
printf 'All %s live KVM tests passed. Results: %s\n' "${#tests[@]}" "$out/summary.json"
