# Repeated paired native KSM experiment

Status: **complete**; completed 12 of 12 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Arm order mode: `alternating-control-first-then-ksm-first`. Each trial's first arm is recorded in `summary.json`; alternating mode starts odd trials with control and even trials with KSM. See `summary.json` for per-trial values and medians/ranges. Each trial also keeps a streamed `runner.log` and any completed arm result JSON, including when its pair fails. Temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.

## Run record (added by the operator)

Status: complete, 12 of 12 paired trials. Exit code of the wrapper: 0.

Command (repository root, `cargo build` debug binary, commit dc2bc1c):

```sh
TMPDIR=/home/xtrmn8/dv-scratch/tmp experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-26/ksm-alpine-eight-clone-12 --runs 12 --count 8 \
  --guest /home/xtrmn8/dv-scratch/alpine --divergence-percent 0 \
  --sudo-ksm --alternate-order
```

`TMPDIR` points the harness's temporary directories at ext4 scratch space. The
first attempt used the default `/tmp` (tmpfs) and the probe refused it with
"quota enforcement enabled"; that attempt wrote no completed pair. It is kept,
unmodified, at `results/2026-12-26/ksm-alpine-eight-clone-12-attempt1-failed-tmpfs-quota/`
and is superseded by this directory. It is not part of this result.

Host: Linux 6.18.68-1-lts; QEMU emulator version 11.1.4. Guest: Alpine
minirootfs 3.24.2 (`alpine-ext4-v1`), archive SHA-256
`c5ca053cfe1d85c5b96dff8b9bc57045f7f184a30ffb6b65776409ca90388677`.
Clones: 8 per arm, divergence 0%, guest OOM workload skipped (`guest_oom_skipped: true`
in all 12 trials). Arm order: 6 control-first, 6 KSM-first.

Host KSM `run`: 0 before, 0 after the run (`summary.json` `host_ksm_initial`
and `host_ksm_final`, `host_setting_restored: true`). Each trial's
`run-status.json` records `ksm_run_before` 0 and `ksm_run_after_exit` 0.

Isolation fields recorded by the probe are `true` wherever evaluated. The
`null` values in the result JSON are all inside the skipped `guest_oom` block.

Summary values as written in `summary.json` (median, min, max, n = 12):

* `paired_after_pss_reduction_kib`: 22242.5, 21103.0, 23226.0
* `paired_after_ram_mapping_pss_reduction_kib`: 6526.5, 5039.0, 8040.0
* `with_ksm_process_ksm_kib_after`: 10042.0, 8764.0, 11556.0
* `with_ksm_process_ksm_merging_pages_after`: 2638.0, 2226.0, 2971.0
* `with_ksm_ram_mapping_ksm_kib_after`: 8040.0, 6916.0, 9404.0
* `ksm_pages_shared_delta`: 560.5, 507.0, 608.0
* `ksm_pss_delta_kib`: -1651.0, -4000.0, -276.0
* `ksmd_cpu_ticks_delta`: 12.0, 11.0, 13.0
* `control_baseline_process_ksm_kib` and `control_process_ksm_kib_after`: 0.0 in all 12 trials

Limits: one host, one synthetic Alpine guest, paired arms, and 12 pairs at a
single divergence point. KSM counters and `ksmd` ticks are host-global. The
PSS values are summed QEMU process measurements and do not include all
kernel/KVM allocations. Cgroup `file` charges vary between arms. The result
does not establish whole-host savings, a density gain, or a monotonic trend.
