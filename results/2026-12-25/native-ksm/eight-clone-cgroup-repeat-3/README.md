# Repeated paired native KSM experiment with cgroup accounting

Status: **complete**; completed 3 of 3 requested pairs. Host KSM started and
ended at `run=0`; restoration verified. No cgroup `memory.events` OOM counters
increased.

Each pair used eight 256 MiB synthetic-initramfs clones with zero requested
divergence. QEMU was 11.1.4, Linux was 6.18.68-1-lts, and the host page size
was 4 KiB. The same cgroup was shared by all three pairs and by the control
and KSM arms.

## Cgroup measurements and limitation

The cgroup samples are in each arm's `template-cow-result.json` or
`template-cow-plus-ksm-result.json`, at baseline readiness and before/after
clone divergence. They are **not a valid paired estimate of the KSM arm's
whole-host memory effect** because the same cgroup was reused for the control
and KSM arms and across trials. Page-cache charges carried over between runs.

| Phase | Control median `memory.current` | KSM-arm median `memory.current` | KSM minus control |
| --- | ---: | ---: | ---: |
| Baseline readiness | 1,847,476,224 B | 2,136,674,304 B | +289,198,080 B |
| Clones before divergence | 692,256,768 B | 960,843,776 B | +268,587,008 B |
| Clones after divergence | 692,125,696 B | 960,266,240 B | +268,140,544 B |

At the clone snapshots, median cgroup `file` charge was 370,806,784 B in the
control and 658,149,376 B in the KSM arm, a +287,342,592 B difference. The
corresponding `anon` charge was 312,909,824 B vs 285,970,432 B (−26,939,392 B),
and `kernel` charge was 12,943,360 B vs 13,660,160 B (+716,800 B). The larger
file-cache difference dominates `memory.current` and is consistent with
cross-trial cache carryover. It masks a meaningful paired interpretation of
cgroup totals.

Process measurements still showed lower clone PSS in the KSM arm in all three
pairs: median 26,703 KiB lower total clone PSS (21,792–28,626) and 8,979 KiB
lower RAM-mapping PSS (7,997–9,852). These exclude some kernel/KVM memory and
do not override the confounded cgroup result. A future cgroup comparison needs
separate cgroup lifetimes for the control and KSM arms, with cache conditions
recorded or controlled. No net
host-memory saving is claimed from this run.
