# Repeated paired native KSM experiment

Status: **complete**; completed 6 of 6 requested pairs.

Host KSM run value: 0 before, 0 after; restoration verified: True.

Arm order mode: `alternating-control-first-then-ksm-first`. Each trial's first arm is recorded in `summary.json`; alternating mode starts odd trials with control and even trials with KSM. See `summary.json` for per-trial values and medians/ranges. Each trial also keeps a streamed `runner.log` and any completed arm result JSON, including when its pair fails. Temporary RAM and disk artifacts are removed after each pair. KSM counters and ksmd CPU ticks are host-global, so unrelated host activity can affect them. A median is descriptive, not proof of causation.

## Run record (added by the operator)

Status: complete, 6 of 6 paired trials. Wrapper exit code: 0.

Command (repository root, commit dc2bc1c plus the Step B guest build):

```sh
TMPDIR=/home/xtrmn8/dv-scratch/tmp experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-26/ksm-content-shared-100 --runs 6 --count 8 \
  --guest /home/xtrmn8/dv-scratch/alpine-shared --sudo-ksm --alternate-order \
  --divergence-percent 100 --divergence-content shared --divergence-all --settle-secs 60
```

Host: Linux 6.18.68-1-lts; QEMU emulator version 11.1.4. Guest: Alpine
minirootfs 3.24.2 (`alpine-shared`, same archive SHA-256 as Step A, rebuilt with the
`ram-shared-pages` agent command). Clones: 8 per arm. Divergence: 100% of pages, shared content
(`ram-shared-pages`), written by all clones, settle 60 s before both clone snapshots.
Guest OOM workload skipped. Arm order: 3 control-first, 3 KSM-first.

Host KSM `run`: 0 before, 0 after (`summary.json` `host_ksm_initial` and
`host_ksm_final`; `host_setting_restored: true`). Each trial's `run-status.json`
has `status: complete`, `ksm_run_before: 0`, `ksm_run_after_exit: 0`, `restored_to_initial: true`.

Summary values as written in `summary.json` (median, min, max, n = 6):

* `paired_after_pss_reduction_kib`: 264325.0, 256221.0, 268297.0
* `paired_after_ram_mapping_pss_reduction_kib`: 245576.5, 237283.0, 249648.0
* `with_ksm_process_ksm_kib_after`: 283394.0, 279308.0, 283768.0
* `with_ksm_process_ksm_merging_pages_after`: 70896.5, 70014.0, 71006.0
* `with_ksm_ram_mapping_ksm_kib_after`: 280738.0, 276652.0, 281112.0
* `ksm_pages_shared_delta`: 8928.0, 8821.0, 8975.0
* `ksm_pss_delta_kib`: 33236.0, 32752.0, 40791.0
* `ksmd_cpu_ticks_delta`: 115.5, 80.0, 130.0
* `control_baseline_process_ksm_kib` and `control_process_ksm_kib_after`: 0.0 in all 6 trials

Limits: one host, one synthetic Alpine guest, paired arms, and 6 pairs at a
single divergence point. KSM counters and `ksmd` ticks are host-global. The
PSS values are summed QEMU process measurements and do not include all
kernel/KVM allocations. The `ksm_pss_delta_kib` field is reported as written in
`summary.json`; its sign convention is defined by the summarizer and is not
interpreted here. This cell is one point, so it does not establish a monotonic
trend across divergence levels or a comparison with the other content cells.
