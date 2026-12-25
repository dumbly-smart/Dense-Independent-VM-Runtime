#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
source "$repo_root/experiments/ksm/control.sh"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
run_file=$tmp/run
printf '0\n' >"$run_file"

# The runner's signal handler must be able to terminate a foreground probe
# process rather than waiting for it to finish naturally.
pid_file=$tmp/child.pid
(
  source "$repo_root/experiments/ksm/control.sh"
  active_child_pid=
  trap 'forward_signal_to_child TERM; exit 143' TERM
  # shellcheck disable=SC2016 # The child bash expands $$ and $1 after launch.
  run_owned_command bash -c 'printf "%s\n" "$$" >"$1"; exec sleep 60' _ "$pid_file"
) &
runner_pid=$!
for _ in {1..100}; do
  [[ -s "$pid_file" ]] && break
  sleep 0.01
done
[[ -s "$pid_file" ]]
child_pid=$(<"$pid_file")
kill -TERM "$runner_pid"
if wait "$runner_pid"; then
  echo 'interrupted runner unexpectedly succeeded' >&2
  exit 1
else
  [[ $? == 143 ]]
fi
if kill -0 "$child_pid" 2>/dev/null; then
  echo 'child probe remained alive after runner interruption' >&2
  exit 1
fi

# Async Bash commands inherit SIGINT ignored on Linux; ensure the runner maps
# its INT cancellation to TERM for the child and does not wait for natural exit.
int_pid_file=$tmp/int-child.pid
int_watchdog=$tmp/int-watchdog-fired
if (
  source "$repo_root/experiments/ksm/control.sh"
  active_child_pid=
  trap 'forward_signal_to_child TERM; exit 130' INT
  runner_pid=$BASHPID
  (
    for _ in {1..100}; do
      [[ -s "$int_pid_file" ]] && break
      sleep 0.01
    done
    int_child_pid=$(<"$int_pid_file")
    kill -INT "$runner_pid"
    sleep 0.5
    if kill -0 "$int_child_pid" 2>/dev/null; then
      : >"$int_watchdog"
      kill -TERM "$int_child_pid" 2>/dev/null || true
    fi
  ) &
  # shellcheck disable=SC2016 # The child bash expands $$ and $1 after launch.
  run_owned_command bash -c 'printf "%s\n" "$$" >"$1"; exec sleep 60' _ "$int_pid_file"
); then
  echo 'INT-interrupted runner unexpectedly succeeded' >&2
  exit 1
else
  [[ $? == 130 ]]
fi
[[ ! -e "$int_watchdog" ]]

# Direct mode writes only the supplied control path and verifies the value.
write_ksm_run "$run_file" 1 direct
[[ $(<"$run_file") == 1 ]]

# Elevated mode invokes sudo only for tee; DenseVM is never run through sudo.
mkdir "$tmp/bin"
cat >"$tmp/bin/sudo" <<'MOCK_SUDO'
#!/usr/bin/env bash
if [[ $1 == -v ]]; then
  if [[ -n ${MOCK_SUDO_CHANGE_RUN:-} ]]; then printf '2\n' >"$MOCK_SUDO_CHANGE_RUN"; fi
  exit 0
fi
[[ $1 == -n && $2 == tee ]] || exit 90
shift 2
exec tee "$@"
MOCK_SUDO
chmod +x "$tmp/bin/sudo"
PATH="$tmp/bin:$PATH" write_ksm_run "$run_file" 0 sudo
[[ $(<"$run_file") == 0 ]]

PATH="$tmp/bin:$PATH" write_ksm_run "$run_file" 1 sudo
PATH="$tmp/bin:$PATH" restore_ksm_run "$run_file" sudo
[[ $(<"$run_file") == 0 ]]

# Do not overwrite an unexpected host state, such as an administrator starting
# an unmerge operation while this experiment is in progress.
PATH="$tmp/bin:$PATH" write_ksm_run "$run_file" 1 sudo
printf '2\n' >"$run_file"
if PATH="$tmp/bin:$PATH" restore_ksm_run "$run_file" sudo; then
  echo 'unexpected host KSM state was overwritten' >&2
  exit 1
fi
[[ $(<"$run_file") == 2 ]]
printf '0\n' >"$run_file"

# Sudo authentication can pause for input. Recheck the host state after it,
# because another administrator may change KSM while the prompt is open.
PATH="$tmp/bin:$PATH" write_ksm_run "$run_file" 1 sudo
if MOCK_SUDO_CHANGE_RUN="$run_file" PATH="$tmp/bin:$PATH" restore_ksm_run "$run_file" sudo; then
  echo 'host KSM state changed during sudo authentication but was overwritten' >&2
  exit 1
fi
[[ $(<"$run_file") == 2 ]]
printf '0\n' >"$run_file"

if PATH="$tmp/bin:$PATH" write_ksm_run "$run_file" 2 sudo; then
  echo 'invalid KSM run value unexpectedly accepted' >&2
  exit 1
fi

echo 'KSM control helper tests passed'
