#!/usr/bin/env bash
set -uo pipefail

usage() {
  cat <<'USAGE'
Usage: experiments/ksm/run.sh --out DIR [--count N] [--guest DIR]
       [--divergence-percent 0..100] [--divergence-content random|shared]
       [--divergence-all] [--settle-secs 0..300] [--include-guest-oom]
       [--check-only] [--sudo-ksm] [--ksm-first]

Runs matched template-COW and template-COW-plus-KSM probes. The output path
must be new. KSM may initially be disabled or enabled. If already enabled,
the host setting is preserved and only the QEMU mergeable-memory mode differs.
By default only clone A writes divergence; --divergence-all makes every clone
write the requested pages in both arms.
With --sudo-ksm, sudo is used only to change the KSM run switch.
If DENSEVM_CGROUP_PARENT_PATH is set, each arm runs in its own temporary
delegated cgroup-v2 memory scope.
USAGE
}

out=
count=2
divergence_percent=0
divergence_content=random
divergence_all=0
settle_secs=0
guest=
skip_guest_oom=1
check_only=0
sudo_ksm=0
arm_order=control-first
while (($#)); do
  case "$1" in
    --out) (($# >= 2)) || { usage >&2; exit 2; }; out=$2; shift 2 ;;
    --count) (($# >= 2)) || { usage >&2; exit 2; }; count=$2; shift 2 ;;
    --guest) (($# >= 2)) || { usage >&2; exit 2; }; guest=$2; shift 2 ;;
    --divergence-percent) (($# >= 2)) || { usage >&2; exit 2; }; divergence_percent=$2; shift 2 ;;
    --divergence-content) (($# >= 2)) || { usage >&2; exit 2; }; divergence_content=$2; shift 2 ;;
    --divergence-all) divergence_all=1; shift ;;
    --settle-secs) (($# >= 2)) || { usage >&2; exit 2; }; settle_secs=$2; shift 2 ;;
    --include-guest-oom) skip_guest_oom=0; shift ;;
    --check-only) check_only=1; shift ;;
    --sudo-ksm) sudo_ksm=1; shift ;;
    --ksm-first) arm_order=ksm-first; shift ;;
    --help|-h) usage; exit 0 ;;
    *) printf 'unknown option: %s\n' "$1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ ! "$count" =~ ^[0-9]+$ ]]; then
  echo '--count must be an integer from 2 through 32' >&2; exit 2
fi
count_number=$((10#$count))
if ((count_number < 2 || count_number > 32)); then
  echo '--count must be an integer from 2 through 32' >&2; exit 2
fi
if [[ ! "$divergence_percent" =~ ^[0-9]+$ ]]; then
  echo '--divergence-percent must be an integer from 0 through 100' >&2; exit 2
fi
divergence_number=$((10#$divergence_percent))
if ((divergence_number > 100)); then
  echo '--divergence-percent must be an integer from 0 through 100' >&2; exit 2
fi
if [[ "$divergence_content" != random && "$divergence_content" != shared ]]; then
  echo '--divergence-content must be random or shared' >&2; exit 2
fi
if [[ ! "$settle_secs" =~ ^[0-9]{1,3}$ ]] || ((10#$settle_secs > 300)); then
  echo '--settle-secs must be an integer from 0 through 300' >&2; exit 2
fi
if ((check_only == 0)) && [[ -z "$out" ]]; then
  echo '--out is required unless --check-only is used' >&2; exit 2
fi

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
densevm_bin=${DENSEVM_BIN:-"$repo_root/target/debug/densevm"}
ksm_run=/sys/kernel/mm/ksm/run
initial_run=
write_access=false
if [[ -r "$ksm_run" ]]; then initial_run=$(<"$ksm_run"); fi
if [[ -w "$ksm_run" ]]; then write_access=true; fi
status=ready
reason=
write_mode=direct
if [[ ! -r "$ksm_run" ]]; then
  status=blocked; reason='KSM run control is unavailable'
elif [[ "$initial_run" != 0 && "$initial_run" != 1 ]]; then
  status=blocked; reason="KSM must initially be enabled or disabled (run=0 or 1), found run=$initial_run"
elif [[ ! -x "$densevm_bin" ]]; then
  status=blocked; reason="DenseVM executable is missing or not executable: $densevm_bin"
elif [[ -n "${DENSEVM_CGROUP_PARENT_PATH:-}" ]] \
  && { [[ ! -d "$DENSEVM_CGROUP_PARENT_PATH" ]] \
    || [[ ! -w "$DENSEVM_CGROUP_PARENT_PATH" ]] \
    || [[ ! -r "$DENSEVM_CGROUP_PARENT_PATH/cgroup.subtree_control" ]] \
    || ! grep -qw memory "$DENSEVM_CGROUP_PARENT_PATH/cgroup.subtree_control"; }; then
  status=blocked; reason="cgroup parent is not writable with memory enabled: ${DENSEVM_CGROUP_PARENT_PATH}"
elif [[ "$initial_run" == 1 ]]; then
  write_mode=pre-enabled
elif [[ "$write_access" != true ]]; then
  if ((sudo_ksm)) && command -v sudo >/dev/null 2>&1; then
    write_mode=sudo
  else
    status=blocked; reason='current user cannot enable host-global KSM; use --sudo-ksm with sudo or grant explicit write access'
  fi
fi

if ((check_only)); then
  KSM_PREFLIGHT_STATUS=$status KSM_PREFLIGHT_REASON=$reason \
    KSM_PREFLIGHT_RUN=${initial_run:-null} KSM_PREFLIGHT_WRITABLE=$write_access \
    KSM_PREFLIGHT_BIN=$densevm_bin KSM_PREFLIGHT_COUNT=$count \
    KSM_PREFLIGHT_WRITE_MODE=$write_mode \
    KSM_PREFLIGHT_DIVERGENCE=$divergence_percent \
    KSM_PREFLIGHT_CONTENT=$divergence_content KSM_PREFLIGHT_SETTLE=$settle_secs \
    KSM_PREFLIGHT_ALL=$divergence_all \
    KSM_PREFLIGHT_ARM_ORDER=$arm_order \
    KSM_PREFLIGHT_CGROUP_PARENT=${DENSEVM_CGROUP_PARENT_PATH:-} python3 - <<'PY'
import json, os
print(json.dumps({
    "status": os.environ["KSM_PREFLIGHT_STATUS"],
    "reason": os.environ["KSM_PREFLIGHT_REASON"] or None,
    "ksm_run_before": None if os.environ["KSM_PREFLIGHT_RUN"] == "null" else int(os.environ["KSM_PREFLIGHT_RUN"]),
    "ksm_run_writable": os.environ["KSM_PREFLIGHT_WRITABLE"] == "true",
    "ksm_write_mode": os.environ["KSM_PREFLIGHT_WRITE_MODE"],
    "sudo_credentials_checked": False,
    "densevm_binary": os.environ["KSM_PREFLIGHT_BIN"],
    "cgroup_parent": os.environ.get("KSM_PREFLIGHT_CGROUP_PARENT") or None,
    "cgroup_accounting": bool(os.environ.get("KSM_PREFLIGHT_CGROUP_PARENT")),
    "arm_order": os.environ["KSM_PREFLIGHT_ARM_ORDER"],
    "clone_count": int(os.environ["KSM_PREFLIGHT_COUNT"]),
    "divergence_percent": int(os.environ["KSM_PREFLIGHT_DIVERGENCE"]),
    "divergence_content": os.environ["KSM_PREFLIGHT_CONTENT"],
    "divergence_all": os.environ["KSM_PREFLIGHT_ALL"] == "1",
    "settle_secs": int(os.environ["KSM_PREFLIGHT_SETTLE"]),
}, indent=2))
PY
  exit 0
fi

if [[ -e "$out" ]]; then
  echo "output path already exists: $out" >&2
  exit 2
fi
mkdir -p "$out" || exit 1
KSM_PREFLIGHT_STATUS=$status KSM_PREFLIGHT_REASON=$reason \
  KSM_PREFLIGHT_RUN=${initial_run:-null} KSM_PREFLIGHT_WRITABLE=$write_access \
  KSM_PREFLIGHT_BIN=$densevm_bin KSM_PREFLIGHT_COUNT=$count \
  KSM_PREFLIGHT_WRITE_MODE=$write_mode \
  KSM_PREFLIGHT_DIVERGENCE=$divergence_percent KSM_PREFLIGHT_GUEST=$guest \
  KSM_PREFLIGHT_CONTENT=$divergence_content KSM_PREFLIGHT_SETTLE=$settle_secs \
  KSM_PREFLIGHT_ALL=$divergence_all \
  KSM_PREFLIGHT_SKIP_OOM=$skip_guest_oom \
  KSM_PREFLIGHT_ARM_ORDER=$arm_order \
  KSM_PREFLIGHT_CGROUP_PARENT=${DENSEVM_CGROUP_PARENT_PATH:-} \
  python3 - "$out/preflight.json" <<'PY'
import json, os, sys
print(json.dumps({
    "status": os.environ["KSM_PREFLIGHT_STATUS"],
    "reason": os.environ["KSM_PREFLIGHT_REASON"] or None,
    "ksm_run_before": None if os.environ["KSM_PREFLIGHT_RUN"] == "null" else int(os.environ["KSM_PREFLIGHT_RUN"]),
    "ksm_run_writable": os.environ["KSM_PREFLIGHT_WRITABLE"] == "true",
    "ksm_write_mode": os.environ["KSM_PREFLIGHT_WRITE_MODE"],
    "sudo_credentials_checked": False,
    "densevm_binary": os.environ["KSM_PREFLIGHT_BIN"],
    "cgroup_parent": os.environ.get("KSM_PREFLIGHT_CGROUP_PARENT") or None,
    "cgroup_accounting": bool(os.environ.get("KSM_PREFLIGHT_CGROUP_PARENT")),
    "arm_order": os.environ["KSM_PREFLIGHT_ARM_ORDER"],
    "clone_count": int(os.environ["KSM_PREFLIGHT_COUNT"]),
    "divergence_percent": int(os.environ["KSM_PREFLIGHT_DIVERGENCE"]),
    "divergence_content": os.environ["KSM_PREFLIGHT_CONTENT"],
    "divergence_all": os.environ["KSM_PREFLIGHT_ALL"] == "1",
    "settle_secs": int(os.environ["KSM_PREFLIGHT_SETTLE"]),
    "guest": os.environ["KSM_PREFLIGHT_GUEST"] or None,
    "guest_oom_skipped": os.environ["KSM_PREFLIGHT_SKIP_OOM"] == "1",
}, indent=2), file=open(sys.argv[1], "w"))
PY

if [[ "$status" != ready ]]; then
  echo "KSM experiment blocked: $reason" >&2
  exit 3
fi

common_args=(
  --count "$count"
  --divergence-percent "$divergence_percent"
  --divergence-content "$divergence_content"
  --settle-secs "$settle_secs"
)
((divergence_all == 0)) || common_args+=(--divergence-all)
[[ -z "$guest" ]] || common_args+=(--guest "$guest")
((skip_guest_oom == 0)) || common_args+=(--skip-guest-oom)

run_probe_arm() {
  local arm=$1
  shift
  local parent=${DENSEVM_CGROUP_PARENT_PATH:-}
  if [[ -z "$parent" ]]; then
    run_owned_command "$densevm_bin" probe "$@"
    return $?
  fi

  local cgroup
  cgroup="$parent/densevm-ksm-${BASHPID}-${arm}-$(date +%s%N)"
  if ! mkdir "$cgroup"; then
    echo "densevm: cannot create cgroup for KSM arm $arm under $parent" >&2
    return 3
  fi
  if [[ ! -r "$cgroup/memory.current" || ! -r "$cgroup/memory.stat" ]]; then
    rmdir "$cgroup" 2>/dev/null || true
    echo "densevm: cgroup for KSM arm $arm lacks memory accounting files" >&2
    return 3
  fi

  # shellcheck disable=SC2016 # The command string is evaluated by the child bash.
  DENSEVM_CGROUP_PATH="$cgroup" run_owned_command bash -c '
    printf "%s\n" "$BASHPID" > "$DENSEVM_CGROUP_PATH/cgroup.procs" || exit 125
    exec "$@"
  ' densevm-ksm-arm "$densevm_bin" probe "$@"
  local result=$?
  if ! rmdir "$cgroup"; then
    echo "densevm: could not remove arm cgroup $cgroup; check for surviving processes" >&2
    return 1
  fi
  return "$result"
}

write_run_status() {
  local stage=$1 exit_code=$2 current=$3
  KSM_STAGE=$stage KSM_EXIT_CODE=$exit_code KSM_CURRENT_RUN=$current \
    KSM_INITIAL_RUN=$initial_run KSM_ARM_ORDER=$arm_order python3 - "$out/run-status.json" <<'PY'
import json, os, sys
print(json.dumps({
    "status": "failed",
    "stage": os.environ["KSM_STAGE"],
    "exit_code": int(os.environ["KSM_EXIT_CODE"]),
    "ksm_run_before": int(os.environ["KSM_INITIAL_RUN"]),
    "ksm_run_after_failure": int(os.environ["KSM_CURRENT_RUN"]) if os.environ["KSM_CURRENT_RUN"].isdigit() else None,
    "arm_order": os.environ["KSM_ARM_ORDER"],
    "restored_to_initial": os.environ["KSM_CURRENT_RUN"] == os.environ["KSM_INITIAL_RUN"],
}, indent=2), file=open(sys.argv[1], "w"))
PY
}

record_restoration_status() {
  local current=$1
  KSM_CURRENT_RUN=$current KSM_INITIAL_RUN=$initial_run python3 - "$out/run-status.json" <<'PY'
import json, os, sys
path = sys.argv[1]
try:
    with open(path) as stream:
        status = json.load(stream)
except FileNotFoundError:
    status = {"status": "failed", "stage": "interrupted-or-unexpected-exit"}
status["ksm_run_after_exit"] = (
    int(os.environ["KSM_CURRENT_RUN"])
    if os.environ["KSM_CURRENT_RUN"].isdigit() else None
)
status["restored_to_initial"] = (
    os.environ["KSM_CURRENT_RUN"] == os.environ["KSM_INITIAL_RUN"]
)
with open(path, "w") as stream:
    json.dump(status, stream, indent=2)
    stream.write("\n")
PY
}

source "$repo_root/experiments/ksm/control.sh"
ksm_restore_required=0
active_child_pid=

record_unexpected_exit() {
  local exit_code=$?
  local current_run
  if ((ksm_restore_required)); then
    if restore_ksm_run "$ksm_run" "$write_mode"; then
      ksm_restore_required=0
    else
      echo 'densevm: failed to restore KSM after experiment exit; inspect host state immediately' >&2
      current_run=$(cat "$ksm_run" 2>/dev/null || true)
      write_run_status ksm-restore-on-exit 1 "$current_run"
      exit 1
    fi
  fi
  current_run=$(cat "$ksm_run" 2>/dev/null || true)
  if [[ ! -e "$out/run-status.json" && $exit_code -ne 0 ]]; then
    write_run_status interrupted-or-unexpected-exit "$exit_code" "$current_run"
  fi
  if [[ -n "$out" && -d "$out" && -e "$out/run-status.json" ]]; then
    record_restoration_status "$current_run"
  fi
  if [[ -n "$current_run" && "$current_run" != "$initial_run" ]]; then
    echo "densevm: KSM run value is $current_run after experiment exit; original value was $initial_run" >&2
  fi
}
trap record_unexpected_exit EXIT
trap 'forward_signal_to_child TERM; exit 130' INT
trap 'forward_signal_to_child TERM; exit 143' TERM
trap 'forward_signal_to_child TERM; exit 129' HUP

if [[ "$write_mode" == sudo ]] && ! sudo -v; then
  write_run_status sudo-authentication 1 "$(cat "$ksm_run" 2>/dev/null || true)"
  exit 1
fi

run_control_arm() {
  local result current
  if run_probe_arm control --out "$out/template-cow" "${common_args[@]}"; then
    :
  else
    result=$?
    write_run_status control "$result" "$(cat "$ksm_run" 2>/dev/null || true)"
    return "$result"
  fi
  current=$(cat "$ksm_run" 2>/dev/null || true)
  if [[ "$current" != "$initial_run" ]]; then
    write_run_status control-state-changed 1 "$current"
    echo 'KSM run value changed during the control run; refusing the KSM comparison' >&2
    return 1
  fi
  after_control=$current
}

run_ksm_arm() {
  local result current
  if [[ "$initial_run" == 0 && "$write_mode" != pre-enabled ]]; then
    # Arm restoration before writing, matching KsmGuard's rollback discipline.
    ksm_restore_required=1
    if ! write_ksm_run "$ksm_run" 1 "$write_mode"; then
      write_run_status ksm-enable 1 "$(cat "$ksm_run" 2>/dev/null || true)"
      return 1
    fi
  fi

  if run_probe_arm ksm --out "$out/template-cow-plus-ksm" "${common_args[@]}" --ksm; then
    :
  else
    result=$?
    write_run_status ksm "$result" "$(cat "$ksm_run" 2>/dev/null || true)"
    return "$result"
  fi
  if [[ "$initial_run" == 0 && "$write_mode" != pre-enabled ]]; then
    if ! restore_ksm_run "$ksm_run" "$write_mode"; then
      write_run_status ksm-restore 1 "$(cat "$ksm_run" 2>/dev/null || true)"
      echo 'KSM restoration failed; inspect host state immediately' >&2
      return 1
    fi
    ksm_restore_required=0
  fi
  current=$(cat "$ksm_run" 2>/dev/null || true)
  if [[ "$current" != "$initial_run" ]]; then
    write_run_status ksm-state-restore 1 "$current"
    echo 'KSM did not return to its initial run value; inspect host state immediately' >&2
    return 1
  fi
  after_ksm=$current
}

after_control=$initial_run
after_ksm=$initial_run
if [[ "$arm_order" == ksm-first ]]; then
  run_ksm_arm || exit $?
  run_control_arm || exit $?
else
  run_control_arm || exit $?
  run_ksm_arm || exit $?
fi

python3 "$repo_root/experiments/ksm/summarize.py" \
  "$out/template-cow/result.json" \
  "$out/template-cow-plus-ksm/result.json" \
  "$out/comparison.json" || exit $?
KSM_INITIAL_RUN=$initial_run KSM_CONTROL_RUN=$after_control KSM_AFTER_RUN=$after_ksm \
  KSM_COUNT=$count KSM_DIVERGENCE=$divergence_percent KSM_GUEST=$guest KSM_ARM_ORDER=$arm_order \
  KSM_CONTENT=$divergence_content KSM_SETTLE=$settle_secs KSM_ALL=$divergence_all \
  KSM_SKIP_OOM=$skip_guest_oom python3 - "$out/run-status.json" <<'PY'
import json, os, sys
print(json.dumps({
    "status": "complete",
    "ksm_run_before": int(os.environ["KSM_INITIAL_RUN"]),
    "ksm_run_after_control": int(os.environ["KSM_CONTROL_RUN"]),
    "ksm_run_after_ksm": int(os.environ["KSM_AFTER_RUN"]),
    "restored_to_initial": os.environ["KSM_AFTER_RUN"] == os.environ["KSM_INITIAL_RUN"],
    "clone_count": int(os.environ["KSM_COUNT"]),
    "divergence_percent": int(os.environ["KSM_DIVERGENCE"]),
    "divergence_content": os.environ["KSM_CONTENT"],
    "divergence_all": os.environ["KSM_ALL"] == "1",
    "settle_secs": int(os.environ["KSM_SETTLE"]),
    "guest": os.environ["KSM_GUEST"] or None,
    "guest_oom_skipped": os.environ["KSM_SKIP_OOM"] == "1",
    "arm_order": os.environ["KSM_ARM_ORDER"],
}, indent=2), file=open(sys.argv[1], "w"))
PY
