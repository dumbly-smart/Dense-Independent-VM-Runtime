#!/usr/bin/env bash
set -uo pipefail

usage() {
  cat <<'USAGE'
Usage: experiments/cgroup/run-ksm-repeat.sh --out DIR [repeat.py options]

Run repeated paired native KSM probes in one dedicated delegated cgroup-v2
memory scope. Supports the repeat.py options --runs, --count,
--divergence-percent, and --sudo-ksm. It does not enable controllers or set
memory limits. DenseVM records memory.current and memory.stat at probe stages.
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

cgroup="$accounting_parent/densevm-ksm-$$-$(date +%s%N)"
if ! mkdir "$cgroup"; then
  echo "cannot create dedicated memory-accounted cgroup under $accounting_parent" >&2
  exit 3
fi
cleanup() {
  local status=$?
  if ! rmdir "$cgroup" 2>/dev/null; then
    echo "densevm: could not remove cgroup $cgroup; check for surviving probe processes" >&2
  fi
  return "$status"
}
trap cleanup EXIT
if [[ ! -r "$cgroup/memory.current" || ! -r "$cgroup/memory.stat" ]]; then
  echo 'new child cgroup has no memory accounting files; refusing to launch probes' >&2
  exit 3
fi

DENSEVM_CGROUP_PATH="$cgroup" bash -c '
  printf "%s\n" "$BASHPID" > "$DENSEVM_CGROUP_PATH/cgroup.procs" || exit 125
  exec "$@"
' densevm-cgroup-exec "$repeat_script" "${repeat_args[@]}"
exit $?
