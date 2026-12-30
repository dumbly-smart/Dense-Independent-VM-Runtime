#!/usr/bin/env bash
# Run the same steps as .github/workflows/tests.yml on this machine.
# Use it when GitHub-hosted runners are unavailable. It runs on this host's
# toolchain and packages, not GitHub's Ubuntu image.
#
# Usage: scripts/ci-local.sh
# Exit status is 0 only if every step passes.

set -u
repo="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo" || exit 2

logdir="$(mktemp -d "${TMPDIR:-/tmp}/ci-local.XXXXXX")"
export RUNNER_TEMP="$logdir/runner"
mkdir -p "$RUNNER_TEMP"

failed=0
step() {
    local name="$1"
    shift
    local log="$logdir/$(echo "$name" | tr ' /' '__').log"
    "$@" >"$log" 2>&1
    local rc=$?
    if [ "$rc" -eq 0 ]; then
        echo "[ ok ] $name"
    else
        echo "[FAIL] $name (exit $rc, log: $log)"
        failed=1
    fi
}

step "rust fmt" cargo fmt --all -- --check
step "rust test" cargo test
step "rust clippy" cargo clippy --all-targets -- -D warnings
step "debian builder test" sh examples/debian/test_prepare.sh "$RUNNER_TEMP/debian-prepare"
step "shellcheck scripts" bash -c "find examples/alpine examples/debian experiments -type f -name '*.sh' -print0 | xargs -0 shellcheck"
step "shellcheck dhcp-eth0" shellcheck examples/debian/dhcp-eth0
step "ksm control helpers" bash experiments/ksm/test-control.sh
for suite in configurable_ram cgroup disk-cow ksm runtime-clone template-tree live-kvm rtc host-memory durability; do
    step "python $suite" python3 -m unittest discover -s "experiments/$suite" -p 'test_*.py'
done

echo "logs: $logdir"
exit "$failed"
