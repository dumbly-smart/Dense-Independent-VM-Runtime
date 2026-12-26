# Current 16-clone cgroup memory sample

Two current-build probes ran 16 ordinary baseline guests and 16 DenseVM
template clones, each with one vCPU and 128 MiB RAM, inside a fresh delegated
cgroup-v2 child. KSM was off, RAM divergence was 0%, and the guest OOM
subexperiment was skipped. Host: QEMU 11.1.4, Linux 6.18.68-1-lts. The wrapper
created and removed its own cgroup; it did not change controller settings or
apply a memory limit.

| Stage | QEMU-process PSS median (KiB) | Cgroup `memory.current` median (bytes) | `anon` median (bytes) | `file` median (bytes) | `kernel` median (bytes) | `sec_pagetables` median (bytes) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 ordinary VMs at readiness | 2,636,190 | 2,734,350,336 | 2,694,277,120 | 8,695,808 | 24,602,624 | 2,023,424 |
| 16 clones before requested divergence | 602,988.5 | 762,462,208 | 584,945,664 | 147,755,008 | 28,049,408 | 3,440,640 |
| 16 clones after 0% requested divergence | 603,161 | 762,937,344 | 584,945,664 | 147,755,008 | 28,049,408 | 3,440,640 |

Across these two samples, baseline-minus-clone `memory.current` was
1,974,452,224 and 1,969,324,032 bytes before divergence. This is a measured
difference in each temporary cgroup, not a claim of equivalent whole-host
memory savings. Clone cgroups carried about 132.6 MiB more `file` charge than
the baseline scopes, while their `anon` charge was about 2.11 GB lower. File
cache ownership and residency can change between sequential phases, so the
components explain the sample but do not establish a universal ratio.

The cgroup lifetime `memory.peak` equals the earlier baseline high-water value
in later clone snapshots; it is cumulative and must not be interpreted as a
clone-stage peak. `memory.max` was unlimited and all `memory.events` OOM/max
counters were zero. `memory.stat` reported approximately 28 MiB `kernel` and
3.4 MiB `sec_pagetables` in the clone phase. These fields account for charged
memory visible in this cgroup. They do not prove that all KVM or host-kernel
allocations are charged here, and the cgroup does not contain unrelated host
tasks.

The raw `memory.stat` dictionaries retain every field exposed by the kernel.
The regenerated CSV also exposes selected kernel subfields so that the
`kernel` total does not hide page-table, stack, slab, per-CPU, or vmalloc
charges:

| Stage | `kernel_stack` median | `pagetables` median | `percpu` median | `slab` median | `slab_reclaimable` median | `slab_unreclaimable` median | `vmalloc` median | `sock` median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 ordinary VMs at readiness | 1,466,368 | 9,940,992 | 7,072 | 6,085,372 | 1,751,928 | 4,333,444 | 2,359,296 | 0 |
| 16 clones before divergence | 1,646,592 | 8,353,792 | 7,488 | 10,018,772 | 5,661,616 | 4,357,156 | 1,835,008 | 0 |

These `memory.stat` fields describe overlapping cgroup accounting categories;
do not add them to each other or to `memory.current`. Fields missing on a
different kernel remain empty in the CSV. This is a more detailed view of
charged memory inside these scopes, not a complete host-kernel inventory.

Each run also performed the probe's full 64 MiB disk-isolation write. Its
clone overlay was approximately 72.4 MB allocated, so this is not an idle
storage comparison. The PSS and cgroup memory values overlap and must not be
added together.

Raw results are [`run-01.json`](run-01.json) and
[`run-02.json`](run-02.json); [`cgroup-summary.csv`](cgroup-summary.csv)
contains the measured stages. Regenerate it with:

```sh
python3 experiments/cgroup/summarize_probe.py \
  results/2026-12-26/cgroup-density-16/run-01.json \
  results/2026-12-26/cgroup-density-16/run-02.json \
  --out results/2026-12-26/cgroup-density-16/cgroup-summary.csv
```

Reproduce with sufficient host headroom and an already delegated writable
memory-controller parent:

```sh
experiments/cgroup/run-probe.sh \
  --out /path/with/a/short/socket-safe-name/run-01 \
  --count 16 --vcpus 1 --ram-mib 128 \
  --skip-guest-oom --divergence-percent 0
```

The wrapper refuses before QEMU launch if no suitable delegated parent exists.
It does not enable the controller. Use a short output path because QEMU Unix
sockets are limited to 107 bytes.
