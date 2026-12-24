# Native host KSM comparisons

Two single-run paired comparisons were completed on the host with QEMU 11.1.4,
kernel 6.18.68-1-lts, two 256 MiB clones, and zero requested divergence.

## Host toggled off/on

The broad comparison started with KSM `run=0`. The control completed at `0`,
the mergeable QEMU arm completed at `1`, and the harness restored `0` after
exit. The control observed zero host KSM counter delta. The mergeable arm
observed `pages_shared +343`, `pages_sharing +16`, and `ksmd +5` CPU ticks.
Summed QEMU PSS was 109,158→109,232 KiB for control and 105,129→105,239 KiB
for the KSM arm. These short-run PSS values do not establish a saving; KSM
counters and `ksmd` are host-global and may include unrelated work.

## Host pre-enabled

A second comparison started and ended at `run=1`. It compared QEMU RAM not
marked mergeable with QEMU mergeable RAM while leaving the host setting alone.
The mergeable arm observed `pages_shared +390`, `pages_sharing +16`, and
`ksmd +6` ticks. This is a distinct comparison mode, not a host-off/on pair.

Both results preserve raw probe JSON, preflight, comparison, and restoration
status with checksums. The initial too-long-socket-path attempt is recorded in
`failed-long-path.txt`. Neither initial run demonstrates that every changed
global KSM page came from DenseVM or provides repeated statistical evidence of
density improvement. The follow-up [five-pair run](repeated-5/README.md) and
[six-point divergence sweep](divergence-six-point/README.md) were completed.
Across the sweep, paired process PSS differences stayed near 5.4–5.8 MiB and
`pages_sharing` stayed near 16–17 pages rather than tracking divergence. This
setup therefore showed no measurable divergence-dependent KSM benefit. Global
counters remain unattributed, the samples are small and sequential, and other
workloads/counts remain untested.
