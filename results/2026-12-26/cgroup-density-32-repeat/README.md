# Repeated 32-clone cgroup memory sample

A second run of the same 32-guest probe as
[`cgroup-density-32`](../cgroup-density-32/README.md): 32 ordinary baseline
guests against 32 DenseVM template clones, one vCPU and 128 MiB RAM each,
inside a fresh delegated cgroup-v2 child. KSM was off, requested divergence was
0%, and guest OOM was skipped. Both runs are sequential on the same host
(QEMU 11.1.4 / Linux 6.18.68-1-lts). The cgroup had no `memory.max` limit.

The repeat's preflight passed with 7,044,144 KiB available at start, which is
the same host state as run 1 (6,160,384 KiB threshold).

| Stage | Run | QEMU-process PSS (KiB) | `memory.current` (bytes) | `anon` (bytes) | `file` (bytes) | `kernel` (bytes) | `sec_pagetables` (bytes) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 32 ordinary VMs at readiness | run-01 | 5,249,493 | 5,445,316,608 | 5,368,958,976 | 14,548,992 | 53,104,640 | 7,835,648 |
| 32 ordinary VMs at readiness | run-02 | 5,250,608 | 5,445,824,512 | 5,369,724,928 | 11,202,560 | 50,446,336 | 5,640,192 |
| 32 clones before requested divergence | run-01 | 1,161,167 | 1,377,800,192 | 1,153,945,600 | 171,528,192 | 51,417,088 | 6,815,744 |
| 32 clones before requested divergence | run-02 | 1,160,253 | 1,359,925,248 | 1,153,163,264 | 154,746,880 | 51,560,448 | 6,815,744 |
| 32 clones after 0% requested divergence | run-01 | 1,161,371 | 1,379,704,832 | 1,153,945,600 | 171,528,192 | 51,417,088 | 6,815,744 |
| 32 clones after 0% requested divergence | run-02 | 1,160,470 | 1,361,154,048 | 1,153,163,264 | 154,746,880 | 51,560,448 | 6,815,744 |

Baseline-minus-clone `memory.current` before divergence was 4,067,516,416
bytes in run 01 and 4,085,899,264 bytes in run 02. The stage-level values
above come directly from
[`cgroup-summary.csv`](cgroup-summary.csv), which summarizes both raw JSON
files. All `memory.events` max/high/OOM counters in both runs are zero.

## Limits

- Two sequential runs on one host. Cache conditions differed between runs
  (run 02 had lower baseline `file` charge), so the numbers are not an average
  or an interval.
- The cgroup covers only memory charged to the temporary child. It does not
  prove all KVM or host-kernel allocations are charged there.
- The probe writes a full 64 MiB disk region, so overlay allocation is not an
  idle-storage measurement.
- This is not a whole-host memory result and not a capacity limit. Maximum
  density was not measured.

## Reproduce

Run only when the runner's memory preflight passes and a delegated writable
memory-controller parent exists:

```sh
experiments/cgroup/run-probe.sh \
  --out /path/with/a/short/socket-safe-name/run-02 \
  --count 32 --vcpus 1 --ram-mib 128 \
  --skip-guest-oom --divergence-percent 0
python3 experiments/cgroup/summarize_probe.py \
  --out results/2026-12-26/cgroup-density-32-repeat/cgroup-summary.csv \
  results/2026-12-26/cgroup-density-32/run-01.json \
  results/2026-12-26/cgroup-density-32-repeat/run-02.json
```

Raw run data: [`run-01`](../cgroup-density-32/run-01.json) and [`run-02`](run-02.json).
