# Twelve-pair eight-clone KSM cgroup comparison

Twelve paired runs completed with eight 256 MiB clones per arm and zero
requested divergence. Arm order was balanced: six control-first and six
KSM-first. Host KSM started at `run=0` and returned to `run=0`; every trial
completed, all cgroup OOM/event counters stayed zero, and every checksum in
`SHA256SUMS` verifies.

## Main paired measurements

| Measurement (control minus KSM) | Median | Range |
| --- | ---: | ---: |
| Clone process PSS after probe | 26,885.5 KiB | 24,852–28,577 KiB |
| Clone RAM-mapping PSS after probe | 8,320.5 KiB | 6,938–10,106 KiB |
| KSM-arm summed clone `ksm_merging_pages` | 3,302 pages | 3,141–3,608 pages |
| KSM-arm KSM in clone RAM mappings | 10,256 KiB | 9,476–11,444 KiB |
| Cgroup `memory.current`, baseline-to-clone delta | +25,563,136 bytes | +10,346,496 to +37,052,416 bytes |
| Cgroup `anon`, baseline-to-clone delta | +25,724,928 bytes | +14,852,096 to +34,988,032 bytes |
| Cgroup `file`, baseline-to-clone delta | −12,288 bytes | −7,872,512 to +3,514,368 bytes |

For the cgroup rows, a positive value means the control's increase from its
conventional-baseline snapshot to its clone snapshot was larger than the
KSM arm's increase. The `anon` difference was positive in all twelve pairs.
Its median was +24,528,896 bytes in control-first pairs and +26,732,544 bytes
in KSM-first pairs. The `memory.current` difference-in-differences was also
positive in all pairs, with order-group medians of +28,094,464 and
+24,504,320 bytes respectively. The median `file` difference was close to
zero, so the overall baseline-to-clone difference in this run was not driven
by a median file-cache difference.

This is evidence that, in this synthetic eight-clone scope on this host, the
KSM arm had a smaller charged anonymous-memory increase than the control arm.
It does not establish a general or complete whole-host saving: cgroup charges
do not necessarily include all external/KVM allocations, the sample uses one
host and one workload, and KSM's host-global counters include unrelated host
activity.

## Snapshot timing and limits

Each probe records cgroup usage while conventional baseline QEMUs are alive,
after clones start but before divergence, and after divergence. The
baseline-to-clone delta captures the measured transition for that probe; it
can include differences in process/device setup and cgroup accounting in
addition to KSM effects. The divergence-phase comparison starts after clone
startup and the initial KSM scan. Its median control-minus-KSM `memory.current`
delta was +897,024 bytes (range −487,424 to +2,973,696), with median `file`
delta of zero. It does not estimate all savings from initial merging.

The cgroup `memory.peak` high-water mark did not increase after the baseline
stage in any pair. This counter therefore adds no incremental peak-memory
estimate for clone startup in this run.

## Reproduction and files

```sh
experiments/cgroup/run-ksm-repeat.sh \
  --out results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-12 \
  --runs 12 --count 8 --divergence-percent 0 --sudo-ksm --alternate-order
```

`summary.json` contains per-trial values, medians/ranges, and statistics split
by first-arm order. Each trial directory retains paired summaries, preflight
and restoration status, and compact raw probe JSON. Temporary RAM and disk
artifacts were removed after each pair.
