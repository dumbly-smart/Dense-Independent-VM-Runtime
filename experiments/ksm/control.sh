#!/usr/bin/env bash

# Write and verify only the KSM run control. In sudo mode, privilege is
# limited to tee; callers must not run DenseVM itself through sudo.
write_ksm_run() {
  local path=$1 value=$2 mode=$3
  [[ "$value" == 0 || "$value" == 1 ]] || {
    echo "refusing unsupported KSM run value: $value" >&2
    return 2
  }

  case "$mode" in
    direct) printf '%s\n' "$value" >"$path" ;;
    sudo) printf '%s\n' "$value" | sudo -n tee "$path" >/dev/null ;;
    *) echo "unknown KSM write mode: $mode" >&2; return 2 ;;
  esac || return $?

  local observed
  observed=$(cat "$path") || return 1
  if [[ "$observed" != "$value" ]]; then
    echo "KSM run verification failed: expected $value, found $observed" >&2
    return 1
  fi
}

run_owned_command() {
  "$@" &
  active_child_pid=$!
  wait "$active_child_pid"
  local result=$?
  active_child_pid=
  return "$result"
}

forward_signal_to_child() {
  local signal=$1
  if [[ -n "${active_child_pid:-}" ]]; then
    kill "-$signal" "$active_child_pid" 2>/dev/null || true
    wait "$active_child_pid" 2>/dev/null || true
    active_child_pid=
  fi
}

# The experiment only accepts an initial run=0. Restore that value if KSM is
# still in the state this run enabled. Recheck after sudo authentication, since
# prompting may block; sysfs has no compare-and-swap against concurrent writers.
restore_ksm_run() {
  local path=$1 mode=$2 current
  current=$(cat "$path") || return 1
  if [[ "$current" == 0 ]]; then
    return 0
  fi
  if [[ "$current" != 1 ]]; then
    echo "KSM run changed during the experiment (run=$current); refusing to overwrite host state" >&2
    return 1
  fi
  if [[ "$mode" == sudo ]] && ! sudo -v; then
    echo 'could not refresh sudo credentials to restore KSM' >&2
    return 1
  fi
  # Authentication may block. Read once more after it so a concurrent host
  # state change that happened while prompting is not overwritten.
  current=$(cat "$path") || return 1
  if [[ "$current" == 0 ]]; then
    return 0
  fi
  if [[ "$current" != 1 ]]; then
    echo "KSM run changed during sudo authentication (run=$current); refusing to overwrite host state" >&2
    return 1
  fi
  write_ksm_run "$path" 0 "$mode"
}
