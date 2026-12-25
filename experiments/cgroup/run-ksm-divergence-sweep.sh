#!/usr/bin/env bash
set -uo pipefail

usage() {
  cat <<'USAGE'
Usage: experiments/cgroup/run-ksm-divergence-sweep.sh --out DIR [sweep options]

Run the native KSM RAM-divergence sweep with a separate delegated
cgroup-v2 memory scope for every control and KSM arm. Supports --runs-per-point,
--count, --sudo-ksm, --alternate-order, and --percentages. Does not enable
controllers or set memory limits.
USAGE
}

out=
sweep_args=()
while (($#)); do
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --out)
      (($# >= 2)) || { usage >&2; exit 2; }
      out=$2
      sweep_args+=(--out "$2")
      shift 2
      ;;
    *) sweep_args+=("$1"); shift ;;
  esac
done
if [[ -z "$out" ]]; then
  echo '--out is required' >&2
  exit 2
fi
if [[ -e "$out" ]]; then
  echo "output path already exists: $out" >&2
  exit 2
fi

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
sweep_script="$repo_root/experiments/ksm/divergence_sweep.py"
if [[ ! -x "$sweep_script" ]]; then
  echo "KSM divergence sweep driver is missing or not executable: $sweep_script" >&2
  exit 2
fi

relative=$(awk -F: '$1 == "0" { print $3 }' /proc/self/cgroup)
if [[ -z "$relative" ]]; then
  echo 'cgroup v2 membership was not found in /proc/self/cgroup' >&2
  exit 2
fi
source_cgroup="/sys/fs/cgroup$relative"
if [[ ! -d "$source_cgroup" ]]; then
  echo "cgroup v2 path is not mounted at the expected location: $source_cgroup" >&2
  exit 2
fi

candidate=$source_cgroup
accounting_parent=
while [[ "$candidate" != /sys/fs/cgroup && "$candidate" != / ]]; do
  candidate=$(dirname "$candidate")
  if [[ -w "$candidate" && -r "$candidate/cgroup.subtree_control" ]] \
    && grep -qw memory "$candidate/cgroup.subtree_control"; then
    accounting_parent=$candidate
    break
  fi
done
if [[ -z "$accounting_parent" ]]; then
  echo 'no writable ancestor has the cgroup-v2 memory controller enabled; refusing to change controller state' >&2
  exit 3
fi

DENSEVM_CGROUP_PARENT_PATH="$accounting_parent" \
  "$sweep_script" "${sweep_args[@]}"
exit $?
