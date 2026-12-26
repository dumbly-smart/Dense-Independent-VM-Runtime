#!/usr/bin/env bash
set -uo pipefail

usage() {
  cat <<'USAGE'
Usage: experiments/cgroup/run-ksm-repeat.sh --out DIR [repeat.py options]

Run repeated paired native KSM probes with a separate delegated cgroup-v2
memory scope for each arm. Supports the repeat.py options --runs, --count,
--divergence-percent, --divergence-content random|shared, --divergence-all,
--settle-secs 0..300, --sudo-ksm, and --alternate-order. It does not enable
controllers or set memory limits. DenseVM records memory.current and
memory.stat at probe stages.
USAGE
}

out=
repeat_args=()
while (($#)); do
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --out)
      (($# >= 2)) || { usage >&2; exit 2; }
      out=$2
      repeat_args+=(--out "$2")
      shift 2
      ;;
    *) repeat_args+=("$1"); shift ;;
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
repeat_script="$repo_root/experiments/ksm/repeat.py"
if [[ ! -x "$repeat_script" ]]; then
  echo "KSM repeat driver is missing or not executable: $repeat_script" >&2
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
  "$repeat_script" "${repeat_args[@]}"
exit $?
