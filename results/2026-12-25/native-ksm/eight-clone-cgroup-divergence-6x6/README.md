# Eight-clone KSM cgroup divergence sweep

Status: **complete for this tested configuration**. Six balanced-order pairs
completed at each of 0%, 5%, 10%, 25%, 50%, and 100% divergence (36 matched
pairs total). The final 100% point is from a fresh six-pair rerun after an
earlier attempt stopped at its memory preflight. Every completed run began and
ended with host KSM disabled (`run=0`); restoration was verified.

This sweep compares template COW alone (control) with template COW plus host
KSM. Positive values below are control-minus-KSM differences: positive cgroup
`anon` means the control cgroup accumulated more charged anonymous memory from
the conventional-baseline snapshot to the clone snapshot. RAM-mapping PSS is
QEMU-process memory only. KSM counters are host-global. These measurements do
not include every host allocation and are not a complete net-savings estimate.

| Requested divergence | Completed pairs | Median cgroup `anon` difference | Observed range | Median `memory.current` difference | Median RAM-mapping PSS reduction |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0% | 6 | +28,510,208 B | +18,178,048 to +55,771,136 B | +25,853,952 B | 8,206 KiB |
| 5% | 6 | +35,248,128 B | +17,420,288 to +40,329,216 B | +38,574,080 B | 8,546.5 KiB |
| 10% | 6 | +29,677,568 B | +19,021,824 to +37,543,936 B | +27,983,872 B | 7,956 KiB |
| 25% | 6 | +30,623,744 B | +17,649,664 to +42,319,872 B | +28,739,584 B | 8,234 KiB |
| 50% | 6 | +24,031,232 B | +10,825,728 to +49,250,304 B | +24,643,584 B | 9,073 KiB |
| 100% | 6 | +23,552,000 B | +6,950,912 to +36,212,736 B | +21,221,376 B | 8,162.5 KiB |

The median `anon`, `memory.current`, and RAM-mapping PSS differences do not
change monotonically with requested divergence, and the ranges overlap broadly.
This one-host synthetic workload therefore does not establish that KSM savings
increase or decrease predictably with divergence. Median control-minus-KSM
charged-anon differences were positive at all six points. That scoped result is
not a guarantee of whole-host memory savings or behavior on other workloads.

[`divergence.svg`](divergence.svg) and [`divergence.csv`](divergence.csv) show
the six requested levels and observed min/max ranges. The consolidated plotting
input is [`consolidated-sweep.json`](consolidated-sweep.json); it references the
three raw sweep manifests rather than replacing them. The completed 100% retry
is documented in [`the final 100% run`](../eight-clone-cgroup-divergence-100-retry-6x6/README.md).

The first 100% attempt produced five complete pairs before its sixth pair
failed the memory preflight (2,323,384 KiB available versus 2,621,440 KiB
required). Its partial raw data remains preserved in
[`the 50/100 retry directory`](../eight-clone-cgroup-divergence-50-100-6x6/README.md)
and is excluded from the completed six-pair 100% statistics. KSM was restored
after that failure.
