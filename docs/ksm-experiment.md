# Paired KSM experiment

`experiments/ksm/run.sh` runs the same DenseVM probe twice: first with template
copy-on-write only, then with QEMU KSM eligibility enabled while Linux KSM is
temporarily active. The default experiment uses two clones, zero requested
divergence, and skips the guest OOM workload to keep the comparison bounded.
Both runs use the same clone count, guest, divergence percentage, and workload
options.

Build DenseVM and run the read-only preflight:

```sh
cargo build
experiments/ksm/run.sh --check-only
```

The preflight reports whether `/sys/kernel/mm/ksm/run` is readable and whether
the host starts with KSM disabled (`0`) or enabled (`1`). If it starts disabled
and is not writable,
the explicit `--sudo-ksm` option uses `sudo` only for the KSM `run` switch;
DenseVM and its QEMU children remain under the invoking user. The script asks
for sudo credentials before beginning the control run, then uses noninteractive
`sudo tee` to enable KSM for the second probe and restore the original value.
Without that option, the process itself must be allowed to write the control.
The read-only `--check-only` command does not authenticate sudo; its `ready`
status means the requested write mode and prerequisites are available, not
that sudo credentials have been verified. The actual run verifies credentials
before starting either probe.

When using sudo for only the sysfs writes, run:

```sh
experiments/ksm/run.sh \
  --out /path/to/new-output-directory \
  --count 2 \
  --divergence-percent 0 \
  --sudo-ksm
```

If the current user already has write access, omit `--sudo-ksm`. The regular
invocation is:

```sh
experiments/ksm/run.sh \
  --out /path/to/new-output-directory \
  --count 2 \
  --divergence-percent 0
```

Pass `--guest DIR` to compare using a prepared guest. Guest OOM testing is
skipped by default; `--include-guest-oom` opts into that workload. If the host
already has KSM enabled, the control leaves QEMU RAM non-mergeable and the KSM
arm requests QEMU's mergeable-memory mode; the host setting stays enabled
throughout and the summary labels the pair `host-pre-enabled`. When the host
starts disabled, the original toggle and restore flow is used and the summary
labels it `host-toggled`. Other initial states and existing output paths are
rejected. The harness checks the `run` value between phases and after the KSM
probe. In direct
mode, DenseVM's `KsmGuard` enables KSM and restores it. In `--sudo-ksm` mode,
the harness toggles only the `run` control while DenseVM observes the already
enabled state; an exit trap attempts to restore the original `0` after errors,
INT, TERM, or HUP. It forwards those signals to an active DenseVM probe before
restoring KSM. `run-status.json` records the final observed value and whether it
matches the initial state. Sudo credentials are refreshed before restoration
if their timestamp expired. If another host actor changes KSM to a different
state during the run (such as `run=2` for unmerging), cleanup refuses to
overwrite an observed mismatch and records it. The restore check follows sudo
authentication to catch changes during a password prompt. The sysfs interface
does not provide an atomic compare-and-swap, so coordinate with administrators
to avoid concurrent KSM changes during the final check/write. SIGKILL, power
loss, or a sudo policy that prevents the final write can bypass or defeat
cleanup; inspect the recorded status and host setting after any interrupted
run.

The output directory contains:

* `preflight.json`: host permissions, initial KSM state, and run configuration.
  `ksm_write_mode` records whether the harness uses direct writes or the
  explicitly requested sudo-only control path.
* `template-cow/result.json`: control probe.
* `template-cow-plus-ksm/result.json`: KSM-enabled probe.
* `comparison.json`: paired clone PSS, RAM-mapping PSS, KSM counter deltas, and
  `ksmd` CPU ticks.
* `run-status.json`: completion/failure stage and KSM restoration check.

For repeated paired runs, use `experiments/ksm/repeat.py`. It starts a fresh
`run.sh` pair for every trial, gives each pair a temporary directory, retains
the compact result/provenance/status JSON under the requested output, removes
temporary RAM/disk artifacts, and writes per-trial values plus medians/ranges
to `summary.json`. Example from the repository root:

```sh
experiments/ksm/repeat.py \
  --out results/2026-12-24/native-ksm/repeated-5 \
  --runs 5 --count 2 --divergence-percent 0 --sudo-ksm
```

The default runs the template-COW control before the template-COW-plus-KSM arm
for every pair. Use `--alternate-order` to start odd pairs with the control and
even pairs with KSM. This balances a fixed first-arm effect across an even
number of trials; it does not remove cache noise or other host interference.
The selected order is stored in each trial's `run-status.json` and in
`summary.json`. The summary also reports arm-order counts and separate medians
and ranges for each order. When the probe exposes cgroup-v2 accounting, each
paired arm summary preserves `memory.current`, selected `memory.stat` fields,
`memory.peak`, and memory-event counters at the conventional baseline, before
divergence, and after divergence. It reports baseline-to-clone and
divergence-phase deltas plus control-minus-KSM differences; missing accounting
stays unknown.
The divergence interval begins after clone startup and the initial KSM scan,
so it does not estimate the full memory cost of creating or merging the clones.

```sh
experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-6 \
  --runs 6 --count 8 --divergence-percent 0 --sudo-ksm --alternate-order
```

Run it in a visible terminal so sudo can prompt. The script requires a new
output directory and records whether the host KSM state matches its initial
value at the end. If a trial fails, it stops and saves an incomplete summary.

The probe, `run.sh`, `repeat.py`, and `run-ksm-repeat.sh` accept three
divergence options. The defaults preserve the prior behavior. The harness records
all three in its metadata and in `comparison.json`; the probe's `result.json`
records `--divergence-all` as `divergence_scope`:

* `--divergence-content random|shared` (default `random`). `random` writes
  independent guest random bytes, which KSM cannot merge. `shared` uses the
  guest agent command `ram-shared-pages N MARKER`: the bytes of each page depend
  only on its page index, and byte 0 is `MARKER`. Every writing clone uses the
  same marker, then a clone other than A re-marks its first page for the
  isolation check, so that one page still differs between clones.
* `--divergence-all` (default off) makes every clone write the requested pages.
  Without it only clone A diverges.
* `--settle-secs N` (0 to 300, default 0) sleeps immediately before both the
  pre-divergence and post-divergence clone snapshots.

Shared pages have an identical counterpart only when more than one clone writes
them, so a `shared` run needs `--divergence-all`; with clone A alone diverging,
its pages have nothing to merge with. The summarizer rejects arms whose
`divergence_all`, content, or settle values differ. Older results without the
fields count as false, `random`, and 0, except that a recorded `divergence_scope`
of `all clones` counts as `divergence_all` true.

For the standard 0/5/10/25/50/100% divergence sweep, the driver runs repeated
pairs at each point and writes a top-level `sweep.json` plus one subdirectory
per percentage:

```sh
experiments/ksm/divergence_sweep.py \
  --out results/2026-12-24/native-ksm/divergence-six-point \
  --runs-per-point 3 --count 2 --sudo-ksm
```

This is 18 paired experiments. It requires KSM to begin at `run=0`; each pair
restores that setting before the next point. Run it from a visible terminal so
sudo can authenticate. It preserves compact JSON, not large temporary RAM or
disk images. The sweep stops on the first failed pair and records partial
progress and the final KSM state.

To run the same sweep with separate cgroup scopes for both arms and balanced
first-arm order, use the cgroup wrapper. Six pairs per point gives three pairs
in each order and 36 pairs total:

```sh
experiments/cgroup/run-ksm-divergence-sweep.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6 \
  --runs-per-point 6 --count 8 --sudo-ksm --alternate-order
```

Each point saves per-trial cgroup snapshots and summaries for baseline-to-clone
and divergence-phase deltas. The wrapper requires an existing delegated memory
controller and does not change host controller settings or memory limits.
Use `--percentages 50,100` to run selected standard points independently. The
repeat harness preserves a streamed `runner.log` and every completed arm's raw
result JSON when a pair fails, so a failed point can be diagnosed and rerun
without repeating earlier points.

Plot the saved consolidated six-point sweep (including medians and observed
ranges) with:

```sh
experiments/ksm/plot_divergence_sweep.py \
  results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/consolidated-sweep.json \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/divergence.svg
```

The plotter uses base R via `Rscript` and writes a companion CSV. It can also
combine multiple disjoint `sweep.json` files when a run is split across retries;
overlapping percentage points are rejected. The consolidated JSON records the
raw source manifests and selects only complete points.

The original six-point native sweep predates per-process `/proc/PID/ksm_stat`
and smaps KSM collection. A repeated instrumented sweep now exists at
[`divergence-six-point-post-instrumentation`](../results/2026-12-24/native-ksm/divergence-six-point-post-instrumentation/README.md).
It completed 18 pairs with host KSM restored to `run=0`. Clone QEMU processes
showed KSM merging in every KSM arm at every divergence point, but the
per-process merged-page counts, KSM KiB, process profit, and PSS reduction had
no monotonic relationship to requested divergence in these three-run samples.
This remains one host and one synthetic workload; global KSM counters are
unattributed, and net whole-host savings are not established.

An eight-clone, three-pair zero-divergence repeat also completed at
[`eight-clone-repeat-3`](../results/2026-12-25/native-ksm/eight-clone-repeat-3/README.md).
The KSM arm showed lower clone PSS in each pair, with median 8,096 KiB lower
PSS in the RAM mapping and 9,552 KiB of RAM-mapping KSM across eight clone
processes. Its conventional baseline QEMU processes were mergeable but had
zero merged pages and negative process profit. The result does not include
complete kernel/KVM accounting or establish a general density gain.
The first cgroup-scoped follow-up at
[`eight-clone-cgroup-repeat-3`](../results/2026-12-25/native-ksm/eight-clone-cgroup-repeat-3/README.md)
reused one cgroup. The corrected separate-arm run at
[`eight-clone-cgroup-isolated-arms-3`](../results/2026-12-25/native-ksm/eight-clone-cgroup-isolated-arms-3/README.md)
still had a 217 MB median `file`-charge difference at clone snapshots. Its
cgroup total remains inconclusive for KSM savings; separate cgroups do not
equalize file-cache charge ownership. A later six-point sweep balanced arm order
and used separate cgroup scopes, completing six pairs at each divergence level.
It found positive median control-minus-KSM `anon` growth at every level but no
monotonic trend. This is still a one-host synthetic workload and does not
resolve complete host accounting or cache-attribution limits. See the
[completed sweep](../results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md)
and [`docs/cgroup-memory-accounting.md`](cgroup-memory-accounting.md).

The summary rejects pairs with different clone counts, guest RAM sizes,
divergence sizes or scopes, guest image provenance, QEMU/kernel versions, or
host page-size/KVM configuration. It also verifies that the control result
observed KSM `run=0` and the KSM result observed `run=1`; canonical numeric
strings from sysfs are normalized to integers. Missing measurements stay
`null`. Fresh result JSON also carries the per-process and RAM-mapping
`KSM` values from `/proc/smaps`; pair summaries preserve these as
`clone_ksm_kib` and `ram_mapping_ksm_kib` before and after divergence. Older
result files without the field remain explicitly unknown. Fresh probe
snapshots also capture each QEMU process's `/proc/PID/ksm_stat`; paired
summaries aggregate `ksm_rmap_items`, `ksm_merging_pages`, `ksm_zero_pages`, and
`ksm_process_profit` separately for each phase, and count QEMU processes with
`ksm_mergeable` and `ksm_merge_any` set. These process-specific fields improve
attribution but still include all KSM-eligible mappings in that QEMU process,
not just the template RAM file. Conventional baseline VM process KSM status is
captured too. `densevm stats` reports its aggregate under `baseline_ksm`, and
KSM pair/repeat summaries retain baseline process PSS and KSM telemetry.
A live two-clone QEMU/KVM probe on
QEMU 11.1.4 / Linux 6.18.68-1-lts confirmed that baseline and clone QEMU
processes exposed the file. With host KSM at `run=0`, all reported zero
merging/zero pages and zero KSM KiB before and after divergence. This validates
collection only, not positive merging. See the compact
[`QEMU process KSM-stat smoke`](../results/2026-12-24/ksm-qemu-probe-smoke.json).
KSM counters and `ksmd` CPU ticks are host-global; other processes can affect
them. The PSS values are summed QEMU process measurements and do not include
all kernel/KVM allocations. A positive `pages_shared` delta alone does not
prove those pages came from DenseVM.

Historical read-only permission checks and refusals remain in
`results/2026-10-24/ksm-comparison-blocked/` and
`results/2026-11-14/ksm-permission-check.json`. On 2026-12-24, an authorized
native-host paired run completed using the explicit sudo-only switch path:
control with host `run=0`, KSM arm with `run=1`, and verified restoration to
`run=0`. A separate run began with KSM already enabled, held it at `run=1` for
both arms, and compared QEMU non-mergeable versus mergeable RAM. Raw result
JSON, preflight, restoration status, and checksums are in
[`native KSM results`](../results/2026-12-24/native-ksm/README.md). Follow-up
work added five paired repetitions and three pairs at each of six divergence
levels. The PSS difference remained in a narrow band and host
`pages_sharing` stayed near 16–17 pages, without a divergence-dependent trend.
The later [post-instrumentation five-pair repeat](../results/2026-12-24/native-ksm/post-instrumentation-5/README.md)
shows process-specific KSM merging in both clone QEMU processes in every KSM
arm: median 774 `ksm_merging_pages` and 2,412 KiB KSM in clone RAM mappings;
control clones reported none. This establishes that KSM merged pages in the
measured clone processes. It does not make the 5,628 KiB median whole-process
PSS gap a causal saving estimate: the RAM-mapping PSS gap was 926 KiB, all
QEMU mappings contribute to process telemetry, and process/runtime state can
vary. The process-level evidence and global counters do not establish net
whole-host savings or a divergence-dependent benefit for this setup. They do
not establish KSM's value for other workloads. Linux's process-profit metric
is an approximate saved-bytes measure that includes rmap metadata cost; the
conventional baseline QEMU processes were mergeable but showed zero merged
pages and negative process profit. See the [kernel KSM documentation](https://docs.kernel.org/admin-guide/mm/ksm.html).

A bounded nested-KVM pilot did run the paired experiment inside a disposable
Alpine guest. It observed positive guest-kernel KSM counter deltas and restored
the guest KSM switch. The outer host KSM switch stayed at `0`; those measurements
do not establish native-host sharing or density. Full method, raw results, and
the temporary QEMU 11.0.5 machine-pin diff are recorded in
[`nested-KVM pilot`](../results/2026-12-24/nested-ksm/README.md).
The follow-up nested sweep exercised 0%, 5%, 10%, 25%, 50%, and 100% writes to
one clone's 32 MiB RAM test region. It preserved a stale-image rejection and a
disk-full failure, while indexing clean runs for all six points. It remained
nested-only; PSS was noisy and did not establish native-host savings. See the
[`nested divergence sweep`](../results/2026-12-24/nested-ksm/divergence-sweep/README.md)
for run details, checksums, and limitations.
