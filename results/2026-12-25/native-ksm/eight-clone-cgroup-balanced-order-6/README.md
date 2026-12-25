# Eight-clone KSM comparison with balanced arm order

Six paired runs completed on one host with eight 256 MiB clones per arm and
zero requested divergence. Three pairs ran control first and three ran KSM
first. Host KSM began at `run=0`, was enabled only for each KSM arm, and was
restored to `run=0` after all six pairs. The checksum manifest verifies every
saved JSON and this report.

## Process measurements

| Measurement | Median | Range | Interpretation |
| --- | ---: | ---: | --- |
| Control clone PSS minus KSM clone PSS after probe | 15,681.5 KiB | 12,284–20,251 KiB | KSM-arm QEMU processes had lower summed PSS in these pairs. |
| Control RAM-mapping PSS minus KSM RAM-mapping PSS after probe | 8,489.5 KiB | 6,830–9,621 KiB | Mapping-level process metric only. |
| KSM-arm summed clone `ksm_merging_pages` | 3,421.5 pages | 3,218–3,527 pages | All eight clones were mergeable in each KSM arm. |
| KSM-arm KSM KiB in clone RAM mappings | 10,066 KiB | 9,524–10,596 KiB | Per-process smaps accounting. |

The process PSS and KSM fields show merging in the clone processes. They do
not count all host memory or prove a net system-wide saving. Host KSM counters
and `ksmd` CPU ticks are global and can include unrelated activity.

## Cgroup measurements and order effect

Each arm ran in its own temporary delegated cgroup. All six cgroups were
removed after their probes, and all recorded OOM counters were zero. The
`memory.current` difference (control minus KSM) changed with arm order:

| First arm | Pairs | Median `memory.current` difference | Median `file` charge difference |
| --- | ---: | ---: | ---: |
| Control | 3 | +228,106,240 bytes | +211,124,224 bytes |
| KSM | 3 | −100,229,120 bytes | −119,062,528 bytes |

Positive values mean the control cgroup was charged more. The sign reversal
tracks large file-cache charge differences. Across all six pairs, the median
`memory.current` difference was +34,465,792 bytes, but this aggregate hides
the order effect and is not a defensible estimate of KSM savings. Cgroup
totals remain inconclusive because separate scopes do not ensure equal
page-cache residency or charge ownership.

The summary also compares growth from each arm's `before_divergence` snapshot
to `after_divergence`. Median control-minus-KSM growth was −466,944 bytes for
`memory.current` (range −1,077,248 to +806,912), +69,632 bytes for `anon`, and
0 bytes for `file`. This interval starts after clone startup and the initial
KSM scan, so it does not measure the full memory cost or savings from creating
and merging the clones. These small interval deltas cannot resolve the large
between-arm snapshot-charge differences.

The probe also captured cgroup usage while its conventional baseline QEMUs
were alive. Across all pairs, the median control-minus-KSM baseline-to-clone
`memory.current` delta was +10,715,136 bytes; `anon` delta was +15,431,680
bytes and `file` delta was −290,816 bytes. These stage-to-stage comparisons
still depend on separate cgroup cache charges, and the baseline snapshot's
`memory.current` difference itself reversed substantially with arm order.
They are descriptive accounting, not a causal estimate of KSM's net saving.

The paired `memory.peak` counter did not increase after the baseline stage in
any pair; baseline-to-clone and divergence-phase peak deltas were zero in all
six. Since it is a high-water counter and the conventional baseline phase
already set the peak, it provides no evidence about incremental clone savings
in this run.

The process PSS differences were positive in both order groups: their medians
were 14,656 KiB for control-first and 16,707 KiB for KSM-first. Three pairs per
order are descriptive only and do not establish causation or remove host
interference.

## Reproduction and files

Run with:

```sh
experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-6 \
  --runs 6 --count 8 --divergence-percent 0 --sudo-ksm --alternate-order
```

`summary.json` contains all per-trial values, medians/ranges, and statistics
split by first-arm order. Each trial directory contains the paired comparison,
preflight and restoration status, plus the compact raw probe JSON. Temporary
RAM and disk artifacts were removed after each trial.
