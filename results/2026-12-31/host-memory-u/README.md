# Host memory outside top-level cgroups (U), 2026-12-31

## Result

- Sampler run: `experiments/host-memory/sample.py --out results/2026-12-31/host-memory-u --execute`
- Exit code: `0` (`hm.exit`); `summary.json` status `complete`
- Probes: 12 of 12 completed, each with probe exit code 0
- Windows: 24 of 24 measured (12 baseline, 12 clone); 13 idle windows, all measured
- `samples_with_foreign_qemu`: 0 in every window and in all 6619 samples
- Detection limit (largest absolute idle-to-idle delta U over the 12 idle pairs): **57,606 kB**
- Delta U values are recorded as measured below. The sign and size of a delta are not a pass criterion.

Per window (delta U in kB, from `summary.json`; "exceeds" = |delta| above the 57,606 kB limit):

| Block | VMs | Window | Delta U (kB) | Exceeds limit |
| ---: | ---: | --- | ---: | --- |
| 1 | 8 | baseline | -115,458 | yes |
| 1 | 8 | clone | -11,026 | no |
| 1 | 16 | baseline | -89,748 | yes |
| 1 | 16 | clone | 38,982 | no |
| 2 | 8 | baseline | 52,868 | no |
| 2 | 8 | clone | -39,624 | no |
| 2 | 16 | baseline | -54,866 | no |
| 2 | 16 | clone | -750 | no |
| 3 | 8 | baseline | 95,154 | yes |
| 3 | 8 | clone | 191,518 | yes |
| 3 | 16 | baseline | -84,524 | yes |
| 3 | 16 | clone | 27,684 | no |
| 4 | 8 | baseline | -1,062 | no |
| 4 | 8 | clone | 22,362 | no |
| 4 | 16 | baseline | -48,316 | no |
| 4 | 16 | clone | 32,148 | no |
| 5 | 8 | baseline | -86,464 | yes |
| 5 | 8 | clone | 2,924 | no |
| 5 | 16 | baseline | -49,384 | no |
| 5 | 16 | clone | 51,312 | no |
| 6 | 8 | baseline | 17,884 | no |
| 6 | 8 | clone | 74,428 | yes |
| 6 | 16 | baseline | 117,162 | yes |
| 6 | 16 | clone | 29,194 | no |

Summary of the detection-limit statement, per the sampler's own wording: 8 of the 24 deltas exceed the 57,606 kB detection limit. The other 16 are below it, which means **inconclusive, not zero**. Only the 8 exceeding deltas are above the detection limit set by this run, and even those carry the caveats below. No delta here is a measured cost or benefit of running VMs. The run does not establish that the probes change U.

## What U is

`U = (MemTotal - MemFree) - C`, where `C` sums `memory.current` over the direct children of `/sys/fs/cgroup` (the top-level cgroups). **U includes memory charged to the root cgroup**, which has no `memory.current`, and memory the kernel never charges. U is therefore not "memory charged to no cgroup". The sampler also records `user_slice_kb` (which contains the probe) and `other_top_level_kb` (all other top-level cgroups) separately.

## Desktop, not an isolated host

This run was on a desktop with other processes running throughout. It was not a dedicated benchmark host, and the background load changed during the run.

Processes observed at the start of the run (preflight):

- `skrin` (pid 5744), about 2.5 GB RSS
- `bonnieai run` (pid 1180, a user process; its `codex exec` workers were also part of this load)
- ollama `llama-server` (started shortly before the run), about 1.5 GB RSS
- Playwright Chromium, WebKitWebProcess, and a `claude` session

Changes during the run, as reported by the orchestrator. The times below are the orchestrator's reports, except where this agent observed the state itself; the agent did not measure the exact time of each stop.

- **bonnieai.service user unit** (including its codex exec workers) was stopped and disabled roughly 4 minutes into the run. This agent observed no bonnieai or codex process at 00:35:40 (run started about 00:32).
- **hermes-gateway, ollama, smart-parking-hardware-api, parkflow-dashboard**, and **two smart-parking uvicorn servers** were stopped and disabled later in the run. MemAvailable had risen to about 9.3 GB by then. This agent observed MemAvailable at 9,398,740 kB at 00:38:35.
- No process was restarted, no sampler code was changed, and nothing was rerun to offset these changes.

The stops changed the load on the host during the run. This run does not attribute any part of the U deltas to these processes. Unrelated host activity also moves U, as the sampler's own limit text says.

## Memory before and after

MemAvailable, from `/proc/meminfo` (the sampler floor is `MIN_AVAILABLE_KB = 6,291,456` kB, checked before each probe):

- Before the run: 7,882,416 kB at 00:31:38 (preflight recheck). Probe 1 recorded `host_mem_available_kib_at_start` 7,845,284 kB.
- During the run, from `samples.jsonl`: min 4,686,100 kB, max 10,164,720 kB over 6619 samples. Readings taken by this agent during the run ranged from 6.8 to 10.2 GB, so the value swung around the floor. The sampler gates only before each probe, and all 12 probes started. A sample below the floor mid-probe is not a violation of the gate.
- After the run: 5,749,660 kB at 00:56:25 (read right after the exit file was written, while VM teardown may still have been in progress), 8,627,652 kB at 00:56:44, and 8,634,648 kB at about 00:57.

## Commands and environment

- Smoke run (not evidence; in `~/dv-scratch/hm-smoke`, not committed): `python3 experiments/host-memory/sample.py --out ~/dv-scratch/hm-smoke --counts 2 --blocks 1 --null-secs 10 --execute`, exit 0, status complete, 1/1 probes.
- Real run: `python3 experiments/host-memory/sample.py --out results/2026-12-31/host-memory-u --execute`, stdout and stderr captured in `hm.log`, exit code in `hm.exit`. Run in the background. Parameters from `summary.json`: blocks 6, counts [8, 16], null_secs 60, settle_secs 10, sample_interval 0.2 s, trim_secs idle [2.0, 2.0], baseline [1.5, 0.2], clone [2.0, 2.0].
- Probe command (block 1, count 8, as recorded): `experiments/cgroup/run-probe.sh --out <scratch>/block-01-count-08 --count 8 --skip-guest-oom --divergence-percent 0 --vcpus 1 --ram-mib 128 --settle-secs 10`. Each probe's `block-NN-count-NN.json` records `guest.kind` = `synthetic-initramfs`. The probe uses a synthetic initramfs guest, not a Debian or Alpine disk image, so no `disk_sha256` or `agent_sha256` applies to this run.
- Commit (code): `fd05ef99a5d6402e90da506f52df26c21bbc2ec1` (main at the start of this task).
- Kernel: `uname -r` = `6.18.68-1-lts`
- QEMU: `QEMU emulator version 11.1.4`
- KSM: `/sys/kernel/mm/ksm/run` = 0 before the run (preflight) and in each probe's `ksm_run`.
- No QEMU process remained after the run (`pgrep -x qemu-system-x86` returned nothing).

## Sampler output fields

`summary.json` keys: `schema_version`, `status`, `error`, `probes_requested`, `probes_completed`, `probes`, `idle_windows`, `idle_to_idle_delta_U_uncharged_to_top_level_cgroups_kb`, `detection_limit_kb`, `top_level_cgroups`, `kernel`, `counts`, `blocks`, `null_secs`, `settle_secs`, `sample_interval_secs`, `trim_secs`.

Each window records `status`, `samples`, `samples_with_foreign_qemu`, `samples_without_u`, median, min, max of U, `median_other_top_level_kb`, `delta_U_uncharged_to_top_level_cgroups_kb`, `delta_other_top_level_kb`, and `exceeds_detection_limit`.

`samples.jsonl.gz` (gzip -9 of the sampler's `samples.jsonl`, 6619 lines) has per sample: `t`, `epoch`, `phase`, `vms`, `mem_total_kb`, `mem_free_kb`, `mem_available_kb`, `h_kb`, `c_kb`, `U_uncharged_to_top_level_cgroups_kb`, `user_slice_kb`, `other_top_level_kb`, `foreign_qemu`, `cgroup_bytes`.

## Limits

- U includes root-cgroup memory and kernel memory that is never charged. It is not a measure of memory charged to no cgroup.
- Unrelated host activity moves U. This is a desktop with other processes running, and the background load changed during the run (see above).
- 12 idle-to-idle pairs set the detection limit (57,606 kB). It is an estimate from this run only and says nothing about other runs.
- A delta below the detection limit is inconclusive, not evidence of zero cost. Deltas above it are still not a demonstrated cost.
- Two configurations only (counts 8 and 16 at 128 MiB guests, one vCPU). This run does not establish general KSM benefit, maximum density, or behaviour on other hosts or workloads.
- The probe's clone windows depend on `--settle-secs 10`; the sampler's own text notes that short settles can leave a window unmeasured. All clone windows here were measured.
- MemAvailable crossed the 6,291,456 kB floor during the run, and the run reached 5.7 GB at one reading after exit. The gate applies before each probe only; it is not a continuous guarantee.
- No claim is made about the density, the guest workload, or the probe's effect on host memory beyond the windows recorded here.

## Files

- `hm.log`: sampler stdout and stderr, copied from `~/dv-scratch/hm.log`
- `hm.exit`: sampler exit code (0)
- `summary.json`, `summary.md`: sampler outputs (raw)
- `block-NN-count-NN.json`, `block-NN-count-NN.log`: per-probe results and logs (raw)
- `samples.jsonl.gz`: all samples (gzip of the sampler's `samples.jsonl`)
- `SHA256SUMS`: checksums of every file in this directory except itself
