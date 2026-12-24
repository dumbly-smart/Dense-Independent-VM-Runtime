# Inspecting a clone's RAM mapping

`densevm memory-map PID RAM_FILE` reads the matching file-backed entries in
`/proc/PID/smaps`. It reports the resident, proportional, shared, and private
KiB totals already used by DenseVM's measurements, plus page-count estimates
for resident, shared, private, private-dirty, and KSM-merged RAM when the
kernel exposes that counter. It also reports `/proc/PID/ksm_stat` when
available, which attributes additional KSM status fields to the sampled QEMU
process.

The estimates use the host's base page size from `getconf PAGESIZE`. Each KiB
total is converted to bytes and rounded to the nearest page. PSS is deliberately
not converted to pages: PSS apportions shared pages among mappings and is not a
physical-page count.

## Example

```sh
cargo run -- memory-map 12345 /var/lib/densevm/template/memory.img
```

Use the PID of a live QEMU process and the exact RAM backing-file path shown in
that QEMU command. The command only reads `/proc`; it does not read the guest
RAM file's contents.

For a persistent DenseVM clone, the clone ID form resolves the PID and RAM
backing file from the read-only clone registry and the live QEMU command line:

```sh
cargo run -- memory-map clone vm01 --state-dir /var/lib/densevm
```

This form only accepts a `running` record with a matching QEMU boot ID and
process start time. It samples the process, then checks the start time again
to catch exit or PID reuse during the sample. It requires same-user access to
the state directory and `/proc/<pid>`.

## Reading the classifications

- `shared_pages_estimate` is derived from the matching mapping's
  `Shared_Clean` plus `Shared_Dirty` fields in `smaps`.
- `private_pages_estimate` is derived from `Private_Clean` plus
  `Private_Dirty`.
- `private_dirty_pages_estimate` is the dirty subset of private pages. It is a
  useful indicator of divergence, but not a precise count of guest writes:
  QEMU can dirty guest RAM for other reasons, and some guest changes need not
  appear as a private dirty page at the instant sampled.
- `ksm_pages_estimate` comes from the kernel's `KSM` field in each matching
  `smaps` entry. Linux defines this as the amount backed by actual KSM pages;
  KSM-placed zero pages are excluded. It is separate from the ordinary
  `Shared_Clean` and `Shared_Dirty` classifications. Kernels that do not expose
  `KSM` produce `null` for both the KiB count and page estimate; DenseVM does
  not interpret a missing field as zero. This is per-process accounting, not a
  count of all KSM pages on the host. See the [Linux `/proc` documentation](https://docs.kernel.org/filesystems/proc.html).
- `process_ksm_stat` is either `available` with the kernel's parsed
  `/proc/PID/ksm_stat` fields, or `unavailable` with the read error. In
  particular, `ksm_merging_pages` counts this process's pages currently in KSM
  merging, `ksm_zero_pages` counts KSM zero-page mappings, and
  `ksm_process_profit` is the kernel's saved-byte estimate after KSM metadata
  overhead. It is process-specific, but remains kernel accounting rather than
  a DenseVM-only attribution. See the [kernel field definitions](https://docs.kernel.org/filesystems/proc.html#proc-pid-ksm-stat-information-about-the-process-s-ksm-status).
- The `densevm stats RESULT.json` output also has a `ksm` section for before/after
  clone snapshots and a `baseline_ksm` section for conventional baseline VMs.
  It sums per-process and RAM-mapping KSM KiB, process rmap items, merging/zero
  pages, and process-profit bytes across guests, plus counts of processes
  reported as mergeable and merge-any. If any process or kernel lacks a field,
  that aggregate is `null`.
- A `Private_Clean` page may still refer to file-backed template contents; it
  is called private because only this process maps it at sample time. A single
  process cannot demonstrate inter-process page sharing by itself.
- These are per-process, per-file mapping aggregates. They do not show guest
  physical page numbers, associate a host page with a guest address, or expose
  guest contents. They also do not account for KVM allocations, kernel page
  tables, or other QEMU mappings.

`smaps` reports KiB values, so conversion to page counts is an estimate. The
result labels this limit in its `page_estimates.accounting` field. For a
clone-to-clone comparison, sample each live QEMU process against the same RAM
file and compare its shared/private categories at the same workload point.

The CLI's `/proc/PID/ksm_stat` reporting was verified against this host's
current process: it exposed the known keys including `ksm_merging_pages`,
`ksm_process_profit`, and mergeability flags. The CLI was also smoke-tested
against a live child process with an 8 MiB
private file mapping and one dirtied byte. The report included the kernel's
`ksm_kib: 0` and `ksm_pages_estimate: 0` fields alongside the private-dirty
page estimate. This verifies that the CLI carries the real `smaps` KSM field
through to JSON; it does not show that KSM merged any pages. See the saved
[CLI output](../results/2026-12-24/ksm-smaps-cli-smoke.json).

## Command smoke evidence

The real CLI was exercised against two processes mapping the same 8 MiB file
with private writable mappings; one process wrote 128 pages while both kept
the file pages resident. On the tested 4 KiB page-size host, the sampled writer
reported 2,048 resident pages, 1,920 shared pages, and 128 private-dirty pages.
This validates `/proc/smaps` parsing and page conversion, not QEMU/KVM behavior.
Raw output: [`results/memory-map-smoke.json`](../results/memory-map-smoke.json).

A separate live-QEMU smoke validated clone-ID resolution using a synthesized
registry record and a QEMU process paused before guest execution. The command
found its RAM path and process identity; no guest pages were resident, so this
is lookup coverage only, not COW evidence:
[`results/memory-map-live-qemu-smoke.json`](../results/memory-map-live-qemu-smoke.json).

The command was then exercised against two actual persistent clones created
from the same template-tree generation. Each clone had its own registry record,
QEMU process, QMP endpoint, and disk overlay, while both mapped the same RAM
file. At sampling time, both process records resolved to the expected distinct
QEMU PIDs and the same generation and RAM path. Each reported 3,515 shared
pages; clone `mapclone` reported 1,501 private pages (1,395 private-dirty), and
`mapclone2` reported 260 private/private-dirty pages. Both clones were stopped
cleanly after sampling. These per-process smaps counts support that the ID
lookup reaches the real persistent processes and that the kernel classifies
part of each mapping as shared. The counts do not prove that the same exact
host pages back corresponding guest-physical addresses, and the private-count
difference can include unrelated QEMU startup and runtime state. This is one
sample on QEMU 11.1.2 and Linux 7.2.11-arch1-1. The temporary source template
was under `/tmp`; the saved JSON preserves the measured records but that
source tree is not a durable fixture. See the
[comparison](../results/kvm-recovery-2026-10-30/memory-map-persistent-comparison.json)
and [raw outputs](../results/kvm-recovery-2026-10-30/memory-map-persistent-a.json),
[clone B](../results/kvm-recovery-2026-10-30/memory-map-persistent-b.json).

The QEMU COW experiment provides guest evidence in the same schema. In a
fresh two-clone run that dirtied 100% of the 32 MiB test region in A, its
private-dirty estimate rose by 8,208 pages (32,832 KiB), while B rose by 52
pages (208 KiB). This is one sample; the complete result and extracted
comparison are [`page-estimates-cow.json`](../results/kvm-recovery-2026-10-30/page-estimates-cow.json)
and [`page-estimates-cow-summary.json`](../results/kvm-recovery-2026-10-30/page-estimates-cow-summary.json).

The persistent-tree experiment driver now captures this ID-based report for
every clone it starts, before the guest divergence workload. To reproduce on a
host that passes `densevm doctor` and has enough RAM, first build a root probe
template, then a child generation, then run the persistent-tree experiment:

```sh
cargo run -- probe --out /tmp/mm-root --skip-guest-oom --divergence-percent 0
python3 experiments/template-tree/probe.py --template-dir /tmp/mm-root --out /tmp/mm-tree
python3 experiments/runtime-clone/persistent_tree.py \
  --densevm target/debug/densevm \
  --manifest /tmp/mm-tree/generation.json \
  --out /tmp/mm-map-run --count 2 --divergence-percent 0
```

The driver verifies that each memory-map result names the expected clone and
template generation, records page estimates, and stops all clones before
writing its result JSON. On the 2026-10-30 QEMU 11.1.2 / Linux 7.2.11-arch1-1
sample, both clones reported 3,598 shared pages from the same RAM file; they
had distinct QEMU PIDs, and both stopped cleanly. This is a single host sample
of smaps categories. The exact source generation was temporary, but the
commands above regenerate it. See the [saved run](../results/kvm-recovery-2026-10-30/persistent-tree-memory-map-by-id.json).
