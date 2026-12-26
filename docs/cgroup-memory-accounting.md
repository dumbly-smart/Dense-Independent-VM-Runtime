# Cgroup memory accounting

Process PSS does not include every memory charge associated with a QEMU guest.
On a delegated Linux cgroup v2 host, the optional wrapper records the memory
controller's `memory.current` and `memory.stat` alongside the existing PSS
snapshots:

```sh
cargo build
experiments/cgroup/run-probe.sh \
  --out /path/to/new-output-directory \
  --count 2 \
  --skip-guest-oom \
  --divergence-percent 0
```

The wrapper finds a writable ancestor where the `memory` controller is already
enabled, creates a temporary child cgroup, and runs only the DenseVM probe
process tree inside it. It removes that child on exit. It does not enable a
controller, set a memory limit, or move unrelated processes. If no suitable
delegated cgroup exists, it refuses to run. Set `DENSEVM_BIN` to choose a built
DenseVM executable.

The result stores cgroup samples at conventional baseline readiness and at the
templated-clone snapshots before and after requested divergence. Each sample
contains the cgroup path, `memory.current`, and the full parsed `memory.stat`
map. `memory.stat` contains both byte-valued memory fields and non-byte
counters such as `pgfault`, so its JSON field name is intentionally unit
neutral. Without the wrapper, these fields say `not-requested`. PSS remains a
separate measurement; do not add PSS to cgroup memory because the values overlap.

When available, each sample also records `memory.peak` as
`memory_peak_bytes`, and cumulative `memory.events` counters as
`memory_events`. Missing or malformed optional files are `null` with a
corresponding error field; they do not turn an otherwise valid sample into
zero or make the VM run fail. `memory.peak` is a cgroup-lifetime high-water
mark, so repeated stage samples are not independent per-stage peaks.
`memory.events` counters are cumulative too; the persistent-sweep summary
reports their delta from clone startup to post-divergence. These counters help
identify proximity to limits and cgroup OOM activity, but a zero OOM counter
does not prove that the host had no memory pressure outside the measured
cgroup.

The persistent clone runner also samples cgroup-v2 memory at four stages:
before clone creation, after all clones start, after requested RAM/disk
divergence, and after clone 1 stops while siblings remain live. By default it
resolves the current process's cgroup-v2 membership; set `DENSEVM_CGROUP_PATH`
to sample an explicit cgroup. Missing or malformed files produce an
`unavailable` sample and do not invalidate the VM run. The persistent sweep
summary reports cgroup deltas separately from QEMU PSS.

For paired KSM experiments, use the dedicated wrapper:

```sh
experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-isolated-arms-3 \
  --runs 3 \
  --count 8 \
  --divergence-percent 0 \
  --sudo-ksm
```

The wrapper finds an already delegated memory-controller parent and passes it
to the KSM harness. The harness creates a separate temporary cgroup for each
control or KSM probe arm, records `memory.current` and `memory.stat` at that
probe's baseline and clone snapshots, then removes that arm's cgroup. The
repeat driver stays outside those child scopes. This keeps the control and
KSM arm charges separate and avoids retaining one cgroup across all pairs. It
does not enable controllers or set memory limits. `--sudo-ksm` is passed
through to the KSM harness, which uses sudo only for KSM sysfs writes. If the
host has no writable delegated memory parent, the wrapper exits before
starting QEMU.

Separate cgroups do not guarantee cold or identical page-cache conditions.
Linux can retain or reassign file-cache charges across scope lifetimes, and
the first toucher can affect which cgroup is charged. The output preserves
each arm's raw cgroup snapshots; compare them with PSS and disclose
page-cache conditions. This remains a cgroup-scoped view, not a complete
host-memory inventory.

Two eight-clone KSM/cgroup runs are recorded. The first used one scope for all
arms and trials; its file-cache charges carried over. The second used separate
arm scopes, but clone-stage median cgroup `file` charge still differed by
217,260,032 B (KSM lower), making the total memory comparison inconclusive.
The second run's process-PSS result does not resolve that file-cache
attribution problem. See the [first run](../results/2026-12-25/native-ksm/eight-clone-cgroup-repeat-3/README.md)
and [separate-arm run](../results/2026-12-25/native-ksm/eight-clone-cgroup-isolated-arms-3/README.md).

Linux documents that cgroup v2 accounts major user and kernel memory classes,
but says its coverage is not completely watertight. `memory.stat` includes
kernel fields such as `kernel`, `pagetables`, and `sec_pagetables`; on x86 and
arm64, `sec_pagetables` includes KVM MMU allocations. This provides evidence
about charged kernel/KVM memory, not a complete inventory of all host kernel
allocations. See the [Linux cgroup v2 memory controller documentation](https://docs.kernel.org/7.1/admin-guide/cgroup-v2.html).

## Current sample

[`results/2026-10-24/cgroup-memory-summary.json`](../results/2026-10-24/cgroup-memory-summary.json)
summarizes two two-VM runs with 256 MiB configured RAM per guest and 0% requested
divergence. Each raw probe contains baseline and clone PSS and cgroup snapshots.
Across the runs, baseline process PSS was 406,919–424,456 KiB and clone PSS was
112,826–114,462 KiB. Baseline cgroup `memory.current` was 427,040,768–457,453,568
bytes; clone cgroup `memory.current` before divergence was 301,002,752–383,746,048
bytes. Cgroup `kernel` charges were 3,432,448–3,960,832 bytes for baseline and
7,823,360–7,847,936 bytes for the clone phase. Baseline `sec_pagetables` varied
from 122,880 to 745,472 bytes; the clone phase measured 409,600 bytes.

These are two sequential samples, not a controlled estimate of all host RAM;
`memory.current` varied with page-cache residency. The clone cgroup includes
the shared RAM file and disk page cache. Cgroup
charges for shared page-cache pages can depend on which cgroup first faulted
them in. The data shows why process PSS and cgroup accounting answer different
questions: PSS falls sharply for clones while file-cache and kernel charges
remain visible in the cgroup measurement.

An additional 2026-10-30 run after the KVM recovery is recorded at
[`results/kvm-recovery-2026-10-30/cg/`](../results/kvm-recovery-2026-10-30/cg/).
For two 256 MiB guests, conventional baseline PSS was 412,170 KiB and cgroup
`memory.current` was 416,010,240 bytes; clone PSS before divergence was 108,884
KiB and cgroup `memory.current` was 356,093,952 bytes. Baseline/clone
`sec_pagetables` were 405,504 / 409,600 bytes, and clone `kernel` charge was
7,684,096 bytes. These are one additional sample, not a revised estimate of
host-wide savings; the cgroup includes cache charges and does not guarantee
that every KVM allocation is charged inside the measured scope.

A matched 100%-of-probe-region divergence run is also recorded at
[`results/kvm-recovery-2026-10-30/cg100/`](../results/kvm-recovery-2026-10-30/cg100/).
This dirtied 32 MiB of clone A's 256 MiB guest RAM. A's QEMU PSS rose 32,813
KiB and its template mapping `Private_Dirty` rose 32,864 KiB; B's PSS rose 181
KiB and its mapping `Private_Dirty` rose 16 KiB. Cgroup `memory.current` rose
28,975,104 bytes, `kernel` rose 40,960 bytes, and `sec_pagetables` rose 45,056
bytes. This is one sample; cache charges and cgroup ownership affect the
relationship between these measurements. See the linked run README and raw
JSON for the full values.

## Persistent eight-clone divergence

The first cgroup sweep at
[`persistent-cgroup-divergence-sweep`](../results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep/)
created its template before entering the measured scope. Its cgroup deltas
captured private clone growth but missed the shared template cache charge.
Its PSS/smaps records are valid; its cgroup totals are incomplete for total
clone footprint.

A corrected 2026-10-30 sweep built the conventional seed, nested template, and
all eight persistent clones inside one transient systemd cgroup capped at 3
GiB. The cgroup's `memory.stat file` was about 583 MiB after clone startup,
showing that shared template file-cache pages were charged inside the same
scope. At 0%, 5%, 10%, 25%, 50%, and 100% divergence of each 32 MiB test
region, cgroup `memory.current` from clone startup to post-divergence rose
1.6, 18.6, 32.5, 70.7, 134.8, and 261.9 MiB. At 100%, `memory.stat` anonymous
memory rose 261.3 MiB, file memory 1.7 MiB, `kernel` 0.30 MiB, and
`sec_pagetables` 0.38 MiB. Full staged data, limit values, and reproduction:
[`full-scope cgroup sweep`](../results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep-fullscope/).

A separate conventional eight-VM KVM baseline under the same 3 GiB scope cap
measured 1,618,782 KiB QEMU-process PSS and cgroup `memory.current` of
1,660,567,552 bytes at guest readiness. The full-scope 100%-divergence clone
point measured 568.9 MiB QEMU PSS and 1,167.7 MiB cgroup memory. This is one
sequential comparison on one host; the clone cgroup includes about 585 MiB of
shared template file cache, while the baseline cgroup did not. Cgroup charges
can also depend on which scope first faults a shared page. Treat these values
as measured samples, not a general density bound. Raw baseline:
[`baseline-cgroup-eight.json`](../results/kvm-recovery-2026-10-30/baseline-cgroup-eight.json).

A two-VM conventional baseline exercised the new optional fields on the live
host. At readiness the 3 GiB scope reported `memory.current` and
`memory.peak` of 427,380,736 bytes, with all `memory.events` counters zero.
This is a telemetry smoke sample, not a matched density comparison:
[`cgroup-pressure-telemetry-baseline-2`](../results/kvm-recovery-2026-10-30/cgroup-pressure-telemetry-baseline-2/).

A live eight-clone persistent run then exercised the Python stage sampler at
100% divergence across all clones, with a 2 GiB cgroup limit. `memory.current`
was 948,772,864 bytes after startup and 1,224,478,720 bytes after divergence;
`memory.peak` reached 1,226,051,584 bytes by the post-stop sample. The delta
for every `memory.events` counter from startup through divergence was zero,
including `max`, `oom`, and `oom_kill`. All seven surviving clones returned
their own RAM and disk markers after clone 1 stopped, and cleanup left no QEMU
processes. This is one run on one host; the cap and zero event counters do not
establish host-wide memory headroom. Raw data and summary:
[`persistent cgroup pressure run`](../results/kvm-recovery-2026-10-30/persistent-cgroup-pressure-eight/).

## Current 16-clone comparison

Two current QEMU 11.1.4 / Linux 6.18.68-1-lts probes measured sixteen 128 MiB
ordinary baseline guests and sixteen template clones inside separate fresh
delegated cgroup-v2 scopes. Median `memory.current` was 2,734,350,336 bytes at
baseline readiness and 762,462,208 bytes at clone readiness. The clone scope
included median charges of 584,945,664 bytes `anon`, 147,755,008 bytes `file`,
28,049,408 bytes `kernel`, and 3,440,640 bytes `sec_pagetables`. Both samples
had zero `memory.events` max/OOM counters. The observed baseline-minus-clone
current differences were 1,974,452,224 and 1,969,324,032 bytes.

The full raw `memory.stat` maps are preserved, and the regenerated CSV now
shows additional kernel subfields. In the clone stage, median `kernel_stack`
was 1,646,592 bytes, `pagetables` 8,353,792, `percpu` 7,488, `slab`
10,018,772 (`slab_reclaimable` 5,661,616 and `slab_unreclaimable` 4,357,156),
`vmalloc` 1,835,008, and `sock` 0. The corresponding baseline medians are in
the [current report](../results/2026-12-26/cgroup-density-16/README.md). These
fields overlap with the aggregate `kernel` and `memory.current` categories;
they must not be summed as independent allocations. Missing fields remain
unknown in the CSV.

These scopes had no `memory.max` limit and were sequential samples on one
host. The baseline and clone file-cache charges differed, and `memory.peak`
retains the earlier baseline high-water mark throughout a probe. Do not
interpret the cgroup difference as a universal host-memory saving or use the
peak as a clone-stage measurement. See the [raw current-host report and CSV](../results/2026-12-26/cgroup-density-16/README.md).

A separate one-run 32-clone sample used 128 MiB per guest. At baseline
readiness, cgroup `memory.current` was 5,445,316,608 bytes and aggregate QEMU
PSS was 5,249,493 KiB. At clone readiness, `memory.current` was 1,377,800,192
bytes and aggregate QEMU PSS was 1,161,167 KiB. The clone phase reported
1,153,945,600 bytes `anon`, 171,528,192 bytes `file`, 51,417,088 bytes
`kernel`, and 6,815,744 bytes `sec_pagetables`. There was no cgroup limit and
all max/OOM events were zero. The host had only about 864 MiB more available
memory than the runner's preflight threshold at start, so this result was not
repeated. Treat it as one scoped measurement, not a capacity claim. See the
[32-clone cgroup report](../results/2026-12-26/cgroup-density-32/README.md).
