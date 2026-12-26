# Current 32-clone cgroup memory sample

One current-build probe compared 32 ordinary baseline guests with 32 DenseVM
template clones, each with one vCPU and 128 MiB RAM, inside a fresh delegated
cgroup-v2 child. KSM was off, requested RAM divergence was 0%, and guest OOM
was skipped. Host: QEMU 11.1.4 / Linux 6.18.68-1-lts. The host reported
7,044,144 KiB available against the probe's 6,160,384 KiB preflight threshold.
The wrapper created and removed its own child scope without changing host
controller settings; it applied no cgroup memory limit.

| Stage | QEMU-process PSS (KiB) | Cgroup `memory.current` (bytes) | `anon` (bytes) | `file` (bytes) | `kernel` (bytes) | `sec_pagetables` (bytes) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 32 ordinary VMs at readiness | 5,249,493 | 5,445,316,608 | 5,368,958,976 | 14,548,992 | 53,104,640 | 7,835,648 |
| 32 clones before requested divergence | 1,161,167 | 1,377,800,192 | 1,153,945,600 | 171,528,192 | 51,417,088 | 6,815,744 |
| 32 clones after 0% requested divergence | 1,161,371 | 1,379,704,832 | 1,153,945,600 | 171,528,192 | 51,417,088 | 6,815,744 |

Baseline-minus-clone `memory.current` was 4,067,516,416 bytes before
divergence. The clone phase had about 150 MiB more file-cache charge than the
baseline phase; its anonymous charge was about 4.22 GB lower. This is one
sequential observation and not a general or whole-host memory-saving claim.
The cgroup had no `memory.max` limit and all `memory.events` max/OOM counters
were zero. `memory.peak` is the scope's cumulative high-water mark and remains
the baseline value after clones start; it is not a clone-only peak.

The cgroup includes only memory charged to this temporary child. It does not
prove that all KVM or host-kernel allocations are charged there. The probe
also writes its full 64 MiB disk-isolation region, so its allocated overlay is
not an idle-storage measurement. PSS and cgroup values overlap and must not be
added together.

Raw JSON is [`run-01.json`](run-01.json); the three measured stages are in
[`cgroup-summary.csv`](cgroup-summary.csv). Regenerate the CSV with:

```sh
python3 experiments/cgroup/summarize_probe.py \
  results/2026-12-26/cgroup-density-32/run-01.json \
  --out results/2026-12-26/cgroup-density-32/cgroup-summary.csv
```

The tested 16-clone two-run sample is [here](../cgroup-density-16/README.md).

Reproduce only when the runner's memory-availability preflight passes and a
delegated writable memory-controller parent already exists:

```sh
experiments/cgroup/run-probe.sh \
  --out /path/with/a/short/socket-safe-name/run-01 \
  --count 32 --vcpus 1 --ram-mib 128 \
  --skip-guest-oom --divergence-percent 0
```
