# Repeated paired native KSM experiment

Status: **complete**; completed 6 of 6 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Arm order mode: `alternating-control-first-then-ksm-first`. Each trial's first arm is recorded in `summary.json`; alternating mode starts odd trials with control and even trials with KSM. See `summary.json` for per-trial values and medians/ranges. Each trial also keeps a streamed `runner.log` and any completed arm result JSON, including when its pair fails. Temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.

## Run record (added by the operator)

Status: complete, 6 of 6 paired trials. Wrapper exit code: 0.

Command (repository root, commit dc2bc1c plus the Step B guest build):

```sh
TMPDIR=/home/xtrmn8/dv-scratch/tmp experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-26/ksm-content-random-100 --runs 6 --count 8 \
  --guest /home/xtrmn8/dv-scratch/alpine-shared --sudo-ksm --alternate-order \
  --divergence-percent 100 --divergence-content random --divergence-all --settle-secs 60
```

Host: Linux 6.18.68-1-lts; QEMU emulator version 11.1.4. Guest: Alpine
minirootfs 3.24.2 rebuilt with `examples/alpine/prepare.sh` into a new directory
(`alpine-shared`, same archive SHA-256 `c5ca053cfe1d85c5b96dff8b9bc57045f7f184a30ffb6b65776409ca90388677`),
which includes the `ram-shared-pages` agent command. Clones: 8 per arm.
Divergence: 100% of guest RAM pages, random content, written by all clones
(`divergence_scope: "all clones"`), settle 60 s before both clone snapshots.
Guest OOM workload skipped in all 6 trials. Arm order: 3 control-first, 3 KSM-first.

Recorded settings are in `run.json` and each `trial-NN/preflight.json`; the
top-level `summary.json` does not repeat the divergence fields.

Host KSM `run`: 0 before, 0 after the run (`summary.json` `host_ksm_initial`
and `host_ksm_final`; `host_setting_restored: true`). Each trial's
`run-status.json` has `status: complete`, `ksm_run_before: 0`, `restored_to_initial: true`,
and `ksm_run_after_exit: 0`. The KSM arm itself is verified by the harness to observe `run=1`.

Summary values as written in `summary.json` (median, min, max, n = 6):

* `paired_after_pss_reduction_kib`: 34031.5, 31226.0, 35532.0
* `paired_after_ram_mapping_pss_reduction_kib`: 15436.0, 12322.0, 16571.0
* `with_ksm_process_ksm_kib_after`: 21510.0, 21356.0, 22496.0
* `with_ksm_process_ksm_merging_pages_after`: 5385.5, 5356.0, 5640.0
* `with_ksm_ram_mapping_ksm_kib_after`: 18854.0, 18700.0, 19840.0
* `ksm_pages_shared_delta`: 760.0, 733.0, 764.0
* `ksm_pss_delta_kib`: 262747.5, 262572.0, 266579.0
* `ksmd_cpu_ticks_delta`: 180.5, 129.0, 194.0
* `control_baseline_process_ksm_kib` and `control_process_ksm_kib_after`: 0.0 in all 6 trials

Limits: one host, one synthetic Alpine guest, paired arms, and 6 pairs at a
single divergence point. KSM counters and `ksmd` ticks are host-global. The
PSS values are summed QEMU process measurements and do not include all
kernel/KVM allocations. The `ksm_pss_delta_kib` field is reported as written in
`summary.json`; its sign convention is defined by the summarizer and is not
interpreted here. This cell is one point, so it does not establish a monotonic
trend across divergence levels.
